use std::{
    ffi::{OsStr, OsString},
    mem::ManuallyDrop,
    os::windows::ffi::OsStrExt,
};

use velopack::locator::{LocationContext, auto_locate_app_manifest};
use windows::Win32::{
    Foundation::{HWND, PROPERTYKEY},
    System::{
        Com::StructuredStorage::{
            PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0, PropVariantClear,
        },
        Variant::VT_LPWSTR,
    },
    UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
};
use windows::core::{GUID, PWSTR};
use windows_sys::Win32::{
    System::Threading::GetCurrentProcessId,
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook},
        WindowsAndMessaging::{
            EVENT_OBJECT_SHOW, GA_ROOT, GW_OWNER, GWL_EXSTYLE, GetAncestor, GetWindow,
            GetWindowLongPtrW, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WS_EX_APPWINDOW,
            WS_EX_TOOLWINDOW,
        },
    },
};

// System.AppUserModel keys from the Windows SDK's propkey.h.
const fn app_user_model_key(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid,
    }
}

const RELAUNCH_COMMAND: PROPERTYKEY = app_user_model_key(2);
const RELAUNCH_ICON: PROPERTYKEY = app_user_model_key(3);
const RELAUNCH_DISPLAY_NAME: PROPERTYKEY = app_user_model_key(4);
const APP_ID: PROPERTYKEY = app_user_model_key(5);

/// Gives every window this process shows on the taskbar jaal's identity,
/// so setup, popups and DevTools group under the one pinned jaal button.
/// GPUI ignores a window's `app_id` on Windows, and Chromium gives the
/// windows it makes its own per-profile ID.
pub(crate) fn label_every_window() {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        // SAFETY: `on_show` is a plain function that lives as long as the
        // process, and the hook is never removed. Out-of-context events
        // arrive on this, the UI thread, through its message loop.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                std::ptr::null_mut(),
                Some(on_show),
                GetCurrentProcessId(),
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_null() {
            crate::log("ui: could not watch for new taskbar windows");
        }
    });
}

unsafe extern "system" fn on_show(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: windows_sys::Win32::Foundation::HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object == OBJID_WINDOW && !window.is_null() && on_taskbar(window) {
        set_identity(HWND(window));
    }
}

/// Windows' own rule for a taskbar button: a top-level window with no
/// owner that isn't a tool window, or any window marked as an app window.
fn on_taskbar(window: windows_sys::Win32::Foundation::HWND) -> bool {
    // SAFETY: these only read the window tree and styles; a window that
    // closed meanwhile answers null or 0.
    unsafe {
        if GetAncestor(window, GA_ROOT) != window {
            return false;
        }
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        style & WS_EX_APPWINDOW != 0
            || (GetWindow(window, GW_OWNER).is_null() && style & WS_EX_TOOLWINDOW == 0)
    }
}

struct Identity {
    command: OsString,
    icon: OsString,
    title: String,
    id: String,
}

/// The installed app's taskbar identity, read once because every window
/// shown asks for it. `None` outside a Velopack install.
fn identity() -> Option<&'static Identity> {
    static IDENTITY: std::sync::OnceLock<Option<Identity>> = std::sync::OnceLock::new();
    IDENTITY
        .get_or_init(|| {
            let install = auto_locate_app_manifest(LocationContext::FromCurrentExe).ok()?;
            let title = install.get_manifest_title();
            let launcher = install.get_root_dir().join(format!("{title}.exe"));
            if !launcher.is_file() {
                crate::log(&format!(
                    "ui: taskbar launcher missing: {}",
                    launcher.display()
                ));
                return None;
            }
            // The root stub keeps new pins on the launcher across Velopack updates.
            let mut command = OsString::from("\"");
            command.push(&launcher);
            command.push("\"");
            let mut icon = launcher.into_os_string();
            icon.push(",0");
            Some(Identity {
                command,
                icon,
                id: install.get_app_user_model_id(),
                title,
            })
        })
        .as_ref()
}

/// Called by Chromium's window property manager before it labels a window
/// per profile. False leaves Chromium's own properties in place.
///
/// # Safety
/// The caller must own this live top-level HWND on the current UI thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jaal_ui_set_taskbar_identity(hwnd: *mut std::ffi::c_void) -> bool {
    set_identity(HWND(hwnd))
}

/// Whether the window now carries jaal's identity.
pub(crate) fn set_identity(hwnd: HWND) -> bool {
    let Some(identity) = identity() else {
        return false;
    };
    let apply = || -> windows::core::Result<bool> {
        // SAFETY: a top-level HWND of this process, on its UI thread. A
        // window that closed meanwhile makes the call fail, not crash.
        let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(hwnd)? };
        // An installed web app's window keeps the ID and relaunch command
        // Chromium gives it, so it groups with its own pin.
        if is_web_app(&store) {
            return Ok(false);
        }
        set_string(&store, &RELAUNCH_COMMAND, &identity.command)?;
        set_string(&store, &RELAUNCH_ICON, &identity.icon)?;
        set_string(&store, &RELAUNCH_DISPLAY_NAME, OsStr::new(&identity.title))?;
        // Assign the ID last so the taskbar sees the relaunch details when
        // it first associates the window with the shortcut.
        set_string(&store, &APP_ID, OsStr::new(&identity.id))?;
        Ok(true)
    };
    apply().unwrap_or_else(|error| {
        crate::log(&format!("ui: could not set taskbar identity: {error}"));
        false
    })
}

/// Chromium gives an app window a relaunch command with `--app-id=` when
/// it creates the window, before the window shows.
fn is_web_app(store: &IPropertyStore) -> bool {
    // SAFETY: GetValue returns a copy this function owns and clears. The
    // string is read only when the variant says it holds one.
    unsafe {
        let Ok(mut value) = store.GetValue(&RELAUNCH_COMMAND) else {
            return false;
        };
        let inner = &value.Anonymous.Anonymous;
        let web_app = inner.vt == VT_LPWSTR
            && !inner.Anonymous.pwszVal.is_null()
            && inner
                .Anonymous
                .pwszVal
                .to_string()
                .is_ok_and(|command| command.contains("--app-id="));
        let _ = PropVariantClear(&mut value);
        web_app
    }
}

fn set_string(
    store: &IPropertyStore,
    key: &PROPERTYKEY,
    value: &OsStr,
) -> windows::core::Result<()> {
    let mut wide: Vec<u16> = value.encode_wide().chain(std::iter::once(0)).collect();
    let property = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_LPWSTR,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    pwszVal: PWSTR(wide.as_mut_ptr()),
                },
            }),
        },
    });
    // SAFETY: SetValue copies the string before returning. The variant
    // borrows the buffer, so PropVariantClear must not free it.
    unsafe { store.SetValue(key, &*property) }
}
