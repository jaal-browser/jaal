//! Taskbar pins made before alpha.3 start `current\chrome.exe` with no
//! arguments, so Chromium opens its own default data folder instead of
//! jaal's profile. Velopack keeps a pin's target when it updates the pin's icon, so the
//! launcher points these pins at itself.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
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
/// `launcher`. Returns how many it changed.
pub fn repair(pinned: &Path, binaries: &Path, launcher: &Path) -> windows::core::Result<usize> {
    let Ok(entries) = std::fs::read_dir(pinned) else {
        return Ok(0);
    };
    let chrome = binaries.join("chrome.exe");
    // SAFETY: paired with CoUninitialize below on this thread.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let mut repaired = 0;
    let result = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        })
        .try_for_each(|pin| {
            if retarget(&pin, &chrome, launcher)? {
                repaired += 1;
            }
            Ok(())
        });
    if com.is_ok() {
        // SAFETY: CoInitializeEx succeeded on this thread above.
        unsafe { CoUninitialize() };
    }
    result.map(|()| repaired)
}

fn retarget(pin: &Path, chrome: &Path, launcher: &Path) -> windows::core::Result<bool> {
    // SAFETY: plain COM calls on objects this function owns; the buffer's
    // length is passed with it.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file: IPersistFile = link.cast()?;
        file.Load(&HSTRING::from(pin), STGM_READ)?;
        let mut target = [0u16; 1024];
        link.GetPath(&mut target, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)?;
        let length = target
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(target.len());
        let target = PathBuf::from(String::from_utf16_lossy(&target[..length]));
        if !same_path(&target, chrome) {
            return Ok(false);
        }
        let launcher_text = HSTRING::from(launcher);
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
        // SAFETY: as in `retarget`.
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
        // SAFETY: as in `retarget`.
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).expect("a shell link");
            let file: IPersistFile = link.cast().expect("a persist file");
            file.Load(&HSTRING::from(path), STGM_READ)
                .expect("the pin loads");
            let mut target = [0u16; 1024];
            link.GetPath(&mut target, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .expect("a target");
            let length = target
                .iter()
                .position(|unit| *unit == 0)
                .expect("a terminator");
            PathBuf::from(String::from_utf16_lossy(&target[..length]))
        }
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
        make_pin(&pinned.join("jaal (2).lnk"), &chrome);
        make_pin(&pinned.join("Other.lnk"), &other);

        let repaired = repair(&pinned, &binaries, &launcher).expect("the pins load");
        let again = repair(&pinned, &binaries, &launcher).expect("the pins load");
        let jaal = target_of(&pinned.join("jaal (2).lnk"));
        let untouched = target_of(&pinned.join("Other.lnk"));
        std::fs::remove_dir_all(&dir).expect("the temp folder goes");

        assert_eq!((repaired, again), (1, 0));
        assert!(same_path(&jaal, &launcher), "{}", jaal.display());
        assert!(same_path(&untouched, &other), "{}", untouched.display());
    }
}
