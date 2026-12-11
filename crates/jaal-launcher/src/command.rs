//! Puts the `jaal` command on the user's PATH.
//!
//! Velopack's root already holds `jaal.exe`, its launcher stub, so the CLI
//! ships as `current\jaal-cli.exe` and the install and update hooks copy it to
//! a `bin` folder outside the Velopack root that holds nothing else. An MCP
//! host keeps `jaal mcp` running for hours. Run from `current\`, it would hold
//! that folder while Velopack swaps it, and Velopack stops processes under its
//! root before an update. jaal binds a pairing to the executable's path, so
//! the copy keeps one path across updates.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, RegType};
use winreg::types::FromRegValue;

pub const SHIPPED: &str = "jaal-cli.exe";
const COMMAND: &str = "jaal.exe";
const PENDING: &str = "jaal.exe.new";

pub struct JaalCommand {
    pub shipped: PathBuf,
    pub bin: PathBuf,
    /// `Environment` for the real install. Test installs name a key of their
    /// own so a check never edits the PATH of the machine it runs on.
    pub environment: String,
}

impl JaalCommand {
    pub fn install(&self) -> io::Result<()> {
        if !place(&self.shipped, &self.bin)? {
            eprintln!("jaal command: the old copy is running; the next start swaps in the new one");
        }
        let changed = edit_path(&self.environment, |path| with_entry(path, &self.bin))?;
        if changed && self.environment == "Environment" {
            announce_environment();
        }
        Ok(())
    }

    /// Swaps in a copy an earlier install left waiting because the old one
    /// was running.
    pub fn finish_pending(&self) -> io::Result<()> {
        let fresh = self.bin.join(PENDING);
        if !fresh.exists() {
            return Ok(());
        }
        match fs::rename(fresh, self.bin.join(COMMAND)) {
            Err(error) if error.kind() != io::ErrorKind::PermissionDenied => Err(error),
            _ => Ok(()),
        }
    }

    pub fn uninstall(&self) -> io::Result<()> {
        let changed = edit_path(&self.environment, |path| without_entry(path, &self.bin))?;
        if changed && self.environment == "Environment" {
            announce_environment();
        }
        if !self.bin.exists() {
            return Ok(());
        }
        if fs::remove_dir_all(&self.bin).is_ok() {
            return Ok(());
        }
        // A `jaal mcp` an agent host still runs can't be deleted, but it can
        // move. The temp folder is on the same volume and Windows clears it.
        let aside =
            std::env::temp_dir().join(format!("jaal-uninstalled-{}.exe", std::process::id()));
        fs::rename(self.bin.join(COMMAND), aside)?;
        fs::remove_dir_all(&self.bin)
    }
}

/// Puts `shipped` at `bin\jaal.exe` and returns whether it is there now.
/// Windows refuses to replace a running executable. Renaming the running one
/// aside would change the path its pairing is bound to, so the new copy waits
/// as `jaal.exe.new` for [`JaalCommand::finish_pending`].
fn place(shipped: &Path, bin: &Path) -> io::Result<bool> {
    fs::create_dir_all(bin)?;
    let target = bin.join(COMMAND);
    let fresh = bin.join(PENDING);
    fs::copy(shipped, &fresh)?;
    match fs::rename(&fresh, &target) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied && target.exists() => {
            Ok(false)
        }
        Err(error) => {
            let _ = fs::remove_file(&fresh);
            Err(error)
        }
    }
}

/// Rewrites the Path value under `HKCU\<key>`, keeping its registry type, and
/// returns whether it changed.
fn edit_path(key: &str, edit: impl Fn(&str) -> Option<String>) -> io::Result<bool> {
    let (key, _) =
        RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags(key, KEY_READ | KEY_WRITE)?;
    let (current, vtype) = match key.get_raw_value("Path") {
        Ok(value) => (String::from_reg_value(&value)?, value.vtype),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            (String::new(), RegType::REG_EXPAND_SZ)
        }
        Err(error) => return Err(error),
    };
    let Some(next) = edit(&current) else {
        return Ok(false);
    };
    let bytes = OsStr::new(&next)
        .encode_wide()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect::<Vec<_>>();
    key.set_raw_value(
        "Path",
        &winreg::RegValue {
            bytes: bytes.into(),
            vtype,
        },
    )?;
    Ok(true)
}

fn same_dir(entry: &str, dir: &Path) -> bool {
    let normalize = |value: &str| {
        value
            .trim()
            .trim_matches('"')
            .trim_end_matches('\\')
            .to_lowercase()
    };
    normalize(entry) == normalize(&dir.to_string_lossy())
}

fn with_entry(path: &str, dir: &Path) -> Option<String> {
    if path.split(';').any(|entry| same_dir(entry, dir)) {
        return None;
    }
    let base = path.trim_end_matches(';');
    let dir = dir.to_string_lossy();
    Some(if base.is_empty() {
        dir.into_owned()
    } else {
        format!("{base};{dir}")
    })
}

fn without_entry(path: &str, dir: &Path) -> Option<String> {
    let kept = path
        .split(';')
        .filter(|entry| !same_dir(entry, dir))
        .collect::<Vec<_>>();
    (kept.len() != path.split(';').count()).then(|| kept.join(";"))
}

/// Tells Explorer, and the terminals it starts next, that the user's
/// environment changed. Without it a new terminal sees the old PATH until the
/// user signs out.
fn announce_environment() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    let name = OsStr::new("Environment")
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    // SAFETY: `name` is a NUL-terminated UTF-16 string that outlives the call.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            name.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            // Per window. The update hook has 15 s in all.
            200,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_the_bin_folder_once_and_removes_only_it() {
        let bin = Path::new(r"C:\Users\a\AppData\Local\jaal-browser\bin");
        assert_eq!(with_entry("", bin).as_deref(), Some(bin.to_str().unwrap()));
        let added = with_entry(r"C:\tools;%USERPROFILE%\go\bin;", bin).unwrap();
        assert_eq!(
            added,
            format!(r"C:\tools;%USERPROFILE%\go\bin;{}", bin.display())
        );
        assert_eq!(with_entry(&added, bin), None);
        assert_eq!(
            with_entry(r"C:\tools;c:\users\a\appdata\local\JAAL-BROWSER\bin\", bin),
            None
        );
        assert_eq!(
            without_entry(&added, bin).as_deref(),
            Some(r"C:\tools;%USERPROFILE%\go\bin")
        );
        assert_eq!(without_entry(r"C:\tools;C:\other\bin", bin), None);
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names = fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().into_string().unwrap())
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    /// Starts a copy of cmd.exe as `bin\jaal.exe`, standing in for a
    /// `jaal mcp` an agent host keeps open.
    fn run_from(bin: &Path) -> std::process::Child {
        fs::create_dir_all(bin).unwrap();
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        fs::copy(system.join("cmd.exe"), bin.join(COMMAND)).unwrap();
        std::process::Command::new(bin.join(COMMAND))
            .args(["/c", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    fn leaves_a_running_copy_in_place_until_the_next_start() {
        let root = std::env::temp_dir().join(format!("jaal-command-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let shipped = root.join(SHIPPED);
        fs::write(&shipped, "new").unwrap();
        let command = JaalCommand {
            shipped: shipped.clone(),
            bin: bin.clone(),
            environment: String::new(),
        };
        let mut running = run_from(&bin);
        let placed = place(&shipped, &bin);
        let while_running = names(&bin);
        let early_start = command.finish_pending();
        let after_early_start = names(&bin);
        running.kill().unwrap();
        running.wait().unwrap();
        assert!(!placed.unwrap());
        early_start.unwrap();
        assert_eq!(while_running, [COMMAND, PENDING]);
        assert_eq!(after_early_start, [COMMAND, PENDING]);
        // Windows can hold the image for a moment after the process exits.
        for _ in 0..50 {
            command.finish_pending().unwrap();
            if !bin.join(PENDING).exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(names(&bin), [COMMAND]);
        assert_eq!(fs::read_to_string(bin.join(COMMAND)).unwrap(), "new");
        assert!(place(&shipped, &bin).unwrap());
        assert_eq!(names(&bin), [COMMAND]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn edits_only_the_named_environment_key() {
        let key = format!(
            r"Software\jaal-command-test-{}\Environment",
            std::process::id()
        );
        let bin = std::env::temp_dir().join(format!("jaal-command-key-{}", std::process::id()));
        let command = JaalCommand {
            shipped: PathBuf::new(),
            bin: bin.clone(),
            environment: key.clone(),
        };
        assert!(edit_path(&key, |path| with_entry(path, &bin)).unwrap());
        assert!(!edit_path(&key, |path| with_entry(path, &bin)).unwrap());
        let stored = RegKey::predef(HKEY_CURRENT_USER).open_subkey(&key).unwrap();
        let value = stored.get_raw_value("Path").unwrap();
        assert_eq!(value.vtype, RegType::REG_EXPAND_SZ);
        assert_eq!(
            String::from_reg_value(&value).unwrap(),
            bin.to_string_lossy()
        );
        let mut running = run_from(&bin);
        let uninstalled = command.uninstall();
        running.kill().unwrap();
        running.wait().unwrap();
        let aside =
            std::env::temp_dir().join(format!("jaal-uninstalled-{}.exe", std::process::id()));
        let _ = fs::remove_file(aside);
        uninstalled.unwrap();
        assert_eq!(stored.get_value::<String, _>("Path").unwrap(), "");
        assert!(!bin.exists());
        let parent = key.trim_end_matches(r"\Environment");
        RegKey::predef(HKEY_CURRENT_USER)
            .delete_subkey_all(parent)
            .unwrap();
    }
}
