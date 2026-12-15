//! Chromium hides the page's input window (`Chrome_RenderWidgetHostHWND`)
//! while the page is hidden or covered by another app, and shows it again
//! when the page comes back. Showing it reparents it and places it with
//! `HWND_TOP`, above the views attached over the page, so clicks meant for
//! Settings or the Library reach the page under them. The engine raises its
//! views when Chromium creates that window, not when it shows it again. Until
//! an engine build does, the shell watches for the show and places its page
//! views again. It also restores sidebar popovers after Chromium orders
//! attached child windows by attachment time.

use std::cell::{Cell, RefCell};

use futures::{StreamExt, channel::mpsc};
use gpui::Context;
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentProcessId,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook},
        WindowsAndMessaging::{
            EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW, GA_ROOT, GetAncestor, GetClassNameW,
            OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
        },
    },
};

use super::Shell;

const PAGE_INPUT_CLASS: &str = "Chrome_RenderWidgetHostHWND";

#[derive(Clone, Copy)]
enum Change {
    PageInputShown,
    ChildrenReordered,
}

type WindowChange = (isize, Change);

thread_local! {
    /// Out-of-context events arrive on the UI thread that set the hook.
    static SHELLS: RefCell<Vec<mpsc::UnboundedSender<WindowChange>>> =
        const { RefCell::new(Vec::new()) };
    static HOOKED: Cell<bool> = const { Cell::new(false) };
}

impl Shell {
    pub(super) fn sidebar_popover_over_page(&self) -> bool {
        self.space_editor.is_some() || self.site_panel_open || self.menu_reach != 0
    }

    /// WS_CLIPSIBLINGS cuts the sidebar's entire rectangular window out of
    /// the page below it. Paint through its clear margins and rounded corners
    /// while a popover is open, then restore normal clipping on close.
    pub(super) fn clip_page_behind_sidebar(view: jaal_engine::NativeView, clip: bool) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_STYLE, GetWindowLongW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SWP_NOZORDER, SetWindowLongW, SetWindowPos, WS_CHILD, WS_CLIPSIBLINGS,
        };
        let page = view.as_ptr() as HWND;
        // SAFETY: the shell owns this attached GPUI page on the UI thread.
        unsafe {
            let style = GetWindowLongW(page, GWL_STYLE);
            if style & WS_CHILD as i32 != 0 && (style & WS_CLIPSIBLINGS as i32 != 0) != clip {
                SetWindowLongW(page, GWL_STYLE, style ^ WS_CLIPSIBLINGS as i32);
                SetWindowPos(
                    page,
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            }
        }
    }

    /// The engine restores attachment order on layout. Popovers that cross
    /// the sidebar edge need to stay above the native page or attached app page.
    pub(super) fn restack_sidebar_popover(&self) {
        if self.native_modal || !self.sidebar_popover_over_page() {
            return;
        }
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GW_HWNDPREV, GetWindow, HWND_TOP, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE,
            SWP_NOSIZE, SetWindowPos,
        };
        let sidebar = self.view.as_ptr() as HWND;
        // SAFETY: this is the live sidebar child, on its own UI thread. Only
        // its sibling order changes. Leave keyboard focus in the popover.
        unsafe {
            let root = GetAncestor(sidebar, GA_ROOT);
            if !root.is_null()
                && root != sidebar
                && IsWindowVisible(sidebar) != 0
                && !GetWindow(sidebar, GW_HWNDPREV).is_null()
            {
                SetWindowPos(
                    sidebar,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
            }
        }
    }

    pub(super) fn watch_page_input_window(&mut self, cx: &mut Context<Self>) {
        let (sender, mut changes) = mpsc::unbounded();
        SHELLS.with_borrow_mut(|shells| {
            shells.retain(|shell| !shell.is_closed());
            shells.push(sender);
        });
        if !HOOKED.get() {
            // SAFETY: the callback is a plain function that lives as long as
            // the process; the hook is never removed.
            let hook = unsafe {
                SetWinEventHook(
                    EVENT_OBJECT_SHOW,
                    EVENT_OBJECT_REORDER,
                    std::ptr::null_mut(),
                    Some(on_window_change),
                    GetCurrentProcessId(),
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            };
            HOOKED.set(!hook.is_null());
            if hook.is_null() {
                crate::log("ui: could not watch the page input window");
            }
        }
        cx.spawn(async move |this, cx| {
            while let Some((window, change)) = changes.next().await {
                let alive = this.update(cx, |this, _| {
                    // The sidebar joins the browser's frame only after the
                    // shell starts, so its root is read when the event comes.
                    // SAFETY: GetAncestor only reads the window tree; a
                    // stale handle answers null.
                    let root = unsafe { GetAncestor(this.view.as_ptr() as HWND, GA_ROOT) };
                    if root as isize == window {
                        if matches!(change, Change::PageInputShown) {
                            this.place_library(this.page_placement);
                        }
                        this.restack_sidebar_popover();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

unsafe extern "system" fn on_window_change(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object != OBJID_WINDOW || window.is_null() {
        return;
    }
    // SAFETY: as above, a read of the window tree.
    let root = unsafe { GetAncestor(window, GA_ROOT) } as isize;
    let change = match event {
        EVENT_OBJECT_SHOW if is_page_input(window) => Change::PageInputShown,
        EVENT_OBJECT_REORDER if root == window as isize => Change::ChildrenReordered,
        _ => return,
    };
    SHELLS.with_borrow_mut(|shells| {
        shells.retain(|shell| shell.unbounded_send((root, change)).is_ok());
    });
}

fn is_page_input(window: HWND) -> bool {
    let mut name = [0u16; 64];
    // SAFETY: the buffer's length is passed with it.
    let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    usize::try_from(length)
        .is_ok_and(|length| String::from_utf16_lossy(&name[..length]) == PAGE_INPUT_CLASS)
}
