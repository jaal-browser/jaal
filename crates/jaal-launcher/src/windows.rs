use std::ffi::OsString;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use velopack::VelopackApp;
use velopack::locator::{LocationContext, auto_locate_app_manifest};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

struct Install {
    name: String,
    profile: PathBuf,
    launcher: PathBuf,
    binaries: PathBuf,
    app_id: String,
    command: crate::command::JaalCommand,
}

impl Install {
    fn locate() -> Result<Self, Box<dyn std::error::Error>> {
        let locator = auto_locate_app_manifest(LocationContext::FromCurrentExe)?;
        let root = locator.get_root_dir();
        let id = locator.get_manifest_id();
        let title = locator.get_manifest_title();
        let (name, profile, bin, environment) = if id == "jaal-browser" {
            // Velopack removes its entire root on uninstall. The ZIP and
            // Velopack installs share the profile outside that root. The
            // `jaal` command lives there too, out of reach of Velopack's
            // update.
            let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is missing")?;
            let jaal = PathBuf::from(local).join("jaal");
            (
                "jaal".to_owned(),
                jaal.join("User Data"),
                jaal.join("bin"),
                "Environment".to_owned(),
            )
        } else if id.starts_with("jaal-update-test-") {
            let environment = format!(r"Software\{id}\Environment");
            let profile = root.with_extension("profile");
            (id, profile, root.with_extension("bin"), environment)
        } else {
            return Err(format!("unexpected jaal package ID {id}").into());
        };
        let binaries = locator.get_current_bin_dir();
        Ok(Self {
            name,
            profile,
            launcher: root.join(format!("{title}.exe")),
            command: crate::command::JaalCommand {
                shipped: binaries.join(crate::command::SHIPPED),
                bin,
                environment,
            },
            binaries,
            app_id: locator.get_app_user_model_id(),
        })
    }

    fn repair_pins(&self) {
        let Some(pinned) = crate::pins::pinned_dir() else {
            return;
        };
        let count = crate::pins::repair(&pinned, &self.binaries, &self.launcher, &self.app_id);
        if count > 0 {
            eprintln!("jaal launcher: pointed {count} taskbar pin(s) at the launcher");
        }
    }

    fn registry_paths(&self) -> (String, String, String) {
        let prog_id = format!("{}HTML", self.name);
        (
            format!(r"Clients\StartMenuInternet\{}", self.name),
            format!(r"Classes\{prog_id}"),
            prog_id,
        )
    }

    fn register(&self) -> io::Result<()> {
        // Velopack extracts a new current directory on every update. Grant
        // chromeInstallFiles and lpacChromeInstallFiles RX, as Chromium's
        // configure_app_container_sandbox.cc does for its installed files.
        let windows = std::env::var_os("SystemRoot")
            .ok_or_else(|| io::Error::other("SystemRoot is missing"))?;
        let permissions = Command::new(PathBuf::from(windows).join("System32").join("icacls.exe"))
            .creation_flags(CREATE_NO_WINDOW)
            .arg(&self.binaries)
            .args([
                "/grant:r",
                "*S-1-15-3-1024-3424233489-972189580-2057154623-747635277-1604371224-316187997-3786583170-1043257646:(OI)(CI)(RX)",
                "*S-1-15-3-1024-2302894289-466761758-1166120688-1039016420-2430351297-4240214049-4028510897-3317428798:(OI)(CI)(RX)",
                "/Q",
            ])
            .status()?;
        if !permissions.success() {
            return Err(io::Error::other(format!(
                "could not grant Chromium sandbox access: {permissions}"
            )));
        }

        let software = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
            "Software",
            winreg::enums::KEY_READ | winreg::enums::KEY_WRITE,
        )?;
        let (client, class, prog_id) = self.registry_paths();
        let capabilities = format!(r"{client}\Capabilities");
        let icon = format!("{},0", self.launcher.display());
        let launch = format!(r#""{}""#, self.launcher.display());
        let description = format!("{} web browser", self.name);
        let info = [
            ("ApplicationName", self.name.as_str()),
            ("ApplicationDescription", description.as_str()),
            ("ApplicationIcon", icon.as_str()),
        ];

        set_values(&software, &class, &[("", "jaal document")])?;
        set_values(&software, &format!(r"{class}\DefaultIcon"), &[("", &icon)])?;
        set_values(
            &software,
            &format!(r"{class}\shell\open\command"),
            &[("", &format!(r#"{launch} -- "%1""#))],
        )?;
        set_values(&software, &format!(r"{class}\Application"), &info)?;
        set_values(&software, &client, &[("", &self.name)])?;
        set_values(&software, &format!(r"{client}\DefaultIcon"), &[("", &icon)])?;
        set_values(
            &software,
            &format!(r"{client}\shell\open\command"),
            &[("", &launch)],
        )?;
        set_values(&software, &capabilities, &info)?;
        set_values(
            &software,
            &format!(r"{capabilities}\StartMenu"),
            &[("StartMenuInternet", &self.name)],
        )?;
        set_values(
            &software,
            &format!(r"{capabilities}\URLAssociations"),
            &[("http", &prog_id), ("https", &prog_id)],
        )?;
        let associations = [".htm", ".html", ".pdf", ".svg", ".webp"]
            .map(|extension| (extension, prog_id.as_str()));
        set_values(
            &software,
            &format!(r"{capabilities}\FileAssociations"),
            &associations,
        )?;
        set_values(
            &software,
            "RegisteredApplications",
            &[(&self.name, &format!(r"Software\{capabilities}"))],
        )
    }

    fn unregister(&self) -> io::Result<()> {
        let software = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
            "Software",
            winreg::enums::KEY_READ | winreg::enums::KEY_WRITE,
        )?;
        let (client, class, _) = self.registry_paths();
        let remove = |path: &str| ignore_missing(software.delete_subkey_all(path));
        // The ZIP may have replaced the registration since Velopack installed.
        let command = software
            .open_subkey(format!(r"{client}\shell\open\command"))
            .and_then(|key| key.get_value::<String, _>(""));
        if command.as_deref().ok() != Some(&format!(r#""{}""#, self.launcher.display())) {
            return Ok(());
        }
        let registered = software
            .open_subkey_with_flags("RegisteredApplications", winreg::enums::KEY_SET_VALUE)?;
        ignore_missing(registered.delete_value(&self.name))?;
        remove(&client)?;
        remove(&class)
    }

    /// The browser works without the command, so a failure here is logged
    /// and the install goes on.
    fn add_command(&self) {
        if let Err(error) = self.command.install() {
            eprintln!("jaal command: {error}");
        }
    }

    fn start_browser(&self) -> io::Result<()> {
        let mut profile = OsString::from("--user-data-dir=");
        profile.push(&self.profile);
        Command::new(self.binaries.join("chrome.exe"))
            .arg(profile)
            .args(std::env::args_os().skip(1))
            .spawn()?;
        Ok(())
    }
}

fn set_values(root: &RegKey, path: &str, values: &[(&str, &str)]) -> io::Result<()> {
    let (key, _) = root.create_subkey(path)?;
    for (name, value) in values {
        key.set_value(*name, value)?;
    }
    Ok(())
}

fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn launch() -> Result<(), Box<dyn std::error::Error>> {
    let install = Install::locate()?;
    let hook = |result: io::Result<()>| {
        if let Err(error) = result {
            eprintln!("jaal browser registration: {error}");
            std::process::exit(1);
        }
    };
    // Velopack creates and removes its Desktop and Start menu shortcuts.
    // The hooks keep Windows Default Apps pointed at the same root launcher.
    VelopackApp::build()
        .set_auto_apply_on_startup(false)
        .on_after_install_fast_callback(|_| {
            install.repair_pins();
            hook(install.register());
            install.add_command();
        })
        .on_after_update_fast_callback(|_| {
            install.repair_pins();
            hook(install.register());
            install.add_command();
        })
        .on_before_uninstall_fast_callback(|_| {
            if let Err(error) = install.command.uninstall() {
                eprintln!("jaal command: {error}");
            }
            hook(install.unregister());
        })
        .run();

    install.start_browser()?;
    // The install and update hooks above repair pins too. A start catches
    // any they missed, once the browser is on its way.
    install.repair_pins();
    if let Err(error) = install.command.finish_pending() {
        eprintln!("jaal command: {error}");
    }
    Ok(())
}
