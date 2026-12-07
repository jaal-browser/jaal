use jaal_engine::NativeView;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::{
        Dwm::{
            DWMNCRP_ENABLED, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE,
            DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
        },
        Gdi::{CreateRoundRectRgn, DeleteObject, GetWindowRgnBox, SetWindowRgn},
    },
    UI::{
        Controls::MARGINS,
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            CS_DROPSHADOW, GCL_STYLE, GWL_EXSTYLE, GetClassLongPtrW, GetWindowLongPtrW,
            GetWindowRect, SWP_NOSIZE, SetClassLongPtrW, WINDOWPOS, WM_NCDESTROY,
            WM_WINDOWPOSCHANGED, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP,
        },
    },
};

pub(super) fn decorate(view: NativeView) {
    let hwnd = view.as_ptr();
    // The HWND belongs to this UI thread. The subclass carries no Rust state
    // and is removed when Windows destroys the popup.
    unsafe {
        let rounded = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&DWMWCP_ROUND as *const i32).cast(),
            size_of::<i32>() as u32,
        ) >= 0;
        let frame = MARGINS {
            cxLeftWidth: 1,
            cxRightWidth: 1,
            cyTopHeight: 1,
            cyBottomHeight: 1,
        };
        let policy = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY as u32,
            (&DWMNCRP_ENABLED as *const i32).cast(),
            size_of::<i32>() as u32,
        );
        let framed = policy >= 0 && DwmExtendFrameIntoClientArea(hwnd, &frame) >= 0;

        // DWM can accept the preference even if the DirectComposition
        // window cannot get a rounded frame. Clip that HWND on resize.
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let needs_region = !rounded || style & (WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED) != 0;
        if !framed || needs_region {
            // A region can bypass the DWM frame. Windows only applies the
            // window-class shadow to top-level windows.
            let style = GetClassLongPtrW(hwnd, GCL_STYLE);
            let shadow = style | CS_DROPSHADOW as usize;
            if shadow != style {
                SetClassLongPtrW(hwnd, GCL_STYLE, shadow as isize);
            }
        }
        if needs_region {
            if SetWindowSubclass(hwnd, Some(rounded_region), 0, 0) == 0 {
                crate::log("ui: could not install the native menu corner clip");
            }
            apply_region(hwnd);
        }
    }
}

unsafe extern "system" fn rounded_region(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if message == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(rounded_region), id);
        }
        let result = DefSubclassProc(hwnd, message, wparam, lparam);
        if message == WM_WINDOWPOSCHANGED && (*(lparam as *const WINDOWPOS)).flags & SWP_NOSIZE == 0
        {
            apply_region(hwnd);
        }
        result
    }
}

unsafe fn apply_region(hwnd: HWND) {
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return;
        }
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let mut current = RECT::default();
        // SetWindowRgn itself sends a window-position message.
        if GetWindowRgnBox(hwnd, &mut current) > 0
            && current.right == width
            && current.bottom == height
        {
            return;
        }
        let scale = GetDpiForWindow(hwnd) as f32 / 96.;
        let diameter = (2. * crate::menu::RADIUS * scale).round() as i32;
        let region = CreateRoundRectRgn(0, 0, width, height, diameter, diameter);
        if !region.is_null() && SetWindowRgn(hwnd, region, 1) == 0 {
            // Windows owns the region only after a successful SetWindowRgn.
            DeleteObject(region);
        }
    }
}
