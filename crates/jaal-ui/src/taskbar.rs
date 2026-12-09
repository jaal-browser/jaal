use std::{
    ffi::{OsStr, OsString},
    mem::ManuallyDrop,
    os::windows::ffi::OsStrExt,
};

use velopack::locator::{LocationContext, auto_locate_app_manifest};
use windows::Win32::{
    Foundation::{HWND, PROPERTYKEY},
    System::{
        Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0},
        Variant::VT_LPWSTR,
    },
    UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
};
use windows::core::{GUID, PWSTR};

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

/// # Safety
/// The caller must own this live top-level HWND on the current UI thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jaal_ui_set_taskbar_identity(hwnd: *mut std::ffi::c_void) -> bool {
    set_identity(HWND(hwnd))
}

pub(crate) fn set_identity(hwnd: HWND) -> bool {
    let Ok(install) = auto_locate_app_manifest(LocationContext::FromCurrentExe) else {
        return false;
    };
    let title = install.get_manifest_title();
    let launcher = install.get_root_dir().join(format!("{title}.exe"));
    if !launcher.is_file() {
        crate::log(&format!(
            "ui: taskbar launcher missing: {}",
            launcher.display()
        ));
        return false;
    }
    // The root stub keeps new pins on the launcher across Velopack updates.
    let mut command = OsString::from("\"");
    command.push(&launcher);
    command.push("\"");
    let mut icon = launcher.into_os_string();
    icon.push(",0");
    let id = install.get_app_user_model_id();
    let apply = || -> windows::core::Result<()> {
        // SAFETY: Chromium supplied this live top-level HWND on its UI thread.
        let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(hwnd)? };
        set_string(&store, &RELAUNCH_COMMAND, &command)?;
        set_string(&store, &RELAUNCH_ICON, &icon)?;
        set_string(&store, &RELAUNCH_DISPLAY_NAME, OsStr::new(&title))?;
        // Assign the ID last so the taskbar sees the relaunch details when
        // it first associates the window with the shortcut.
        set_string(&store, &APP_ID, OsStr::new(&id))
    };
    if let Err(error) = apply() {
        crate::log(&format!("ui: could not set taskbar identity: {error}"));
        return false;
    }
    true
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
