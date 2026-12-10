//! Hands a downloaded file to the system as the file itself: dragged into
//! a page, a folder or another app, or put on the clipboard the way
//! Explorer's Copy does. A page's upload field then takes it as if it came
//! from a folder.

use jaal_engine::{Download, DownloadState};
use std::path::{Path, PathBuf};

/// Where a finished download's file is. Engines before Dec 2026 don't
/// send the path; Chrome saves to the Downloads folder under the file's
/// name unless the user picked another folder, so that is the guess. A
/// file there of another size is an older one with the same name, not
/// this download.
pub fn file_path(download: &Download, downloads_dir: Option<&Path>) -> Option<PathBuf> {
    if download.state != DownloadState::Complete || !download.file_exists {
        return None;
    }
    if !download.path.is_empty() {
        return Some(PathBuf::from(&download.path));
    }
    let guess = downloads_dir?.join(&download.name);
    let size = std::fs::metadata(&guess)
        .ok()
        .filter(|meta| meta.is_file())?
        .len();
    (size as f64 == download.received).then_some(guess)
}

/// The user's Downloads folder.
pub fn downloads_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        windows_shell::downloads_dir()
    }
    #[cfg(not(target_os = "windows"))]
    {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Downloads"))
    }
}

/// Drags `file` from where the pointer is until the user lets go, and says
/// whether something took it. Run it outside any GPUI update: Windows runs
/// its own message loop until the drop, and GPUI's windows draw from it.
pub fn drag(file: &Path) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        windows_shell::drag(file)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(format!("dragging {} out is Windows-only", file.display()))
    }
}

/// Puts `file` on the clipboard as a file, so Ctrl+V in a page's upload
/// field, a chat or a folder pastes the file rather than its name.
pub fn copy(file: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows_shell::copy(file)
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(format!("copying {} is Windows-only", file.display()))
    }
}

#[cfg(target_os = "windows")]
mod windows_shell {
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
    use windows::Win32::System::Ole::{
        DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropSource, OleFlushClipboard,
        OleSetClipboard,
    };
    use windows::Win32::UI::Shell::{
        BHID_DataObject, FOLDERID_Downloads, IShellItem, KF_FLAG_DEFAULT,
        SHCreateItemFromParsingName, SHDoDragDrop, SHGetKnownFolderPath,
    };
    use windows::core::PCWSTR;

    pub fn downloads_dir() -> Option<PathBuf> {
        // SAFETY: the returned string is the shell's, freed once copied.
        unsafe {
            let path = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
            let text = path.to_string().ok();
            CoTaskMemFree(Some(path.0 as *const _));
            text.map(PathBuf::from)
        }
    }

    /// The shell's own data object for the file: the formats Explorer
    /// offers, so every drop target that takes a file from Explorer takes
    /// this one.
    fn data_object(file: &Path) -> Result<IDataObject, String> {
        let wide: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: `wide` is NUL-terminated and outlives both calls.
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)
                .map_err(|error| format!("could not find {}: {error}", file.display()))?;
            item.BindToHandler(None, &BHID_DataObject)
                .map_err(|error| format!("no data object for {}: {error}", file.display()))
        }
    }

    pub fn drag(file: &Path) -> Result<bool, String> {
        let data = data_object(file)?;
        // SAFETY: OLE is initialized on this thread by GPUI's platform, and
        // the shell supplies the drop source when none is given.
        let effect = unsafe {
            SHDoDragDrop(
                None,
                &data,
                None::<&IDropSource>,
                DROPEFFECT_COPY | DROPEFFECT_LINK,
            )
        }
        .map_err(|error| format!("drag of {} failed: {error}", file.display()))?;
        Ok(effect != DROPEFFECT_NONE)
    }

    pub fn copy(file: &Path) -> Result<(), String> {
        let data = data_object(file)?;
        // SAFETY: as in `drag`. Flushing leaves the file on the clipboard
        // after jaal quits.
        unsafe {
            OleSetClipboard(&data).map_err(|error| format!("clipboard: {error}"))?;
            OleFlushClipboard().map_err(|error| format!("clipboard flush: {error}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finished(name: &str, received: f64, path: &str) -> Download {
        Download {
            id: 1,
            name: name.into(),
            host: "example.com".into(),
            state: DownloadState::Complete,
            paused: false,
            received,
            total: received,
            seconds_left: None,
            dangerous: false,
            can_resume: false,
            file_exists: true,
            started: 0.,
            path: path.into(),
        }
    }

    #[test]
    fn the_engines_path_wins_and_the_downloads_folder_is_the_fallback() {
        let folder = std::env::temp_dir().join(format!("jaal-file-drag-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("temp folder");
        std::fs::write(folder.join("report.pdf"), b"%PDF").expect("temp file");
        assert_eq!(
            file_path(
                &finished("report.pdf", 4., r"D:\elsewhere\report.pdf"),
                Some(&folder)
            ),
            Some(PathBuf::from(r"D:\elsewhere\report.pdf"))
        );
        assert_eq!(
            file_path(&finished("report.pdf", 4., ""), Some(&folder)),
            Some(folder.join("report.pdf"))
        );
        // An older file of the same name, saved over by a download kept
        // somewhere else, is not this download.
        assert_eq!(
            file_path(&finished("report.pdf", 9_000., ""), Some(&folder)),
            None
        );
        // A guess that isn't there is no file at all.
        assert_eq!(
            file_path(&finished("gone.zip", 4., ""), Some(&folder)),
            None
        );
        assert_eq!(file_path(&finished("report.pdf", 4., ""), None), None);
        let running = Download {
            state: DownloadState::InProgress,
            ..finished("report.pdf", 4., "")
        };
        assert_eq!(file_path(&running, Some(&folder)), None);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
