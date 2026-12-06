//! Setup's native services for password exports and default browsers.
//!
//! Under --jaal-background nothing here opens another program: a check must
//! never put a window in front of the person using the laptop.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const TRASH_NAME: &str = if cfg!(target_os = "macos") {
    "Trash"
} else {
    "Recycle Bin"
};

/// The folder browsers save downloads to. `JAAL_UI_DOWNLOADS` overrides it,
/// so checks watch a folder of their own.
pub fn downloads_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("JAAL_UI_DOWNLOADS") {
        return Some(PathBuf::from(dir));
    }
    let dir = known_downloads();
    #[cfg(not(target_os = "macos"))]
    let dir = dir.or_else(|| {
        std::env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Downloads"))
    });
    dir
}

#[cfg(target_os = "windows")]
fn known_downloads() -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
    };
    let mut path: *mut u16 = std::ptr::null_mut();
    // SAFETY: the call writes a CoTaskMem string we free below.
    let status = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_Downloads,
            KF_FLAG_DEFAULT as _,
            std::ptr::null_mut(),
            &mut path,
        )
    };
    if status != 0 || path.is_null() {
        return None;
    }
    // SAFETY: a NUL-terminated wide string from the shell.
    let text = unsafe {
        let mut length = 0;
        while *path.add(length) != 0 {
            length += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(path, length))
    };
    // SAFETY: allocated by SHGetKnownFolderPath.
    unsafe { CoTaskMemFree(path as _) };
    Some(PathBuf::from(text))
}

#[cfg(target_os = "macos")]
fn known_downloads() -> Option<PathBuf> {
    use objc2_foundation::{NSFileManager, NSSearchPathDirectory, NSSearchPathDomainMask};
    if background() {
        // Automation supplies a disposable folder through JAAL_UI_DOWNLOADS.
        return None;
    }
    NSFileManager::defaultManager()
        .URLsForDirectory_inDomains(
            NSSearchPathDirectory::DownloadsDirectory,
            NSSearchPathDomainMask::UserDomainMask,
        )
        .firstObject()?
        .path()
        .map(|path| PathBuf::from(path.to_string()))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn known_downloads() -> Option<PathBuf> {
    None
}

/// Watches a folder for a password CSV that appears after the watch
/// starts: Chrome names it "Chrome Passwords.csv", Edge "Microsoft Edge
/// Passwords.csv". A browser writes to a temporary name and renames when
/// done, and the file must keep its size across two looks before it counts.
pub struct CsvWatch {
    dir: PathBuf,
    since: SystemTime,
    sizes: HashMap<PathBuf, u64>,
}

impl CsvWatch {
    pub fn new(dir: PathBuf) -> Self {
        CsvWatch {
            dir,
            // A file saved a moment before the click still counts.
            since: SystemTime::now() - Duration::from_secs(2),
            sizes: HashMap::new(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The newest finished password file, once one is there.
    pub fn poll(&mut self) -> Option<PathBuf> {
        let entries = std::fs::read_dir(&self.dir).ok()?;
        let mut found: Vec<(SystemTime, PathBuf, u64)> = entries
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = path.file_name()?.to_string_lossy().to_lowercase();
                if !(name.ends_with(".csv") && name.contains("password")) {
                    return None;
                }
                let meta = entry.metadata().ok()?;
                let modified = meta.modified().ok()?;
                (modified >= self.since && meta.len() > 0).then_some((modified, path, meta.len()))
            })
            .collect();
        found.sort_by_key(|a| std::cmp::Reverse(a.0));
        let mut ready = None;
        for (_, path, size) in found {
            let steady = self.sizes.get(&path) == Some(&size);
            self.sizes.insert(path.clone(), size);
            if steady && ready.is_none() {
                ready = Some(path);
            }
        }
        ready
    }
}

/// Moves a file to the Recycle Bin, where the user can still get it back.
#[cfg(target_os = "windows")]
pub fn recycle(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };
    // The shell takes a list of paths ending in two NULs.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: `from` outlives the call and is double-NUL-terminated.
    let status = unsafe { SHFileOperationW(&mut operation) };
    if status == 0 && operation.fAnyOperationsAborted == 0 && !path.exists() {
        Ok(())
    } else {
        Err(format!(
            "the Recycle Bin refused {} ({status})",
            path.display()
        ))
    }
}

#[cfg(target_os = "macos")]
pub fn recycle(path: &Path) -> Result<(), String> {
    use objc2_foundation::{NSFileManager, NSURL};
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let absolute = std::path::absolute(path).map_err(|error| error.to_string())?;
    let path = CString::new(absolute.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
    // SAFETY: the absolute filesystem path is NUL terminated and lives through the call.
    let url = unsafe {
        NSURL::fileURLWithFileSystemRepresentation_isDirectory_relativeToURL(
            std::ptr::NonNull::from(path.as_c_str()).cast(),
            false,
            None,
        )
    };
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|error| error.to_string())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn recycle(path: &Path) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|error| error.to_string())
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn background() -> bool {
    std::env::args().any(|arg| arg == "--jaal-background")
}

/// Opens a URI with Windows: `ms-settings:defaultapps`, or a browser.
#[cfg(target_os = "windows")]
fn shell_open(file: &str, parameters: Option<&str>) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if background() {
        crate::log(&format!(
            "ui: setup would open {file} {}",
            parameters.unwrap_or("")
        ));
        return Ok(());
    }
    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (verb, file_w) = (wide("open"), wide(file));
    let parameters_w = parameters.map(wide);
    // SAFETY: every string outlives the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file_w.as_ptr(),
            parameters_w
                .as_ref()
                .map_or(std::ptr::null(), |p| p.as_ptr()),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err(format!(
            "Windows could not open {file} ({})",
            result as isize
        ))
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn shell_open(file: &str, _: Option<&str>) -> Result<(), String> {
    Err(format!("can't open {file} here"))
}

/// Opens the system's default browser settings.
#[cfg(not(target_os = "macos"))]
pub fn open_default_apps() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    // The name must match the value in install-app.ps1's RegisteredApplications key.
    if current_user_registry_string(r"Software\RegisteredApplications", "jaal").is_some()
        && shell_open("ms-settings:defaultapps?registeredAppUser=jaal", None).is_ok()
    {
        return Ok(());
    }
    shell_open("ms-settings:defaultapps", None)
}

#[cfg(target_os = "macos")]
pub fn open_default_apps() -> Result<(), String> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};

    if background() {
        crate::log("ui: setup would open System Settings at Desktop & Dock");
        return Ok(());
    }
    let pane = NSString::from_str("x-apple.systempreferences:com.apple.Desktop-Settings.extension");
    if NSURL::URLWithString(&pane).is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url)) {
        Ok(())
    } else {
        Err("macOS could not open Desktop & Dock".into())
    }
}

/// Where a browser keeps its saved passwords, and its program's name, for
/// the browsers that lock them.
pub fn password_page(browser: &str) -> Option<(&'static str, &'static str)> {
    Some(match browser {
        "chrome" | "chrome_beta" | "chrome_dev" | "chrome_canary" => {
            ("chrome.exe", "chrome://password-manager/settings")
        }
        "edge" => ("msedge.exe", "edge://wallet/settings"),
        "brave" => ("brave.exe", "brave://password-manager/settings"),
        "vivaldi" => ("vivaldi.exe", "chrome://password-manager/settings"),
        "opera" | "opera_gx" => ("opera.exe", "opera://password-manager/settings"),
        "helium" => ("helium.exe", "chrome://password-manager/settings"),
        _ => return None,
    })
}

/// Starts the browser at its password settings. Chrome may refuse a
/// `chrome://` address from outside; the address also goes on the
/// clipboard (the caller does that), so the user can paste it.
pub fn open_password_page(browser: &str) -> Result<(), String> {
    let (exe, page) =
        password_page(browser).ok_or_else(|| format!("no password page for {browser}"))?;
    #[cfg(not(target_os = "macos"))]
    return shell_open(exe, Some(page));
    #[cfg(target_os = "macos")]
    {
        let _ = exe;
        let bundle = super::browser_icon::bundle_id(browser)
            .ok_or_else(|| format!("no app bundle for {browser}"))?;
        if background() {
            crate::log(&format!("ui: setup would open {page} in {bundle}"));
            return Ok(());
        }
        let status = std::process::Command::new("/usr/bin/open")
            .args(["-b", bundle, page])
            .status()
            .map_err(|error| error.to_string())?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| format!("macOS could not open {page} in {bundle}"))
    }
}

/// The ProgId Windows opens https links with.
#[cfg(target_os = "windows")]
pub fn link_handler() -> Option<String> {
    current_user_registry_string(
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
        "ProgId",
    )
}

#[cfg(target_os = "windows")]
fn current_user_registry_string(key: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (key, value) = (wide(key), wide(value));
    let mut buffer = [0u16; 256];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: `buffer` holds `size` bytes for the call to write.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    let length = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..length]))
}

#[cfg(target_os = "macos")]
pub fn link_handler() -> Option<String> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSBundle, NSString, NSURL};

    let probe = NSURL::URLWithString(&NSString::from_str("https://example.com"))?;
    let handler = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&probe)?;
    Some(
        NSBundle::bundleWithURL(&handler)?
            .bundleIdentifier()?
            .to_string(),
    )
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn link_handler() -> Option<String> {
    None
}

/// Whether links already open in jaal.
pub fn jaal_is_default() -> bool {
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::NSBundle;
        NSBundle::mainBundle()
            .bundleIdentifier()
            .is_some_and(|id| link_handler().as_deref() == Some(&id.to_string()))
    }
    #[cfg(not(target_os = "macos"))]
    link_handler().is_some_and(|prog_id| prog_id.to_lowercase().starts_with("jaal"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("jaal-setup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_watch_finds_a_new_password_file_once_it_stops_growing() {
        let dir = temp("watch");
        std::fs::write(dir.join("notes.csv"), "a,b\n").unwrap();
        let mut watch = CsvWatch::new(dir.clone());
        assert_eq!(watch.poll(), None);
        std::fs::write(dir.join("Chrome Passwords.csv.crdownload"), "partial").unwrap();
        assert_eq!(watch.poll(), None);
        let file = dir.join("Chrome Passwords.csv");
        std::fs::write(&file, "name,url,username,password,note\n").unwrap();
        assert_eq!(watch.poll(), None, "first look: still maybe growing");
        assert_eq!(watch.poll(), Some(file));
    }

    #[test]
    fn a_password_file_goes_to_the_recycle_bin() {
        let dir = temp("recycle");
        let file = dir.join("jaal test Passwords.csv");
        std::fs::write(&file, "name,url,username,password\n").unwrap();
        recycle(&file).unwrap();
        assert!(!file.exists());
    }

    #[test]
    fn the_downloads_override_wins() {
        // SAFETY: tests that read this variable don't run in parallel with
        // one that sets it to something else.
        unsafe { std::env::set_var("JAAL_UI_DOWNLOADS", "C:\\fixtures\\Downloads") };
        assert_eq!(
            downloads_dir(),
            Some(PathBuf::from("C:\\fixtures\\Downloads"))
        );
        unsafe { std::env::remove_var("JAAL_UI_DOWNLOADS") };
        assert!(downloads_dir().is_some());
    }

    #[test]
    fn locked_browsers_have_a_password_page() {
        assert_eq!(
            password_page("chrome").unwrap().1,
            "chrome://password-manager/settings"
        );
        assert!(password_page("firefox").is_none());
    }
}
