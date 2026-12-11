//! A pin made from a running jaal window before jaal set the window's
//! relaunch command starts `current\chrome.exe` without `--user-data-dir`,
//! so Chromium opens its own default data folder instead of jaal's
//! profile. Velopack keeps a pin's target when it updates the pin's icon,
//! so the launcher points these pins at itself.

use std::ffi::OsStr;
use std::mem::ManuallyDrop;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM, STGM_READ, STGM_READWRITE,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR};

/// System.AppUserModel.ID from the Windows SDK's propkey.h.
const APP_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

/// Where Explorer keeps the current user's taskbar pins.
pub fn pinned_dir() -> Option<PathBuf> {
    let roaming = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(roaming)
            .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"),
    )
}

/// Points every pin in `pinned` that starts `binaries\chrome.exe` at
/// `launcher`, which adds jaal's profile, and returns how many it changed.
/// A pin it can't read or save, such as another app's, is reported and
/// skipped.
pub fn repair(pinned: &Path, binaries: &Path, launcher: &Path, app_id: &str) -> usize {
    let Ok(entries) = std::fs::read_dir(pinned) else {
        return 0;
    };
    let chrome = binaries.join("chrome.exe");
    // SAFETY: paired with CoUninitialize below on this thread.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let repaired = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        })
        .filter(|pin| match retarget(pin, &chrome, launcher, app_id) {
            Ok(changed) => changed,
            Err(error) => {
                eprintln!("jaal launcher: skipped pin {}: {error}", pin.display());
                false
            }
        })
        .count();
    if com.is_ok() {
        // SAFETY: CoInitializeEx succeeded on this thread above.
        unsafe { CoUninitialize() };
    }
    repaired
}

fn load(pin: &Path, mode: STGM) -> windows::core::Result<(IShellLinkW, IPersistFile)> {
    // SAFETY: plain COM calls on objects this function creates.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(&HSTRING::from(pin), mode)?;
        Ok((link, file))
    }
}

/// The target with environment variables expanded: a link can store
/// `%LOCALAPPDATA%\...`, which `SLGP_RAWPATH` would return as is.
fn target(link: &IShellLinkW) -> windows::core::Result<PathBuf> {
    let mut target = [0u16; 1024];
    // SAFETY: the slice carries its length; no find data is requested.
    unsafe { link.GetPath(&mut target, std::ptr::null_mut(), 0)? };
    Ok(PathBuf::from(until_nul(&target)))
}

fn arguments(link: &IShellLinkW) -> windows::core::Result<String> {
    let mut arguments = [0u16; 1024];
    // SAFETY: the slice carries its length.
    unsafe { link.GetArguments(&mut arguments)? };
    Ok(until_nul(&arguments))
}

fn until_nul(buffer: &[u16]) -> String {
    let length = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..length])
}

fn retarget(
    pin: &Path,
    chrome: &Path,
    launcher: &Path,
    app_id: &str,
) -> windows::core::Result<bool> {
    let (link, _) = load(pin, STGM_READ)?;
    if !same_path(&target(&link)?, chrome) {
        return Ok(false);
    }
    // A link loaded read-only also has a read-only property store, and
    // setting its ID fails with STG_E_ACCESSDENIED.
    let (link, file) = load(pin, STGM_READWRITE)?;
    // The launcher passes a pin's arguments on, so a profile or web app
    // pin keeps opening what it opened. A web app pin keeps its own icon
    // and ID so it still groups with the app's window.
    let web_app = arguments(&link)?.contains("--app-id=");
    let launcher_text = HSTRING::from(launcher);
    // SAFETY: plain COM calls on the link loaded above. Saving to a null
    // name writes back to the file it was loaded from.
    unsafe {
        link.SetPath(&launcher_text)?;
        if let Some(root) = launcher.parent() {
            link.SetWorkingDirectory(&HSTRING::from(root))?;
        }
        if !web_app {
            link.SetIconLocation(&launcher_text, 0)?;
            // jaal labels its windows with this ID. A pin with another ID,
            // such as Chromium's per-profile one, gets a button of its own.
            let store: IPropertyStore = link.cast()?;
            set_string(&store, &APP_ID, OsStr::new(app_id))?;
            store.Commit()?;
        }
        file.Save(PCWSTR::null(), true)?;
    }
    Ok(true)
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

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::StructuredStorage::PropVariantClear;

    const JAAL_ID: &str = "velopack.jaal-browser";

    fn make_pin(path: &Path, target: &Path, arguments: &str) {
        // SAFETY: as in `load`.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .expect("COM starts");
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).expect("a shell link");
            link.SetPath(&HSTRING::from(target)).expect("a target");
            link.SetArguments(&HSTRING::from(arguments))
                .expect("arguments");
            let file: IPersistFile = link.cast().expect("a persist file");
            file.Save(&HSTRING::from(path), true)
                .expect("the pin saves");
        }
    }

    /// The pin's target, arguments and AppUserModelID.
    fn read_pin(path: &Path) -> (PathBuf, String, String) {
        let (link, _) = load(path, STGM_READ).expect("the pin loads");
        // SAFETY: GetValue returns a copy this test owns and clears; the
        // string is read only when the variant holds one.
        let id = unsafe {
            let store: IPropertyStore = link.cast().expect("a property store");
            let mut value = store.GetValue(&APP_ID).expect("the ID reads");
            let inner = &value.Anonymous.Anonymous;
            let id = if inner.vt == VT_LPWSTR {
                inner.Anonymous.pwszVal.to_string().expect("UTF-16")
            } else {
                String::new()
            };
            PropVariantClear(&mut value).expect("the variant clears");
            id
        };
        (
            target(&link).expect("a target"),
            arguments(&link).expect("arguments"),
            id,
        )
    }

    #[test]
    fn old_pins_to_chrome_start_the_launcher_and_others_stay() {
        let dir = std::env::temp_dir().join(format!("jaal-pins-{}", std::process::id()));
        let root = dir.join("jaal-browser");
        let binaries = root.join("current");
        let pinned = dir.join("TaskBar");
        std::fs::create_dir_all(&binaries).expect("a fake install");
        std::fs::create_dir_all(&pinned).expect("a pinned folder");
        let chrome = binaries.join("chrome.exe");
        let launcher = root.join("jaal.exe");
        let other = dir.join("other.exe");
        for exe in [&chrome, &launcher, &other] {
            std::fs::write(exe, b"").expect("a marker exe");
        }
        // Lists first, so a pin that won't load can't stop the rest.
        std::fs::write(pinned.join("A broken app.lnk"), b"not a link").expect("a broken pin");
        make_pin(&pinned.join("jaal (2).lnk"), &chrome, "");
        make_pin(
            &pinned.join("Profile 1.lnk"),
            &chrome,
            "--profile-directory=\"Profile 1\"",
        );
        make_pin(&pinned.join("Web app.lnk"), &chrome, "--app-id=abc");
        make_pin(&pinned.join("Other.lnk"), &other, "");

        let repaired = repair(&pinned, &binaries, &launcher, JAAL_ID);
        let again = repair(&pinned, &binaries, &launcher, JAAL_ID);
        let pins = ["jaal (2)", "Profile 1", "Web app", "Other"]
            .map(|name| read_pin(&pinned.join(format!("{name}.lnk"))));
        std::fs::remove_dir_all(&dir).expect("the temp folder goes");

        assert_eq!((repaired, again), (3, 0));
        let [jaal, profile, web_app, untouched] = pins;
        assert!(same_path(&jaal.0, &launcher), "{}", jaal.0.display());
        assert_eq!((jaal.1.as_str(), jaal.2.as_str()), ("", JAAL_ID));
        assert!(same_path(&profile.0, &launcher), "{}", profile.0.display());
        assert_eq!(
            (profile.1.as_str(), profile.2.as_str()),
            ("--profile-directory=\"Profile 1\"", JAAL_ID)
        );
        assert!(same_path(&web_app.0, &launcher), "{}", web_app.0.display());
        assert_eq!(
            (web_app.1.as_str(), web_app.2.as_str()),
            ("--app-id=abc", "")
        );
        assert!(same_path(&untouched.0, &other), "{}", untouched.0.display());
        assert_eq!(untouched.2, "");
    }
}
