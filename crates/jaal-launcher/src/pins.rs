//! A pin made from a running jaal window before jaal set the window's
//! relaunch command starts `current\chrome.exe` with no arguments, so
//! Chromium opens its own default data folder instead of jaal's profile.
//! Velopack keeps a pin's target when it updates the pin's icon, so the
//! launcher points these pins at itself.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface, PCWSTR};

/// Where Explorer keeps the current user's taskbar pins.
pub fn pinned_dir() -> Option<PathBuf> {
    let roaming = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(roaming)
            .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar"),
    )
}

/// Points every pin in `pinned` that starts `binaries\chrome.exe` at
/// `launcher`, and returns how many it changed. A pin it can't read or
/// save, such as another app's, is reported and skipped.
pub fn repair(pinned: &Path, binaries: &Path, launcher: &Path) -> usize {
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
        .filter(|pin| match retarget(pin, &chrome, launcher) {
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

fn load(pin: &Path) -> windows::core::Result<(IShellLinkW, IPersistFile)> {
    // SAFETY: plain COM calls on objects this function creates.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(&HSTRING::from(pin), STGM_READ)?;
        Ok((link, file))
    }
}

/// The target with environment variables expanded: a link can store
/// `%LOCALAPPDATA%\...`, which `SLGP_RAWPATH` would return as is.
fn target(link: &IShellLinkW) -> windows::core::Result<PathBuf> {
    let mut target = [0u16; 1024];
    // SAFETY: the slice carries its length; no find data is requested.
    unsafe { link.GetPath(&mut target, std::ptr::null_mut(), 0)? };
    let length = target
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(target.len());
    Ok(PathBuf::from(String::from_utf16_lossy(&target[..length])))
}

fn retarget(pin: &Path, chrome: &Path, launcher: &Path) -> windows::core::Result<bool> {
    let (link, file) = load(pin)?;
    if !same_path(&target(&link)?, chrome) {
        return Ok(false);
    }
    let launcher_text = HSTRING::from(launcher);
    // SAFETY: plain COM calls on the link loaded above. Saving to a null
    // name writes back to the loaded file and keeps the pin's
    // AppUserModelID, which jaal's windows must match to share its button.
    unsafe {
        link.SetPath(&launcher_text)?;
        link.SetArguments(&HSTRING::new())?;
        if let Some(root) = launcher.parent() {
            link.SetWorkingDirectory(&HSTRING::from(root))?;
        }
        link.SetIconLocation(&launcher_text, 0)?;
        file.Save(PCWSTR::null(), true)?;
    }
    Ok(true)
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pin(path: &Path, target: &Path) {
        // SAFETY: as in `load`.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .expect("COM starts");
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).expect("a shell link");
            link.SetPath(&HSTRING::from(target)).expect("a target");
            let file: IPersistFile = link.cast().expect("a persist file");
            file.Save(&HSTRING::from(path), true)
                .expect("the pin saves");
        }
    }

    fn target_of(path: &Path) -> PathBuf {
        let (link, _) = load(path).expect("the pin loads");
        target(&link).expect("a target")
    }

    #[test]
    fn an_old_pin_to_chrome_starts_the_launcher_and_others_stay() {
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
        // Lists before jaal's pin, so a pin that won't load can't stop the rest.
        std::fs::write(pinned.join("A broken app.lnk"), b"not a link").expect("a broken pin");
        make_pin(&pinned.join("jaal (2).lnk"), &chrome);
        make_pin(&pinned.join("Other.lnk"), &other);

        let repaired = repair(&pinned, &binaries, &launcher);
        let again = repair(&pinned, &binaries, &launcher);
        let jaal = target_of(&pinned.join("jaal (2).lnk"));
        let untouched = target_of(&pinned.join("Other.lnk"));
        std::fs::remove_dir_all(&dir).expect("the temp folder goes");

        assert_eq!((repaired, again), (1, 0));
        assert!(same_path(&jaal, &launcher), "{}", jaal.display());
        assert!(same_path(&untouched, &other), "{}", untouched.display());
    }
}
