//! The box a thread is written in, after T3 Code's composer: the prompt,
//! then +, the page the thread was opened over, the model chip and one
//! round button that sends, steers, queues or stops. Its menus open below
//! it on a new thread and as a drawer on its top edge under a
//! conversation.

use gpui::{
    AnyElement, Context, Focusable, KeyDownEvent, PathPromptOptions, Window, deferred, div,
    prelude::*, px, relative,
};

use super::{
    ThreadView,
    mention::{self, Item, Mention},
    slash::{self, Slash},
};
use crate::{
    ai::picker::{Input, ModelPick, Outcome, Panel, Picker},
    icons,
    prompt_input::{Attachment, Source},
    theme::{TypeScale, radius, size, space},
};

/// The largest text file a prompt takes, so one file can't fill the
/// model's context.
const MAX_FILE_BYTES: u64 = 256 * 1024;

pub(super) enum Menu {
    Plus(usize),
    Mention(Mention),
    Slash(Slash),
    Picker(Picker),
}

#[derive(Clone, Copy)]
enum PlusItem {
    Files,
    Tabs,
    Library,
}

const PLUS: [PlusItem; 3] = [PlusItem::Files, PlusItem::Tabs, PlusItem::Library];

/// What the box offers from the browser. The shell sends a fresh copy with
/// each update.
#[derive(Clone, Default)]
pub(crate) struct PromptContext {
    /// Signed-in accounts a thread may use.
    pub instances: Vec<crate::ai::providers::Instance>,
    /// The AI process has reported its accounts. Until then a prompt goes
    /// to the default model, as an Ask from the command bar does.
    pub accounts_known: bool,
    pub checking_accounts: bool,
    /// What a new thread runs on with these accounts.
    pub new_pick: Option<ModelPick>,
    pub tabs: Vec<mention::MentionTab>,
    /// Settings › AI lets agents browse, and this thread hasn't turned it
    /// off: the picker's "Can browse the web".
    pub browser_use: bool,
    pub browses: bool,
}

/// A new thread's prompt from the command bar, and the page it was opened
/// over.
pub(crate) struct Prefill {
    pub prompt: String,
    pub offered: Option<Attachment>,
    /// Pages already in the box, after the prompt.
    pub pages: Vec<Attachment>,
}

impl ThreadView {
    pub(super) fn focus_menu(&self, window: &mut Window) {
        window.focus(&self.menu_focus);
    }

    pub(super) fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        self.prompt.update(cx, |input, _| input.menu_open = false);
        window.focus(&self.prompt.focus_handle(cx));
        cx.notify();
    }

    fn open_menu(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        let keeps_field = matches!(menu, Menu::Mention(_) | Menu::Slash(_));
        self.menu = Some(menu);
        self.prompt.update(cx, |input, _| input.menu_open = true);
        if !keeps_field {
            self.focus_menu(window);
        }
        cx.notify();
    }

    pub(super) fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.instances.is_empty() {
            if !self.context.checking_accounts {
                self.connect_account(cx);
            }
            return;
        }
        if matches!(self.menu, Some(Menu::Picker(_))) {
            return self.close_menu(window, cx);
        }
        let picker = Picker::open(&self.instances, &self.pick);
        crate::log("ui: thread model picker opened");
        self.open_menu(Menu::Picker(picker), window, cx);
    }

    pub(super) fn connect_account(&mut self, cx: &mut Context<Self>) {
        let _ = self.shell.update(cx, |shell, cx| {
            shell.open_settings(crate::settings::Section::Ai, String::new(), cx);
        });
    }

    pub(super) fn picked(&mut self, pick: ModelPick, cx: &mut Context<Self>) {
        let (name, effort) = pick.label(&self.instances);
        crate::log(&format!(
            "ui: thread model {}\t{}\t{}",
            pick.choice.provider,
            name,
            effort.unwrap_or_default()
        ));
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.remember_model_pick(&pick, cx));
        self.pick = pick;
    }

    /// A click or key in the model picker.
    fn picker_input(&mut self, input: Input, window: &mut Window, cx: &mut Context<Self>) {
        let mut pick = self.pick.clone();
        let instances = self.instances.clone();
        let Some(Menu::Picker(picker)) = &mut self.menu else {
            return;
        };
        let outcome = picker.input(input, &instances, &mut pick);
        if pick != self.pick {
            self.picked(pick, cx);
        }
        match outcome {
            Outcome::Close => self.close_menu(window, cx),
            Outcome::Stay => {
                self.focus_menu(window);
                cx.notify();
            }
        }
    }

    fn open_plus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.menu, Some(Menu::Plus(_))) {
            return self.close_menu(window, cx);
        }
        self.open_menu(Menu::Plus(0), window, cx);
    }

    fn plus_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Menu::Plus(selected)) = &mut self.menu else {
            return;
        };
        match key {
            "up" => *selected = selected.saturating_sub(1),
            "down" => *selected = (*selected + 1).min(PLUS.len() - 1),
            "enter" => {
                let item = PLUS[*selected];
                return self.run_plus(item, window, cx);
            }
            "escape" => return self.close_menu(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn run_plus(&mut self, item: PlusItem, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(window, cx);
        match item {
            PlusItem::Files => self.add_files(cx),
            PlusItem::Tabs => self.start_mention(false, cx),
            PlusItem::Library => self.start_mention(true, cx),
        }
    }

    pub(super) fn start_mention(&mut self, library_only: bool, cx: &mut Context<Self>) {
        self.mention_library_only = library_only;
        self.prompt.update(cx, |input, cx| input.start_mention(cx));
    }

    /// The `/` list follows a `/word` that starts the prompt, and the `@`
    /// list the `@word` at the caret.
    pub(super) fn prompt_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.prompt.read(cx).plain_text();
        if let Some(query) = slash::query(&text) {
            let commands = self
                .context
                .instances
                .iter()
                .find(|instance| instance.id == self.pick.choice.provider)
                .map(|instance| instance.commands.clone())
                .unwrap_or_default();
            let facts = slash::Facts {
                started: self.started,
                browser_use: self.context.browser_use,
                browses: self.context.browses,
                provider: &self.pick.choice.provider,
                commands: &commands,
            };
            let items = slash::items(query, &facts);
            self.menu = Some(Menu::Slash(Slash { items, selected: 0 }));
            self.prompt.update(cx, |input, _| input.menu_open = true);
            cx.notify();
            return;
        }
        if matches!(self.menu, Some(Menu::Slash(_))) {
            self.menu = None;
            self.prompt.update(cx, |input, _| input.menu_open = false);
        }
        let Some(query) = self.prompt.read(cx).mention_query() else {
            if matches!(self.menu, Some(Menu::Mention(_))) {
                self.menu = None;
                self.prompt.update(cx, |input, _| input.menu_open = false);
            }
            self.mention_library_only = false;
            return;
        };
        let given: Vec<Attachment> = self.prompt.read(cx).attachments().cloned().collect();
        let library = self
            .shell
            .read_with(cx, |shell, _| shell.library_pages(&query))
            .unwrap_or_default();
        let items = mention::items(
            &query,
            &self.context.tabs,
            &given,
            library,
            self.mention_library_only,
        );
        let library_only = self.mention_library_only;
        self.menu = Some(Menu::Mention(Mention {
            items,
            selected: 0,
            library_only,
        }));
        self.prompt.update(cx, |input, _| input.menu_open = true);
        cx.notify();
    }

    /// Up and Down in the `@` or `/` list.
    pub(super) fn move_mention(&mut self, down: bool, cx: &mut Context<Self>) {
        let (selected, count) = match &mut self.menu {
            Some(Menu::Mention(mention)) => (&mut mention.selected, mention.items.len()),
            Some(Menu::Slash(slash)) => (&mut slash.selected, slash.items.len()),
            _ => return,
        };
        *selected = if down {
            (*selected + 1).min(count.saturating_sub(1))
        } else {
            selected.saturating_sub(1)
        };
        cx.notify();
    }

    pub(super) fn pick_mention(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Menu::Mention(mention)) = self.menu.take() else {
            return;
        };
        self.prompt.update(cx, |input, _| input.menu_open = false);
        let room = mention::MAX_PAGES.saturating_sub(self.prompt.read(cx).attachments().count());
        let pages = match mention.items.into_iter().nth(index) {
            Some(Item::Tab(page) | Item::Library(page, _)) => vec![page],
            Some(Item::AllOfToday(tabs)) => tabs.into_iter().take(room).collect(),
            Some(Item::File) => {
                self.prompt
                    .update(cx, |input, cx| input.drop_mention_query(cx));
                return self.add_files(cx);
            }
            None => Vec::new(),
        };
        crate::log(&format!("ui: thread mentioned {} pages", pages.len()));
        self.prompt.update(cx, |input, cx| {
            for page in pages {
                input.insert_chip(page, cx);
            }
        });
        self.mention_library_only = false;
        window.focus(&self.prompt.focus_handle(cx));
        cx.notify();
    }

    /// Text files go to the model whole; anything else is refused here,
    /// since jaal-ai sends only text.
    pub(super) fn add_files(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let mut refused = Vec::new();
            let mut files = Vec::new();
            for path in paths {
                let name = path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                let text = std::fs::metadata(&path)
                    .ok()
                    .filter(|meta| meta.len() <= MAX_FILE_BYTES)
                    .and_then(|_| std::fs::read(&path).ok())
                    .and_then(|bytes| String::from_utf8(bytes).ok());
                match text {
                    Some(text) => files.push(Attachment {
                        source: Source::File { text },
                        url: format!("file:///{}", path.to_string_lossy().replace('\\', "/")),
                        title: name,
                        icon: None,
                    }),
                    None => refused.push(name),
                }
            }
            let _ = this.update(cx, |view, cx| {
                view.request_error = (!refused.is_empty()).then(|| {
                    format!(
                        "Only text files up to 256 KB can be added: {}",
                        refused.join(", ")
                    )
                });
                view.prompt.update(cx, |input, cx| {
                    for file in files {
                        input.insert_chip(file, cx);
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn accept_offer(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = self.offered.take() {
            crate::log("ui: thread took the offered page");
            self.prompt
                .update(cx, |input, cx| input.insert_chip(page, cx));
            cx.notify();
        }
    }

    /// Ctrl+U adds files and Ctrl+Shift+M opens the model picker, wherever
    /// focus is on the page.
    pub(super) fn page_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keys = &event.keystroke;
        let ctrl = keys.modifiers.control || keys.modifiers.platform;
        if !ctrl || !self.can_compose() {
            return;
        }
        match (keys.key.as_str(), keys.modifiers.shift) {
            ("u", false) => self.add_files(cx),
            ("m", true) => self.open_picker(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    pub(super) fn render_prompt_box(
        &self,
        hero: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = &self.theme;
        let focused = self.prompt.focus_handle(cx).is_focused(window);
        // Under a conversation a list opens as a drawer on the box's top
        // edge, the box's width, as T3 Code's does; the picker keeps its
        // own size at the right.
        let drawer = !hero
            && matches!(
                self.menu,
                Some(Menu::Mention(_) | Menu::Slash(_) | Menu::Plus(_))
            );
        let menu = self.menu.as_ref().map(|menu| {
            let element = match menu {
                Menu::Plus(selected) => self.render_plus(*selected, cx),
                Menu::Mention(mention) => self.render_mention(mention, cx),
                Menu::Slash(slash) => self.render_slash(slash, cx),
                Menu::Picker(picker) => {
                    let panel = Panel {
                        picker,
                        pick: &self.pick,
                        instances: &self.instances,
                        theme,
                        focus: &self.menu_focus,
                        handler: Self::picker_input,
                        trace: super::trace,
                        footer: Some(self.picker_footer(cx)),
                    };
                    panel.render(cx)
                }
            };
            // A click outside closes the menu before the click lands, so
            // the chip and + only open theirs when it was closed.
            let placed = div()
                .absolute()
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_menu(window, cx)));
            let placed = match menu {
                Menu::Picker(_) => placed.right(px(0.)).child(element),
                _ if drawer => placed.left(px(0.)).right(px(0.)).child(
                    div()
                        .p(px(space::S1 + 2.))
                        .rounded_t(px(radius::LARGE + 2.))
                        .bg(theme.menu)
                        .border_1()
                        .border_b_0()
                        .border_color(theme.glass_edge)
                        .shadow(theme.glass_shadow.clone())
                        .body()
                        .text_color(theme.ink)
                        .child(element),
                ),
                _ => placed
                    .left(px(0.))
                    .w(px(if matches!(menu, Menu::Plus(_)) {
                        280.
                    } else {
                        420.
                    }))
                    .child(crate::ui::menu(theme).child(element)),
            };
            let placed = if hero {
                placed.top(relative(1.)).mt(px(space::S2))
            } else if drawer {
                placed.bottom(relative(1.))
            } else {
                placed.bottom(relative(1.)).mb(px(space::S2))
            };
            deferred(placed).with_priority(1)
        });
        div()
            .id("thread-prompt-box")
            .relative()
            .w_full()
            .max_w(px(720.))
            .flex_none()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(px(radius::LARGE + 4.))
                    .when(drawer, |field| field.rounded_t(px(0.)))
                    .bg(self.page_bg())
                    .border_1()
                    .border_color(if focused {
                        theme.accent
                    } else {
                        theme.line_strong
                    })
                    .shadow(theme.pop_shadow.clone())
                    .child(
                        div()
                            .px(px(space::S4 + 2.))
                            .pt(px(space::S4 - 2.))
                            .pb(px(space::S1))
                            .when(hero, |field| field.min_h(px(space::S12 + space::S4)))
                            .body()
                            .child(self.prompt.clone()),
                    )
                    .child(self.render_tools(cx)),
            )
            .children(menu)
            .into_any_element()
    }

    fn render_tools(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let running = self.running();
        let empty = self.prompt.read(cx).is_empty();
        let plus_open = matches!(self.menu, Some(Menu::Plus(_)));
        let plus = div()
            .id("thread-plus")
            .relative()
            .children(super::trace("thread-plus".into()))
            .size(px(size::CONTROL - 2.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .when(plus_open, |button| button.bg(theme.fill))
            .hover(|button| button.bg(theme.fill_hover))
            .child(crate::ui::icon(icons::PLUS, theme.ink_2))
            .on_click(cx.listener(move |this, _, window, cx| {
                if !plus_open {
                    this.open_plus(window, cx);
                }
            }));
        let offer = self.offered.as_ref().filter(|_| !self.started).map(|page| {
            div()
                .id("thread-offered-page")
                .relative()
                .children(super::trace("thread-offered-page".into()))
                .ml(px(space::S1))
                .h(px(size::CONTROL - 6.))
                .max_w(px(240.))
                .pl(px(space::S2 - 1.))
                .pr(px(space::S2 + 1.))
                .flex()
                .items_center()
                .gap(px(space::S2 - 2.))
                .rounded_full()
                .border_1()
                .border_color(theme.line)
                .cursor_pointer()
                .caption()
                .text_color(theme.ink_2)
                .hover(|chip| chip.bg(theme.fill_hover))
                .child(crate::ui::icon(icons::PLUS, theme.ink_3).size(px(size::ICON - 5.)))
                .child(crate::favicons::render(
                    page.icon.as_ref(),
                    crate::favicons::Ground::of(theme),
                    size::ICON - 2.,
                ))
                .child(div().min_w_0().truncate().child(page.title.clone()))
                .on_click(cx.listener(|this, _, _, cx| this.accept_offer(cx)))
        });
        div()
            .h(px(size::CONTROL + space::S4))
            .pl(px(space::S2 + 2.))
            .pr(px(space::S2))
            .flex()
            .items_center()
            .gap(px(space::S1))
            .child(plus)
            .children(offer)
            .child(div().flex_1())
            .child(self.render_model_chip(cx))
            .child(self.render_send(running, empty, cx))
    }

    fn render_model_chip(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let open = matches!(self.menu, Some(Menu::Picker(_)));
        let chip = div()
            .id("thread-model-chip")
            .relative()
            .children(super::trace("thread-model-chip".into()))
            .h(px(size::CONTROL - 2.))
            .px(px(space::S2 + 1.))
            .flex()
            .items_center()
            .gap(px(space::S2 - 2.))
            .rounded(px(radius::MEDIUM))
            .cursor_pointer()
            .text_color(theme.ink_2)
            .when(open, |chip| chip.bg(theme.fill))
            .hover(|chip| chip.bg(theme.fill_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                if !open {
                    this.open_picker(window, cx);
                }
            }));
        if self.instances.is_empty() {
            return chip.child(if self.context.checking_accounts {
                "Finding your models…"
            } else {
                "Connect ChatGPT or Claude"
            });
        }
        if self.needs_account() {
            return chip.child("Choose a model");
        }
        let (name, _) = self.pick.label(&self.instances);
        // How hard it thinks, as the picker draws it: lit up to the level.
        let model = self.pick.model(&self.instances);
        let efforts = model.map_or(0, |model| model.efforts.len());
        let level = model.and_then(|model| {
            let effort = self.pick.effort(&self.instances)?;
            model.efforts.iter().position(|item| *item == effort)
        });
        chip.child(crate::ai::model_menu::logo(
            &self.pick.choice.provider,
            theme.dark,
            size::ICON - 1.,
        ))
        .child(div().strong().text_color(theme.ink).child(name))
        .when(
            self.pick.fast && self.pick.choice.provider == "codex",
            |chip| {
                chip.child(crate::ui::icon(icons::BOLT, theme.accent_ink).size(px(size::ICON - 4.)))
            },
        )
        .when_some(level.filter(|_| efforts > 0), |chip, level| {
            chip.child(crate::ai::picker::bars(
                level,
                efforts,
                theme.ink_2,
                theme.line_strong,
            ))
        })
        .child(crate::ui::icon(icons::CHEVRON_DOWN, theme.ink_3).size(px(size::ICON - 5.)))
    }

    /// The + menu: what can go with the prompt. Each section is a heading
    /// and its rows, so other work can add one (tools for this thread).
    fn render_plus(&self, selected: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let row = |index: usize, item: PlusItem| {
            let (id, path, label, hint) = match item {
                PlusItem::Files => ("plus-files", icons::FILE, "Files", Some("Ctrl U")),
                PlusItem::Tabs => ("plus-tabs", icons::SPACES, "Tabs", Some("@")),
                PlusItem::Library => ("plus-library", icons::LIBRARY, "From the Library", None),
            };
            div()
                .id(id)
                .h(px(size::CONTROL + 2.))
                .px(px(space::S2))
                .flex()
                .items_center()
                .gap(px(space::S2 + 2.))
                .rounded(px(radius::MEDIUM))
                .cursor_pointer()
                .when(index == selected, |row| row.bg(theme.selected))
                .hover(|row| row.bg(theme.fill_hover))
                .child(crate::ui::icon(path, theme.ink_2))
                .child(div().flex_1().child(label))
                .children(hint.map(|hint| crate::ui::keycap(hint, theme)))
                .on_click(cx.listener(move |this, _, window, cx| this.run_plus(item, window, cx)))
                .into_any_element()
        };
        let sections: [(&str, Vec<AnyElement>); 1] = [(
            "Add to this prompt",
            PLUS.iter()
                .enumerate()
                .map(|(index, item)| row(index, *item))
                .collect(),
        )];
        div()
            .id("thread-plus-menu")
            .track_focus(&self.menu_focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                cx.stop_propagation();
                let key = event.keystroke.key.clone();
                this.plus_key(&key, window, cx);
            }))
            .flex()
            .flex_col()
            .children(sections.into_iter().flat_map(|(heading, rows)| {
                std::iter::once(
                    div()
                        .px(px(space::S2))
                        .pt(px(space::S1))
                        .pb(px(space::S1))
                        .caption()
                        .strong()
                        .text_color(theme.ink_3)
                        .child(heading)
                        .into_any_element(),
                )
                .chain(rows)
            }))
            .into_any_element()
    }
}
