use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;
use velopack::locator::{LocationContext, auto_locate_app_manifest};
use velopack::sources::{FileSource, GithubSource, HttpSource, NoneSource};
use velopack::{UpdateCheck, UpdateManager, VelopackAsset};

const DEFAULT_UPDATE_URL: &str = "https://github.com/jaal-browser/jaal";

#[derive(Clone)]
struct Ready {
    manager: UpdateManager,
    package: VelopackAsset,
}

/// The engine event sink owns a copy so it can restart after the sidebar closes.
#[derive(Clone, Default)]
pub(crate) struct Restart(Rc<Cell<Option<Ready>>>);

impl Restart {
    pub(crate) fn on_event(&self, event: &jaal_engine::Event) {
        match event {
            jaal_engine::Event::QuitCancelled => self.0.set(None),
            jaal_engine::Event::WillQuit => {
                if let Some(ready) = self.0.take()
                    && let Err(error) = ready.manager.wait_exit_then_apply_updates(
                        &ready.package,
                        true,
                        true,
                        std::iter::empty::<String>(),
                    )
                {
                    crate::log(&format!("update: could not restart: {error}"));
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone)]
pub(crate) struct PendingUpdate {
    ready: Ready,
    restart: Restart,
}

impl PendingUpdate {
    pub(crate) fn restart(&self, engine: jaal_engine::Engine) {
        self.restart.0.set(Some(self.ready.clone()));
        // Chromium runs its close checks and saves the session before WillQuit.
        if let Err(error) = engine.quit() {
            self.restart.0.set(None);
            crate::log(&format!("update: could not quit: {error}"));
        }
    }
}

fn check_delays(first_run: bool, args: &[String]) -> impl Iterator<Item = Duration> + use<> {
    let background = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--jaal-background");
    std::iter::once(Duration::from_secs(25))
        .chain(std::iter::repeat(Duration::from_hours(4)))
        .take(if first_run || background {
            0
        } else {
            usize::MAX
        })
}

fn manager() -> Option<UpdateManager> {
    let locator = auto_locate_app_manifest(LocationContext::FromCurrentExe).ok()?;
    let override_url = std::env::var("JAAL_UPDATE_URL").ok();
    let url = override_url
        .as_deref()
        .or(option_env!("JAAL_UPDATE_URL").filter(|url| !url.trim().is_empty()))
        .unwrap_or(DEFAULT_UPDATE_URL)
        .trim();
    let manager = if url.is_empty() {
        // An already downloaded update remains available when the feed is disabled.
        UpdateManager::new(NoneSource {}, None, None)
    } else if let Ok(url) = url::Url::parse(url)
        && url.scheme() == "https"
    {
        if url.host_str() == Some("github.com") {
            let prerelease = locator.get_manifest_channel() != "stable";
            UpdateManager::new(
                GithubSource::new(url.as_str(), None, prerelease),
                None,
                None,
            )
        } else {
            UpdateManager::new(HttpSource::new(url.as_str()), None, None)
        }
    } else if override_url.is_some() && std::path::Path::new(url).is_absolute() {
        UpdateManager::new(FileSource::new(url), None, None)
    } else {
        crate::log("update: expected an HTTPS feed or an absolute local feed folder");
        return None;
    };
    manager.ok()
}

fn package_for_app(package: &VelopackAsset, app_id: &str) -> bool {
    package.PackageId == app_id
        && package.FileName.ends_with(".nupkg")
        && package
            .FileName
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
}

fn check() -> Result<Option<Ready>, velopack::Error> {
    let Some(manager) = manager() else {
        return Ok(None);
    };
    let app_id = manager.get_app_id();
    if let Some(package) = manager
        .get_update_pending_restart()
        .filter(|package| package_for_app(package, &app_id))
    {
        return Ok(Some(Ready { manager, package }));
    }
    if let UpdateCheck::UpdateAvailable(update) = manager.check_for_updates()? {
        if !std::iter::once(&update.TargetFullRelease)
            .chain(update.DeltasToTarget.iter())
            .all(|package| package_for_app(package, &app_id))
        {
            crate::log("update: feed contains a package with an unexpected ID or filename");
            return Ok(None);
        }
        manager.download_updates(&update, None)?;
        return Ok(Some(Ready {
            manager,
            package: update.TargetFullRelease,
        }));
    }
    Ok(None)
}

pub(crate) fn build_info() -> (String, String) {
    match auto_locate_app_manifest(LocationContext::FromCurrentExe) {
        Ok(locator) => (
            locator.get_manifest_version().to_string(),
            locator.get_manifest_channel(),
        ),
        Err(_) => (
            crate::settings::APP_VERSION.trim().into(),
            "Development".into(),
        ),
    }
}

fn start_check() -> Result<
    futures::channel::oneshot::Receiver<Result<Option<Ready>, velopack::Error>>,
    std::io::Error,
> {
    let (send, receive) = futures::channel::oneshot::channel();
    std::thread::Builder::new()
        .name("jaal-update".into())
        .spawn(move || {
            use windows_sys::Win32::System::Threading::{
                GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
            };
            // Windows background mode lowers both CPU and I/O priority.
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
            let _ = send.send(check());
        })?;
    Ok(receive)
}

impl crate::shell::Shell {
    fn finish_update_check(
        &mut self,
        result: Result<Option<Ready>, String>,
        cx: &mut gpui::Context<Self>,
    ) {
        self.update_checking = false;
        self.update_status = match result {
            Ok(Some(ready)) => {
                let message = format!("Version {} is ready to install.", ready.package.Version);
                crate::log(&format!("update: ready {}", ready.package.Version));
                self.pending_update = Some(PendingUpdate {
                    ready,
                    restart: self.update_restart.clone(),
                });
                message
            }
            Ok(None) => "No updates found.".into(),
            Err(error) => {
                crate::log(&format!("update: check failed: {error}"));
                "Could not check for updates.".into()
            }
        };
        self.refresh_settings(cx);
        cx.notify();
    }
}

async fn receive_check() -> Result<Option<Ready>, String> {
    start_check()
        .map_err(|error| error.to_string())?
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

pub(crate) fn check_now(cx: &mut gpui::Context<crate::shell::Shell>) {
    cx.spawn(async move |shell, cx| {
        let result = receive_check().await;
        let _ = shell.update(cx, |shell, cx| shell.finish_update_check(result, cx));
    })
    .detach();
}

pub(crate) fn watch(
    shell: gpui::WindowHandle<crate::shell::Shell>,
    args: &[String],
    first_run: bool,
    restart: Restart,
    cx: &mut gpui::App,
) {
    let _ = shell.update(cx, |shell, _, _| shell.update_restart = restart);
    let mut delays = check_delays(first_run, args).peekable();
    if delays.peek().is_none() {
        return;
    }
    // Unpacked development builds and the fallback ZIP have no Update.exe.
    if auto_locate_app_manifest(LocationContext::FromCurrentExe).is_err() {
        return;
    }
    let clock = cx.background_executor().clone();
    cx.spawn(async move |cx| {
        for delay in delays {
            clock.timer(delay).await;
            match shell.update(cx, |shell, _, _| {
                if shell.pending_update.is_some() || shell.update_checking {
                    return false;
                }
                shell.update_checking = true;
                true
            }) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(_) => break,
            }
            let result = receive_check().await;
            let ready = matches!(result, Ok(Some(_)));
            let _ = shell.update(cx, |shell, _, cx| shell.finish_update_check(result, cx));
            if ready {
                break;
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_soon_after_start_then_every_four_hours() {
        assert_eq!(
            check_delays(false, &[]).take(3).collect::<Vec<_>>(),
            [25, 14_400, 14_400].map(Duration::from_secs)
        );
    }

    #[test]
    fn skips_the_entire_setup_run_and_background_checks() {
        assert_eq!(check_delays(true, &[]).next(), None);
        assert_eq!(
            check_delays(false, &["--jaal-background".into()]).next(),
            None,
        );
    }
}
