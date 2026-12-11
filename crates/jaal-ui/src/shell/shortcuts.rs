use jaal_engine::{Key, TabCommand};

const VK_K: u32 = 0x4b;
const VK_L: u32 = 0x4c;
const VK_T: u32 = 0x54;
const VK_W: u32 = 0x57;
const VK_F11: u32 = 0x7a;
const VK_H: u32 = 0x48;
const VK_F: u32 = 0x46;
const VK_G: u32 = 0x47;
const VK_F3: u32 = 0x72;
const VK_S: u32 = 0x53;
const VK_R: u32 = 0x52;
const VK_P: u32 = 0x50;
const VK_I: u32 = 0x49;
const VK_J: u32 = 0x4a;
const VK_C: u32 = 0x43;
const VK_U: u32 = 0x55;
const VK_0: u32 = 0x30;
const VK_1: u32 = 0x31;
const VK_9: u32 = 0x39;
const VK_F5: u32 = 0x74;
const VK_F12: u32 = 0x7b;
const VK_LEFT: u32 = 0x25;
const VK_RIGHT: u32 = 0x27;
const VK_TAB: u32 = 0x09;
const VK_ESCAPE: u32 = 0x1b;
const VK_DELETE: u32 = 0x2e;
const VK_PRIOR: u32 = 0x21;
const VK_NEXT: u32 = 0x22;
const VK_ADD: u32 = 0x6b;
const VK_SUBTRACT: u32 = 0x6d;
const VK_NUMPAD0: u32 = 0x60;
// The keys right of 0 on a US keyboard: =/+ and -/_. Ctrl and + is Ctrl,
// Shift and = there.
const VK_OEM_PLUS: u32 = 0xbb;
const VK_OEM_COMMA: u32 = 0xbc;
const VK_OEM_MINUS: u32 = 0xbd;

fn ctrl(code: u32) -> Key {
    Key {
        ctrl: true,
        ..plain(code)
    }
}

fn plain(code: u32) -> Key {
    Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
        meta: false,
    }
}

fn alt(code: u32) -> Key {
    Key {
        alt: true,
        ..plain(code)
    }
}

fn shift(code: u32) -> Key {
    Key {
        shift: true,
        ..plain(code)
    }
}

fn ctrl_shift(code: u32) -> Key {
    Key {
        shift: true,
        ..ctrl(code)
    }
}

/// The shortcuts a page must never get, because the user expects them to
/// work whatever the page does. The engine asks this from the middle of
/// Chrome's key handling, so it only looks the key up.
pub fn is_reserved_shortcut(key: Key) -> bool {
    // Chrome reserves switching tabs too: a page never gets Ctrl+Tab.
    key == ctrl(VK_T)
        || key == ctrl(VK_W)
        || key == ctrl(VK_L)
        || key == ctrl(VK_J)
        || key == ctrl(VK_OEM_COMMA)
        || key == ctrl_shift(VK_T)
        || key == ctrl(VK_TAB)
        || key == ctrl_shift(VK_TAB)
        || key == ctrl(VK_NEXT)
        || key == ctrl(VK_PRIOR)
}

/// What a key that came back from the engine does. Reserved keys arrive
/// before the page saw them; the rest only after the page left them alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    OpenSettings,
    NewTab,
    CloseTab,
    FocusAddress,
    ToggleCommandBar,
    ToggleFullscreen,
    ReopenClosedTab,
    ShowHistory,
    ShowRewind,
    Find,
    FindNext,
    FindPrevious,
    ToggleSidebar,
    Reload,
    ReloadHard,
    GoBack,
    GoForward,
    Command(TabCommand),
    ShowDownloads,
    ToggleLibraryPeek,
    OpenAsk,
    ClearBrowsingData,
    NextTab,
    PreviousTab,
    /// Ctrl+1 to Ctrl+8: that tab in the sidebar's order, from 1. Ctrl+9 is
    /// [`Shortcut::LastTab`], as in Chrome.
    SelectTab(usize),
    LastTab,
}

impl Shortcut {
    /// The Library section a Library shortcut opens.
    pub fn library_section(self) -> crate::library_view::Section {
        use crate::library_view::Section;
        match self {
            Self::ShowRewind => Section::Rewind,
            Self::ShowDownloads => Section::Downloads,
            _ => Section::History,
        }
    }

    /// Whether it works on the page itself. Settings and the Library cover
    /// the page, so these would act on one the user can't see.
    pub fn acts_on_page(self) -> bool {
        match self {
            Self::Find
            | Self::FindNext
            | Self::FindPrevious
            | Self::Reload
            | Self::ReloadHard
            | Self::GoBack
            | Self::GoForward => true,
            Self::Command(command) => command != TabCommand::TaskManager,
            _ => false,
        }
    }
}

pub fn shortcut_for(key: Key) -> Option<Shortcut> {
    if key == ctrl(VK_OEM_COMMA) {
        Some(Shortcut::OpenSettings)
    } else if key == ctrl(VK_T) {
        Some(Shortcut::NewTab)
    } else if key == ctrl_shift(VK_T) {
        Some(Shortcut::ReopenClosedTab)
    } else if key == ctrl(VK_H) {
        Some(Shortcut::ShowHistory)
    } else if key == ctrl_shift(VK_H) {
        Some(Shortcut::ShowRewind)
    } else if key == ctrl(VK_W) {
        Some(Shortcut::CloseTab)
    } else if key == ctrl(VK_L) {
        Some(Shortcut::FocusAddress)
    } else if key == ctrl_shift(VK_L) {
        Some(Shortcut::ToggleLibraryPeek)
    } else if key == ctrl(VK_K) {
        Some(Shortcut::ToggleCommandBar)
    } else if key == plain(VK_F11) {
        Some(Shortcut::ToggleFullscreen)
    } else if key == ctrl(VK_S) {
        Some(Shortcut::ToggleSidebar)
    } else if key == ctrl(VK_F) {
        Some(Shortcut::Find)
    } else if key == ctrl(VK_G) || key == plain(VK_F3) {
        Some(Shortcut::FindNext)
    } else if key == ctrl_shift(VK_G) || key == shift(VK_F3) {
        Some(Shortcut::FindPrevious)
    } else if key == ctrl(VK_R) || key == plain(VK_F5) {
        Some(Shortcut::Reload)
    } else if key == ctrl_shift(VK_R) || key == ctrl(VK_F5) || key == shift(VK_F5) {
        Some(Shortcut::ReloadHard)
    } else if key == alt(VK_LEFT) {
        Some(Shortcut::GoBack)
    } else if key == alt(VK_RIGHT) {
        Some(Shortcut::GoForward)
    } else if key == ctrl(VK_OEM_PLUS) || key == ctrl_shift(VK_OEM_PLUS) || key == ctrl(VK_ADD) {
        Some(Shortcut::Command(TabCommand::ZoomIn))
    } else if key == ctrl(VK_OEM_MINUS)
        || key == ctrl_shift(VK_OEM_MINUS)
        || key == ctrl(VK_SUBTRACT)
    {
        Some(Shortcut::Command(TabCommand::ZoomOut))
    } else if key == ctrl(VK_0) || key == ctrl(VK_NUMPAD0) {
        Some(Shortcut::Command(TabCommand::ZoomReset))
    } else if key == ctrl(VK_P) {
        Some(Shortcut::Command(TabCommand::Print))
    } else if key == plain(VK_F12) || key == ctrl_shift(VK_I) {
        Some(Shortcut::Command(TabCommand::DevTools))
    } else if key == ctrl_shift(VK_J) {
        Some(Shortcut::Command(TabCommand::DevToolsConsole))
    } else if key == ctrl_shift(VK_C) {
        Some(Shortcut::Command(TabCommand::DevToolsInspect))
    } else if key == ctrl(VK_U) {
        Some(Shortcut::Command(TabCommand::ViewSource))
    } else if key == shift(VK_ESCAPE) {
        Some(Shortcut::Command(TabCommand::TaskManager))
    } else if key == ctrl(VK_J) {
        Some(Shortcut::OpenAsk)
    } else if key == ctrl_shift(VK_DELETE) {
        Some(Shortcut::ClearBrowsingData)
    } else if key == ctrl(VK_TAB) || key == ctrl(VK_NEXT) {
        Some(Shortcut::NextTab)
    } else if key == ctrl_shift(VK_TAB) || key == ctrl(VK_PRIOR) {
        Some(Shortcut::PreviousTab)
    } else if key.ctrl && !key.shift && !key.alt && !key.meta && (VK_1..VK_9).contains(&key.code) {
        Some(Shortcut::SelectTab((key.code - VK_1 + 1) as usize))
    } else if key == ctrl(VK_9) {
        Some(Shortcut::LastTab)
    } else {
        None
    }
}

/// Hands the browser's shortcuts, as GPUI actions, to `run`. The sidebar,
/// the Library and Settings are windows of their own, and a key goes only to
/// the one with the keyboard, so each of them registers these.
pub(crate) fn on_shortcuts<V: 'static, E: gpui::InteractiveElement>(
    element: E,
    cx: &mut gpui::Context<V>,
    run: impl Fn(&mut V, Shortcut, &mut gpui::Window, &mut gpui::Context<V>) + Clone + 'static,
) -> E {
    use super::*;
    macro_rules! bind {
        ($($action:ty => $shortcut:expr),+ $(,)?) => {{
            let element = element;
            $(
                let each = run.clone();
                let element = element.on_action(cx.listener(move |view, _: &$action, window, cx| {
                    each(view, $shortcut, window, cx)
                }));
            )+
            element
        }};
    }
    bind!(
        NewTab => Shortcut::NewTab,
        OpenSettings => Shortcut::OpenSettings,
        CloseTab => Shortcut::CloseTab,
        FocusAddress => Shortcut::FocusAddress,
        ToggleCommandBar => Shortcut::ToggleCommandBar,
        ReopenClosedTab => Shortcut::ReopenClosedTab,
        ShowHistory => Shortcut::ShowHistory,
        crate::library_view::ShowRewind => Shortcut::ShowRewind,
        Find => Shortcut::Find,
        FindNext => Shortcut::FindNext,
        FindPrevious => Shortcut::FindPrevious,
        ToggleFullscreen => Shortcut::ToggleFullscreen,
        ToggleSidebar => Shortcut::ToggleSidebar,
        Reload => Shortcut::Reload,
        ReloadHard => Shortcut::ReloadHard,
        GoBack => Shortcut::GoBack,
        GoForward => Shortcut::GoForward,
        ZoomIn => Shortcut::Command(TabCommand::ZoomIn),
        ZoomOut => Shortcut::Command(TabCommand::ZoomOut),
        ZoomReset => Shortcut::Command(TabCommand::ZoomReset),
        Print => Shortcut::Command(TabCommand::Print),
        DevTools => Shortcut::Command(TabCommand::DevTools),
        DevToolsConsole => Shortcut::Command(TabCommand::DevToolsConsole),
        DevToolsInspect => Shortcut::Command(TabCommand::DevToolsInspect),
        ViewSource => Shortcut::Command(TabCommand::ViewSource),
        TaskManager => Shortcut::Command(TabCommand::TaskManager),
        OpenAsk => Shortcut::OpenAsk,
        ClearBrowsingData => Shortcut::ClearBrowsingData,
        NextTab => Shortcut::NextTab,
        PreviousTab => Shortcut::PreviousTab,
        SelectTab1 => Shortcut::SelectTab(1),
        SelectTab2 => Shortcut::SelectTab(2),
        SelectTab3 => Shortcut::SelectTab(3),
        SelectTab4 => Shortcut::SelectTab(4),
        SelectTab5 => Shortcut::SelectTab(5),
        SelectTab6 => Shortcut::SelectTab(6),
        SelectTab7 => Shortcut::SelectTab(7),
        SelectTab8 => Shortcut::SelectTab(8),
        SelectLastTab => Shortcut::LastTab,
    )
}

impl super::Shell {
    pub(super) fn reopen_shortcut_target(&mut self, cx: &mut gpui::Context<Self>) {
        if self.reopen_closed_tab(cx)
            && (self.settings_view.is_some() || self.library_view.is_some())
        {
            self.close_view_on_tab_activation = true;
            // Restoring a closed window brings no tab forward here, and a
            // later, unrelated tab must not close the view.
            cx.spawn(async move |shell, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                let _ = shell.update(cx, |shell, _| shell.close_view_on_tab_activation = false);
            })
            .detach();
        }
    }

    pub(super) fn finish_view_tab_activation(&mut self, cx: &mut gpui::Context<Self>) {
        if self.close_view_on_tab_activation {
            self.close_settings(false, cx);
            self.close_library(false, cx);
        }
    }

    pub(super) fn close_shortcut_target(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        if self.settings_view.is_some() {
            self.close_settings(true, cx);
        } else if self.library_view.is_some() {
            self.close_library(true, cx);
        } else if let Some(thread) = &self.selected_thread {
            self.shelve_thread(&thread.id.clone(), cx);
        } else if !self.selection.is_empty() && !self.typing(window, cx) {
            self.close_selection(cx);
        } else {
            self.close_active_tab();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: u32, ctrl: bool, shift: bool) -> Key {
        Key {
            code,
            shift,
            ctrl,
            alt: false,
            meta: false,
        }
    }

    #[test]
    fn page_shortcuts_are_told_apart_from_browser_shortcuts() {
        let page = [
            Shortcut::Find,
            Shortcut::Reload,
            Shortcut::GoBack,
            Shortcut::Command(TabCommand::ZoomIn),
            Shortcut::Command(TabCommand::Print),
        ];
        let browser = [
            Shortcut::NewTab,
            Shortcut::CloseTab,
            Shortcut::FocusAddress,
            Shortcut::ReopenClosedTab,
            Shortcut::NextTab,
            Shortcut::Command(TabCommand::TaskManager),
        ];
        assert!(page.iter().all(|shortcut| shortcut.acts_on_page()));
        assert!(!browser.iter().any(|shortcut| shortcut.acts_on_page()));
    }

    #[test]
    fn chromes_own_shortcuts_reach_chromes_commands() {
        let cases = [
            (key(VK_R, true, false), Shortcut::Reload),
            (key(VK_F5, false, false), Shortcut::Reload),
            (key(VK_R, true, true), Shortcut::ReloadHard),
            (key(VK_F5, true, false), Shortcut::ReloadHard),
            (alt(VK_LEFT), Shortcut::GoBack),
            (alt(VK_RIGHT), Shortcut::GoForward),
            // Ctrl and + is Ctrl, Shift and = on a US keyboard.
            (
                key(VK_OEM_PLUS, true, false),
                Shortcut::Command(TabCommand::ZoomIn),
            ),
            (
                key(VK_OEM_PLUS, true, true),
                Shortcut::Command(TabCommand::ZoomIn),
            ),
            (
                key(VK_ADD, true, false),
                Shortcut::Command(TabCommand::ZoomIn),
            ),
            (
                key(VK_OEM_MINUS, true, false),
                Shortcut::Command(TabCommand::ZoomOut),
            ),
            (
                key(VK_0, true, false),
                Shortcut::Command(TabCommand::ZoomReset),
            ),
            (key(VK_P, true, false), Shortcut::Command(TabCommand::Print)),
            (
                key(VK_F12, false, false),
                Shortcut::Command(TabCommand::DevTools),
            ),
            (
                key(VK_I, true, true),
                Shortcut::Command(TabCommand::DevTools),
            ),
            (
                key(VK_J, true, true),
                Shortcut::Command(TabCommand::DevToolsConsole),
            ),
            (
                key(VK_C, true, true),
                Shortcut::Command(TabCommand::DevToolsInspect),
            ),
            (
                key(VK_U, true, false),
                Shortcut::Command(TabCommand::ViewSource),
            ),
            (
                key(VK_ESCAPE, false, true),
                Shortcut::Command(TabCommand::TaskManager),
            ),
            (key(VK_J, true, false), Shortcut::OpenAsk),
            (key(VK_L, true, true), Shortcut::ToggleLibraryPeek),
            (key(VK_DELETE, true, true), Shortcut::ClearBrowsingData),
            (key(VK_TAB, true, false), Shortcut::NextTab),
            (key(VK_NEXT, true, false), Shortcut::NextTab),
            (key(VK_TAB, true, true), Shortcut::PreviousTab),
            (key(VK_PRIOR, true, false), Shortcut::PreviousTab),
            (key(VK_1, true, false), Shortcut::SelectTab(1)),
            (key(VK_1 + 7, true, false), Shortcut::SelectTab(8)),
            (key(VK_9, true, false), Shortcut::LastTab),
        ];
        for (pressed, expected) in cases {
            assert_eq!(shortcut_for(pressed), Some(expected), "{pressed:?}");
        }
        // Plain keys stay the page's: Escape, a C, a 1, and C with Ctrl
        // (copy).
        assert_eq!(shortcut_for(key(VK_ESCAPE, false, false)), None);
        assert_eq!(shortcut_for(key(VK_C, true, false)), None);
        assert_eq!(shortcut_for(key(VK_1, false, false)), None);
        assert_eq!(shortcut_for(key(VK_1, true, true)), None);
    }

    #[test]
    fn switching_tabs_is_reserved_and_the_rest_go_to_the_page_first() {
        assert!(is_reserved_shortcut(key(VK_TAB, true, false)));
        assert!(is_reserved_shortcut(key(VK_TAB, true, true)));
        assert!(is_reserved_shortcut(key(VK_NEXT, true, false)));
        assert!(is_reserved_shortcut(key(VK_PRIOR, true, false)));
        // A page may take these first, as in Chrome: a web app's own Ctrl+P
        // or F12.
        assert!(!is_reserved_shortcut(key(VK_P, true, false)));
        assert!(!is_reserved_shortcut(key(VK_F12, false, false)));
        assert!(!is_reserved_shortcut(key(VK_R, true, false)));
        assert!(!is_reserved_shortcut(key(VK_1, true, false)));
    }

    #[test]
    fn ctrl_f_f3_and_ctrl_g_find_and_pages_get_them_first() {
        assert_eq!(shortcut_for(key(VK_F, true, false)), Some(Shortcut::Find));
        assert_eq!(
            shortcut_for(key(VK_F3, false, false)),
            Some(Shortcut::FindNext)
        );
        assert_eq!(
            shortcut_for(key(VK_F3, false, true)),
            Some(Shortcut::FindPrevious)
        );
        assert_eq!(
            shortcut_for(key(VK_G, true, false)),
            Some(Shortcut::FindNext)
        );
        assert_eq!(
            shortcut_for(key(VK_G, true, true)),
            Some(Shortcut::FindPrevious)
        );
        assert_eq!(shortcut_for(key(VK_F, false, false)), None);
        assert_eq!(shortcut_for(key(VK_F3, true, false)), None);
        // As in Chrome, a page such as a document editor may take Ctrl+F.
        assert!(!is_reserved_shortcut(key(VK_F, true, false)));
        assert!(!is_reserved_shortcut(key(VK_F3, false, false)));
    }

    #[test]
    fn ctrl_t_w_l_and_shift_t_are_reserved_and_nothing_else_is() {
        assert!(is_reserved_shortcut(key(VK_T, true, false)));
        assert!(is_reserved_shortcut(key(VK_W, true, false)));
        assert!(is_reserved_shortcut(key(VK_L, true, false)));
        assert!(is_reserved_shortcut(key(VK_J, true, false)));
        // Reopening a closed tab works whatever the page does, as in Chrome.
        assert!(is_reserved_shortcut(key(VK_T, true, true)));
        // Ctrl+K and Ctrl+H act only after the page left them.
        assert!(!is_reserved_shortcut(key(VK_K, true, false)));
        assert!(!is_reserved_shortcut(key(VK_H, true, false)));
        // A plain letter and a different chord belong to the page.
        assert!(!is_reserved_shortcut(key(VK_T, false, false)));
        assert!(!is_reserved_shortcut(key(VK_W, true, true)));
        assert!(!is_reserved_shortcut(key(VK_F11, false, false)));
    }

    #[test]
    fn keys_map_to_their_shortcuts() {
        assert_eq!(shortcut_for(key(VK_T, true, false)), Some(Shortcut::NewTab));
        assert_eq!(
            shortcut_for(key(VK_W, true, false)),
            Some(Shortcut::CloseTab)
        );
        assert_eq!(
            shortcut_for(key(VK_L, true, false)),
            Some(Shortcut::FocusAddress)
        );
        assert_eq!(
            shortcut_for(key(VK_K, true, false)),
            Some(Shortcut::ToggleCommandBar)
        );
        assert_eq!(
            shortcut_for(key(VK_F11, false, false)),
            Some(Shortcut::ToggleFullscreen)
        );
        assert_eq!(
            shortcut_for(key(VK_T, true, true)),
            Some(Shortcut::ReopenClosedTab)
        );
        assert_eq!(
            shortcut_for(key(VK_H, true, false)),
            Some(Shortcut::ShowHistory)
        );
        assert_eq!(shortcut_for(key(VK_K, false, false)), None);
        assert_eq!(shortcut_for(key(0x42, true, false)), None);
    }
}
