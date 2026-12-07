//! The Library covers the page area beside the sidebar. It searches History,
//! Later, Saved and Downloads, and shows the selected task on the right.
//!
//! It is a GPUI window of its own that the engine keeps over the page, as
//! the command bar is. The shell owns the records (library.rs) and sends a
//! fresh copy whenever they change; every action goes back to the shell.

use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, KeyBinding,
    Subscription, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle,
    WindowKind, WindowOptions, actions, div, point, prelude::*, px, size, svg,
};
use jaal_engine::{Download, DownloadAction, DownloadState, Engine, NativeView};

use crate::downloads;
use crate::favicons::Favicons;
use crate::icons;
use crate::library::{self, Library, Named, SnoozeChoice, Task};
use crate::log;
use crate::shell::{Shell, favicon, split_url};
use crate::sidebar::Id;
use crate::text_input::{TextInput, TextInputEvent};
use crate::theme::{FONT, PAGE_RADIUS, Theme, oklch};

actions!(library_view, [CloseLibrary]);

const CONTEXT: &str = "Library";
const LIST_WIDTH: f32 = 340.;

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseLibrary, Some(CONTEXT))]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Journal,
    Later,
    Saved,
    Downloads,
}

impl Section {
    fn label(self) -> &'static str {
        match self {
            Self::Journal => "History",
            Self::Later => "Later",
            Self::Saved => "Saved",
            Self::Downloads => "Downloads",
        }
    }
}

#[derive(Clone)]
pub struct Snapshot {
    pub library: Library,
    pub downloads: Vec<Download>,
    pub spaces: Vec<(Id, String)>,
    pub theme: Theme,
    pub(crate) favicons: Favicons,
    pub(crate) threads: Vec<crate::ai::Thread>,
}

pub struct LibraryView {
    shell: WeakEntity<Shell>,
    engine: Engine,
    engine_window: jaal_engine::Window,
    pub view: NativeView,
    data: Snapshot,
    section: Section,
    selected: Option<Id>,
    query: Entity<TextInput>,
    query_text: String,
    renaming: Option<Entity<TextInput>>,
    later_menu: bool,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl LibraryView {
    pub fn open(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        data: Snapshot,
        section: Section,
        placement: jaal_engine::Placement,
        cx: &mut App,
    ) -> Option<(WindowHandle<LibraryView>, NativeView)> {
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        point(px(0.), px(0.)),
                        size(px(1000.), px(700.)),
                    ))),
                    titlebar: Some(gpui::TitlebarOptions {
                        title: None,
                        appears_transparent: false,
                        traffic_light_position: None,
                    }),
                    focus: false,
                    show: false,
                    kind: WindowKind::PopUp,
                    is_movable: false,
                    is_resizable: false,
                    is_minimizable: false,
                    window_background: WindowBackgroundAppearance::Opaque,
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        LibraryView::new(shell, engine, engine_window, data, section, window, cx)
                    })
                },
            )
            .map_err(|error| log(&format!("ui: library window: {error}")))
            .ok()?;
        let view = window
            .update(cx, |library, window, _| {
                crate::activate(window);
                library.view
            })
            .ok()?;
        engine
            .attach_view(
                engine_window,
                view,
                jaal_engine::ViewOptions::opaque(placement),
            )
            .ok()?;
        Some((window, view))
    }

    pub(crate) fn new(
        shell: WeakEntity<Shell>,
        engine: Engine,
        engine_window: jaal_engine::Window,
        data: Snapshot,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let theme = &data.theme;
        let query = cx.new(|cx| {
            TextInput::new(
                "Search the Library",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            )
        });
        window.focus(&query.focus_handle(cx));
        let subscriptions =
            vec![
                cx.subscribe_in(
                    &query,
                    window,
                    |this: &mut Self, _, event, _, cx| match event {
                        TextInputEvent::Changed(text) => {
                            this.query_text = text.clone();
                            this.selected = None;
                            cx.notify();
                        }
                        TextInputEvent::Submit(_) => {
                            if let Some(id) = this
                                .selected
                                .or_else(|| this.visible().first().map(|task| task.id))
                            {
                                this.call(cx, move |shell, cx| shell.open_task(id, cx));
                            }
                        }
                        TextInputEvent::Cancel => this.close(cx),
                    },
                ),
            ];
        let view = crate::native_view(window);
        LibraryView {
            shell,
            engine,
            engine_window,
            view,
            data,
            section,
            selected: None,
            query,
            query_text: String::new(),
            renaming: None,
            later_menu: false,
            focus_handle: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    pub fn update_data(&mut self, data: Snapshot, cx: &mut Context<Self>) {
        self.data = data;
        cx.notify();
    }

    pub fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.selected = None;
        self.later_menu = false;
        cx.notify();
    }

    pub(super) fn focus_search(&self, window: &mut Window, cx: &App) {
        window.focus(&self.query.focus_handle(cx));
    }

    fn call(
        &self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Shell, &mut Context<Shell>) + 'static,
    ) {
        let shell = self.shell.clone();
        // The shell may close this window; it does so outside this update.
        cx.defer(move |cx| {
            let _ = shell.update(cx, action);
        });
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.call(cx, |shell, cx| shell.close_library(true, cx));
    }

    fn visible(&self) -> Vec<&Task> {
        let library = &self.data.library;
        if !self.query_text.trim().is_empty() {
            return library.search(&self.query_text);
        }
        match self.section {
            Section::Journal => library.tasks.iter().rev().collect(),
            Section::Later => library.waiting(),
            Section::Saved => library
                .tasks
                .iter()
                .rev()
                .filter(|task| task.saved)
                .collect(),
            Section::Downloads => Vec::new(),
        }
    }

    fn space_name(&self, id: Id) -> String {
        self.data
            .spaces
            .iter()
            .find(|(space, _)| *space == id)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| "A deleted space".into())
    }

    fn start_rename(&mut self, task: &Task, window: &mut Window, cx: &mut Context<Self>) {
        let theme = &self.data.theme;
        let id = task.id;
        let input = cx.new(|cx| {
            let mut input = TextInput::new(
                "Name",
                theme.ink.into(),
                theme.ink_3.into(),
                theme.accent.into(),
                cx,
            );
            input.set_text(task.title.clone(), cx);
            input.select_all_text(cx);
            input
        });
        window.focus(&input.focus_handle(cx));
        self._subscriptions.push(cx.subscribe_in(
            &input,
            window,
            move |this: &mut Self, _, event, window, cx| match event {
                TextInputEvent::Submit(text) => {
                    let text = text.clone();
                    this.renaming = None;
                    this.call(cx, move |shell, cx| shell.rename_task(id, &text, cx));
                    window.focus(&this.focus_handle);
                }
                TextInputEvent::Cancel => {
                    this.renaming = None;
                    window.focus(&this.focus_handle);
                    cx.notify();
                }
                TextInputEvent::Changed(_) => {}
            },
        ));
        self.renaming = Some(input);
        cx.notify();
    }
}

impl Focusable for LibraryView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn button(
    id: impl Into<gpui::ElementId>,
    theme: &Theme,
    primary: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(7.))
        .rounded(px(9.))
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .when(primary, |button| {
            button.bg(theme.accent).text_color(theme.on_accent)
        })
        .when(!primary, |button| {
            button
                .bg(theme.fill)
                .text_color(theme.ink)
                .hover(|style| style.bg(theme.fill_press))
        })
}

fn icon(path: &'static str, color: gpui::Rgba) -> impl IntoElement {
    svg().path(path).size(px(15.)).flex_none().text_color(color)
}

impl LibraryView {
    fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.data.theme;
        let searching = !self.query_text.trim().is_empty();
        let library = &self.data.library;
        let running = self
            .data
            .downloads
            .iter()
            .filter(|download| download.state == DownloadState::InProgress)
            .count();
        let tab = |id: &'static str, path: &'static str, count: usize, which: Section| {
            let on = self.section == which && !searching;
            div()
                .id(id)
                .h(px(32.))
                .px(px(11.))
                .flex()
                .items_center()
                .gap(px(7.))
                .rounded(px(9.))
                .text_size(px(13.5))
                .when(on, |tab| tab.bg(theme.fill_press).text_color(theme.ink))
                .when(!on, |tab| {
                    tab.text_color(theme.ink_2)
                        .hover(|style| style.bg(theme.fill_hover))
                })
                .child(icon(path, if on { theme.ink_2 } else { theme.ink_3 }))
                .child(which.label())
                .when(count > 0, |tab| {
                    tab.child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.ink_3)
                            .child(count.to_string()),
                    )
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.query
                        .update(cx, |input, cx| input.set_text(String::new(), cx));
                    this.query_text.clear();
                    this.show_section(which, cx);
                    window.focus(&this.focus_handle);
                }))
        };
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(tab("library-journal", icons::FILE, 0, Section::Journal))
            .child(tab(
                "library-later",
                icons::CLOCK,
                library.waiting().len(),
                Section::Later,
            ))
            .child(tab(
                "library-saved",
                icons::BOOKMARK,
                library.tasks.iter().filter(|task| task.saved).count(),
                Section::Saved,
            ))
            .child(tab(
                "library-downloads",
                icons::DOWNLOAD,
                running,
                Section::Downloads,
            ))
    }

    fn page_favicon(&self, url: &str, host: &str) -> AnyElement {
        let image = self.data.favicons.image(url);
        favicon(host, image.as_ref(), &self.data.theme)
    }

    fn render_row(&self, task: &Task, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let on = self.selected == Some(task.id);
        let url = task.last_page().map_or("", |page| page.url.as_str());
        let (host, _) = split_url(url);
        let meta = match (&task.later, task.pages.len()) {
            (Some(later), _) if self.section == Section::Later => {
                format!("{} · {}", self.space_name(task.space), later.label)
            }
            (_, 1) => format!("{} · {host}", self.space_name(task.space)),
            (_, count) => {
                let minutes = task.minutes();
                let length = if minutes >= 1 {
                    format!(" · {minutes} min")
                } else {
                    String::new()
                };
                format!("{} · {count} pages{length}", self.space_name(task.space))
            }
        };
        let id = task.id;
        div()
            .id(("task", id as usize))
            .group("task")
            .min_h(px(54.))
            .px(px(10.))
            .py(px(8.))
            .flex()
            .items_center()
            .gap(px(11.))
            .rounded(px(10.))
            .when(on, |row| row.bg(theme.fill_press))
            .when(!on, |row| row.hover(|style| style.bg(theme.fill_hover)))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.selected = Some(id);
                this.later_menu = false;
                this.renaming = None;
                if event.click_count() >= 2 {
                    this.call(cx, move |shell, cx| shell.open_task(id, cx));
                }
                cx.notify();
            }))
            .child(self.page_favicon(url, &host))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.5))
                            .text_color(theme.ink)
                            .child(task.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(theme.ink_2)
                            .child(meta),
                    ),
            )
            .when(task.later.is_some(), |row| {
                row.child(icon(icons::CLOCK, theme.ink_3))
            })
            .when(task.saved, |row| {
                row.child(icon(icons::BOOKMARK, theme.ink_3))
            })
            .into_any_element()
    }

    fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let tasks = self.visible();
        let now = library::now();
        let offset = library::local_offset();
        let mut children: Vec<AnyElement> = Vec::new();
        let header = |text: String| {
            div()
                .pt(px(12.))
                .pb(px(4.))
                .px(px(10.))
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.ink_3)
                .child(text)
                .into_any_element()
        };
        let searching = !self.query_text.trim().is_empty();
        let mut has_threads = false;
        if self.section == Section::Journal {
            let query = self.query_text.trim().to_lowercase();
            let threads: Vec<_> = self
                .data
                .threads
                .iter()
                .filter(|thread| thread.title.to_lowercase().contains(&query))
                .collect();
            if !threads.is_empty() {
                has_threads = true;
                children.push(header("Threads".into()));
                children.extend(threads.into_iter().map(|thread| {
                    let id = thread.id.clone();
                    div()
                        .id(gpui::SharedString::from(format!("library-ai-thread-{id}")))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(10.))
                        .py(px(9.))
                        .rounded(px(8.))
                        .text_size(px(13.))
                        .text_color(theme.ink)
                        .hover(|row| row.bg(theme.fill_hover))
                        .child(icon(icons::FILE, theme.ink_3))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(thread.title.clone()),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let shell = this.shell.clone();
                            let id = id.clone();
                            cx.defer(move |cx| {
                                let _ = shell.update(cx, |shell, cx| shell.reopen_thread(&id, cx));
                            });
                        }))
                        .into_any_element()
                }));
            }
        }
        if self.section == Section::Journal && !searching {
            let waiting = self.data.library.waiting();
            if let Some(next) = waiting.first() {
                let label = next
                    .later
                    .as_ref()
                    .map(|later| later.label.to_lowercase())
                    .unwrap_or_default();
                children.push(
                    div()
                        .id("later-banner")
                        .mt(px(4.))
                        .h(px(40.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .rounded(px(10.))
                        .bg(theme.accent_fill)
                        .text_color(theme.accent_ink)
                        .text_size(px(13.))
                        .child(icon(icons::CLOCK, theme.accent_ink))
                        .child(
                            div().flex_1().truncate().child(format!(
                                "{} waiting in Later · next {label}",
                                waiting.len()
                            )),
                        )
                        .child(icon(icons::CHEVRON, theme.accent_ink))
                        .on_click(
                            cx.listener(|this, _, _, cx| this.show_section(Section::Later, cx)),
                        )
                        .into_any_element(),
                );
            }
        }
        if tasks.is_empty() && !has_threads {
            let text = if searching {
                format!("Nothing you read matches “{}”.", self.query_text.trim())
            } else {
                match self.section {
                    Section::Journal => "Closed and archived tabs show up here.".into(),
                    Section::Later => "Nothing is waiting. Snooze a tab from its menu and it comes back here first.".into(),
                    Section::Saved => "Nothing saved yet. Save a task from its page here.".into(),
                    Section::Downloads => String::new(),
                }
            };
            children.push(
                div()
                    .p(px(24.))
                    .text_size(px(13.))
                    .text_color(theme.ink_3)
                    .child(text)
                    .into_any_element(),
            );
        }
        let mut last_header = String::new();
        for task in tasks {
            let heading = if self.section == Section::Later && !searching {
                task.later
                    .as_ref()
                    .map(|later| later.label.clone())
                    .unwrap_or_default()
            } else {
                library::day_label(task.closed, now, offset)
            };
            if heading != last_header {
                children.push(header(heading.clone()));
                last_header = heading;
            }
            children.push(self.render_row(task, cx));
        }
        div()
            .id("library-list")
            .w(gpui::relative(0.40))
            .max_w(px(LIST_WIDTH))
            .h_full()
            .flex_none()
            .px(px(8.))
            .pb(px(16.))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .children(children)
            .into_any_element()
    }

    fn render_detail(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let Some(task) = self
            .selected
            .and_then(|id| self.data.library.task(id))
            .or_else(|| self.visible().first().copied())
        else {
            return div()
                .flex_1()
                .p(px(32.))
                .text_color(theme.ink_3)
                .child("Pick something on the left.")
                .into_any_element();
        };
        let id = task.id;
        let offset = library::local_offset();
        let now = library::now();
        let kick = format!(
            "{}, {} – {} · {}",
            library::day_label(task.closed, now, offset),
            library::clock(task.opened, offset),
            library::clock(task.closed, offset),
            self.space_name(task.space)
        );
        let named = match task.named {
            Named::Search => "Named after the search that started it.",
            Named::Longest => "Named after the page you spent longest on.",
            Named::You => "You named this.",
        };
        let title: AnyElement = match &self.renaming {
            Some(input) => div()
                .h(px(40.))
                .px(px(10.))
                .flex()
                .items_center()
                .rounded(px(9.))
                .bg(theme.raised)
                .border_2()
                .border_color(theme.accent)
                .text_size(px(22.))
                .child(input.clone())
                .into_any_element(),
            None => div()
                .id("task-title")
                .text_size(px(24.))
                .line_height(px(30.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.ink)
                .child(task.title.clone())
                .on_click({
                    let task = task.clone();
                    cx.listener(move |this, _, window, cx| this.start_rename(&task, window, cx))
                })
                .into_any_element(),
        };
        let last = task.last_page();
        let stopped = last.map(|page| {
            let (host, _) = split_url(&page.url);
            let url = page.url.clone();
            div()
                .id("stopped")
                .mt(px(16.))
                .p(px(14.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(px(12.))
                .bg(theme.fill_hover)
                .hover(|style| style.bg(theme.fill))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let url = url.clone();
                    this.call(cx, move |shell, cx| shell.open_task_page(id, &url, cx));
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.ink_2)
                        .child(icon(icons::PLAY, theme.accent))
                        .child("You stopped here"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(9.))
                        .child(self.page_favicon(&page.url, &host))
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(page.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.ink_3)
                                .child(host.clone()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.ink_3)
                        .child("The last page you had in front"),
                )
        });
        let others: Vec<AnyElement> = task
            .pages
            .iter()
            .rev()
            .skip(1)
            .enumerate()
            .map(|(index, page)| {
                let (host, _) = split_url(&page.url);
                let url = page.url.clone();
                div()
                    .id(("task-page", index))
                    .h(px(40.))
                    .px(px(10.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .rounded(px(9.))
                    .hover(|style| style.bg(theme.fill_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let url = url.clone();
                        this.call(cx, move |shell, cx| shell.open_task_page(id, &url, cx));
                    }))
                    .child(self.page_favicon(&page.url, &host))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(page.title.clone()),
                    )
                    .child(div().text_size(px(12.)).text_color(theme.ink_3).child(host))
                    .into_any_element()
            })
            .collect();
        let later_status = task.later.as_ref().map(|later| {
            div()
                .mt(px(14.))
                .h(px(44.))
                .px(px(12.))
                .flex()
                .items_center()
                .gap(px(9.))
                .rounded(px(10.))
                .bg(theme.accent_fill)
                .text_color(theme.accent_ink)
                .child(icon(icons::CLOCK, theme.accent_ink))
                .child(div().flex_1().child(library::comes_back(later)))
                .child(
                    button("later-open-now", theme, false)
                        .h(px(28.))
                        .child("Open now")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.call(cx, move |shell, cx| shell.open_task(id, cx));
                        })),
                )
        });
        let choices = library::snooze_choices(now, offset);
        let later_menu = self.later_menu.then(|| {
            div()
                .absolute()
                .top(px(38.))
                .left_0()
                .w(px(220.))
                .p(px(5.))
                .flex()
                .flex_col()
                .rounded(px(12.))
                .bg(theme.menu)
                .border_1()
                .border_color(theme.glass_edge)
                .shadow(theme.glass_shadow.clone())
                .occlude()
                .children(choices.into_iter().enumerate().map(
                    |(index, SnoozeChoice { label, wake, when })| {
                        div()
                            .id(("snooze-choice", index))
                            .h(px(30.))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .rounded(px(7.))
                            .hover(|style| style.bg(theme.fill))
                            .child(div().flex_1().child(label.clone()))
                            .child(div().text_size(px(12.)).text_color(theme.ink_3).child(when))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.later_menu = false;
                                let label = label.clone();
                                this.call(cx, move |shell, cx| {
                                    shell.snooze_task(id, wake, &label, cx)
                                });
                            }))
                    },
                ))
        });
        let open_label = if task.later.is_some() {
            "Open now"
        } else if task.pages.len() > 1 {
            "Resume task"
        } else {
            "Open"
        };
        let _ = window;
        div()
            .id("library-detail")
            .flex_1()
            .h_full()
            .min_w_0()
            .px(px(32.))
            .py(px(24.))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(theme.line)
            .child(
                div()
                    .text_size(px(12.5))
                    .text_color(theme.ink_3)
                    .child(kick),
            )
            .child(div().mt(px(8.)).child(title))
            .child(
                div()
                    .mt(px(4.))
                    .flex()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .text_color(theme.ink_3)
                    .child(named)
                    .when(
                        task.named != Named::You && self.renaming.is_none(),
                        |line| {
                            let task = task.clone();
                            line.child(
                                div()
                                    .id("rename-link")
                                    .text_color(theme.accent_ink)
                                    .child("Rename")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.start_rename(&task, window, cx)
                                    })),
                            )
                        },
                    ),
            )
            .children(later_status)
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        button("task-open", theme, true)
                            .child(icon(icons::PLAY, theme.on_accent))
                            .child(open_label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.call(cx, move |shell, cx| shell.open_task(id, cx));
                            })),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                button("task-later", theme, false)
                                    .child(icon(icons::CLOCK, theme.ink_2))
                                    .child("Later")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.later_menu = !this.later_menu;
                                        cx.notify();
                                    })),
                            )
                            .children(later_menu),
                    )
                    .child(
                        button("task-save", theme, false)
                            .child(icon(
                                icons::BOOKMARK,
                                if task.saved {
                                    theme.accent_ink
                                } else {
                                    theme.ink_2
                                },
                            ))
                            .child(if task.saved { "Saved" } else { "Save" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.call(cx, move |shell, cx| shell.toggle_task_saved(id, cx));
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("task-forget")
                            .h(px(32.))
                            .px(px(12.))
                            .flex()
                            .items_center()
                            .rounded(px(9.))
                            .text_color(theme.ink_2)
                            .hover(|style| style.bg(theme.fill))
                            .child("Forget")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.selected = None;
                                this.call(cx, move |shell, cx| shell.forget_task(id, cx));
                            })),
                    ),
            )
            .child(
                div().mt(px(14.)).flex().gap(px(6.)).children(
                    [
                        format!(
                            "{} {}",
                            task.pages.len(),
                            if task.pages.len() == 1 {
                                "page"
                            } else {
                                "pages"
                            }
                        ),
                        match task.minutes() {
                            0 => "under a minute".to_string(),
                            minutes => format!("{minutes} min"),
                        },
                        match task.how {
                            library::How::Closed => "closed".to_string(),
                            library::How::Archived => "went to sleep".to_string(),
                            library::How::Snoozed => "snoozed".to_string(),
                        },
                    ]
                    .into_iter()
                    .map(|fact| {
                        div()
                            .h(px(26.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .rounded(px(7.))
                            .bg(theme.fill)
                            .text_size(px(12.5))
                            .text_color(theme.ink_2)
                            .child(fact)
                    }),
                ),
            )
            .children(stopped)
            .when(!others.is_empty(), |detail| {
                detail
                    .child(
                        div()
                            .mt(px(18.))
                            .mb(px(4.))
                            .px(px(10.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.ink_3)
                            .child("Also in this task"),
                    )
                    .children(others)
            })
            .into_any_element()
    }

    fn render_downloads(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.data.theme;
        let rows: Vec<AnyElement> = self
            .data
            .downloads
            .iter()
            .map(|download| {
                let id = download.id;
                let ext = download
                    .name
                    .rsplit_once('.')
                    .map(|(_, ext)| ext.to_uppercase())
                    .filter(|ext| ext.len() <= 4)
                    .unwrap_or_else(|| "FILE".into());
                let done = download.state == DownloadState::Complete;
                let act = |action: DownloadAction| {
                    cx.listener(move |this: &mut Self, _, _, cx| {
                        log(&format!("ui: download {id} {action:?}"));
                        if let Err(error) =
                            this.engine.act_on_download(this.engine_window, id, action)
                        {
                            log(&format!("ui: could not {action:?} download {id}: {error}"));
                        }
                        this.call(cx, |shell, cx| shell.refresh_downloads(cx));
                    })
                };
                div()
                    .id(("library-download", id as usize))
                    .h(px(56.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .rounded(px(10.))
                    .hover(|style| style.bg(theme.fill_hover))
                    .when(done && download.file_exists, |row| {
                        row.on_click(act(DownloadAction::Open))
                    })
                    .child(
                        div()
                            .w(px(38.))
                            .h(px(26.))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .bg(oklch(0.55, 0.03, theme.hue, 1.))
                            .text_size(px(10.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(gpui::white())
                            .child(ext),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.ink)
                                    .child(download.name.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(12.))
                                    .text_color(theme.ink_3)
                                    .child(format!(
                                        "{} · {}",
                                        downloads::status(download),
                                        download.host
                                    )),
                            ),
                    )
                    .when(done && download.file_exists, |row| {
                        row.child(
                            button(("library-download-folder", id as usize), theme, false)
                                .h(px(28.))
                                .child("Show in folder")
                                .on_click(act(DownloadAction::ShowInFolder)),
                        )
                    })
                    .when(download.state == DownloadState::InProgress, |row| {
                        row.child(
                            button(("library-download-cancel", id as usize), theme, false)
                                .h(px(28.))
                                .child("Cancel")
                                .on_click(act(DownloadAction::Cancel)),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        div()
            .id("library-downloads-list")
            .flex_1()
            .h_full()
            .px(px(24.))
            .py(px(8.))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .when(rows.is_empty(), |list| {
                list.child(
                    div()
                        .p(px(16.))
                        .text_color(theme.ink_3)
                        .child("Nothing downloaded yet."),
                )
            })
            .children(rows)
            .into_any_element()
    }
}

impl Render for LibraryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.data.theme.clone();
        let searching = !self.query_text.trim().is_empty();
        let page_bg = if theme.dark {
            oklch(0.17, 0.006, theme.hue, 1.)
        } else {
            oklch(1., 0., 0., 1.)
        };
        let body = if self.section == Section::Downloads && !searching {
            self.render_downloads(cx)
        } else {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(self.render_list(cx))
                .child(self.render_detail(window, cx))
                .into_any_element()
        };
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &CloseLibrary, _, cx| this.close(cx)))
            .size_full()
            .flex()
            .flex_col()
            .rounded(px(PAGE_RADIUS))
            .relative()
            .child(crate::overlay::body("library", PAGE_RADIUS, 0.))
            .bg(page_bg)
            .font_family(FONT)
            .text_size(px(13.5))
            .line_height(px(19.))
            .text_color(theme.ink)
            .child(
                div()
                    .px(px(20.))
                    .pt(px(18.))
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(22.))
                                    .line_height(px(28.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(if searching {
                                        "Search results"
                                    } else {
                                        self.section.label()
                                    }),
                            )
                            .child(
                                div()
                                    .w(gpui::relative(0.55))
                                    .max_w(px(360.))
                                    .h(px(36.))
                                    .px(px(10.))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .rounded(px(8.))
                                    .bg(theme.fill)
                                    .child(icon(icons::SEARCH, theme.ink_3))
                                    .child(div().flex_1().min_w_0().child(self.query.clone())),
                            ),
                    )
                    .child(self.render_tabs(cx))
                    .child(div().h(px(1.)).bg(theme.line)),
            )
            .child(body)
    }
}
