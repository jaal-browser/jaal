use futures::StreamExt;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Downloading(Option<i16>),
    Preparing,
}

impl Stage {
    fn describe(self, version: &str) -> String {
        match self {
            Self::Downloading(None) => format!("Downloading {version}…"),
            Self::Downloading(Some(percent)) => format!("Downloading {version}… {percent}%"),
            Self::Preparing => "Preparing update…".into(),
        }
    }
}

/// Velopack reports one number for two kinds of download. With N deltas it sends
/// `i / N * 70` after delta i finishes, 70 when Update.exe starts patching and 100 when
/// it is done. A full package counts its bytes from 5 to 100 and is then verified. When
/// a delta fails, Velopack falls back to the full package and its count starts over,
/// so any number off the delta sequence means a full download.
struct Download {
    deltas: usize,
    seen: usize,
}

impl Download {
    fn new(deltas: usize) -> Self {
        Self { deltas, seen: 0 }
    }

    fn step(&mut self, value: i16) -> Stage {
        if self.deltas > 0 {
            let (finished, total) = (self.seen, self.deltas);
            self.seen += 1;
            let expected = match finished {
                // Velopack's own float arithmetic, so the truncation matches.
                _ if finished < total => ((finished as f64 / total as f64) * 70.0) as i16,
                _ if finished == total => 70,
                _ => 100,
            };
            if value == expected {
                return match finished {
                    _ if finished < total => Stage::Downloading(Some(
                        i16::try_from((finished + 1) * 100 / total).unwrap_or(100),
                    )),
                    _ => Stage::Preparing,
                };
            }
            self.deltas = 0;
        }
        match value {
            100.. => Stage::Preparing,
            ..=0 => Stage::Downloading(None),
            _ => Stage::Downloading(Some(value)),
        }
    }
}

fn download(
    manager: &UpdateManager,
    update: &velopack::UpdateInfo,
    report: &(dyn Fn(String) + Sync),
) -> Result<(), velopack::Error> {
    let version = &update.TargetFullRelease.Version;
    report(Stage::Downloading(None).describe(version));
    let mut download = Download::new(if update.BaseRelease.is_some() {
        update.DeltasToTarget.len()
    } else {
        0
    });
    let (send, values) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        // Velopack drops the sender when it returns, which ends this loop.
        scope.spawn(move || {
            let mut shown = Stage::Downloading(None);
            for value in values {
                let stage = download.step(value);
                if stage != shown {
                    shown = stage;
                    report(stage.describe(version));
                }
            }
        });
        manager.download_updates(update, Some(send))
    })
}

fn check(report: &(dyn Fn(String) + Sync)) -> Result<Option<Ready>, velopack::Error> {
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
        download(&manager, &update, report)?;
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

enum Progress {
    Status(String),
    Done(Result<Option<Ready>, String>),
}

fn start_check(
    manual: bool,
) -> Result<futures::channel::mpsc::UnboundedReceiver<Progress>, std::io::Error> {
    let (send, receive) = futures::channel::mpsc::unbounded();
    std::thread::Builder::new()
        .name("jaal-update".into())
        .spawn(move || {
            use windows_sys::Win32::System::Threading::{
                GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
            };
            // Windows background mode lowers both CPU and I/O priority. That suits the timed
            // check, but someone who clicked Check now is waiting on the result.
            if !manual {
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
            }
            let result = check(&|status| {
                let _ = send.unbounded_send(Progress::Status(status));
            });
            let _ = send.unbounded_send(Progress::Done(result.map_err(|error| error.to_string())));
        })?;
    Ok(receive)
}

impl crate::shell::Shell {
    /// Returns false when a check is already running or an update is waiting to install.
    pub(crate) fn begin_update_check(&mut self, cx: &mut gpui::Context<Self>) -> bool {
        if self.pending_update.is_some() || self.update_checking {
            return false;
        }
        self.update_checking = true;
        self.show_update_status("Checking for updates…".into(), cx);
        true
    }

    fn show_update_status(&mut self, status: String, cx: &mut gpui::Context<Self>) {
        self.update_status = status;
        self.refresh_settings(cx);
        cx.notify();
    }

    fn finish_update_check(
        &mut self,
        result: Result<Option<Ready>, String>,
        cx: &mut gpui::Context<Self>,
    ) {
        self.update_checking = false;
        let status = match result {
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
        self.show_update_status(status, cx);
    }
}

/// The caller claims the check with `begin_update_check`; this releases it when the check ends.
async fn run_check(
    shell: gpui::WeakEntity<crate::shell::Shell>,
    manual: bool,
    cx: &mut gpui::AsyncApp,
) -> bool {
    let mut result = Err("the update thread stopped without a result".to_string());
    match start_check(manual) {
        Ok(mut progress) => {
            while let Some(event) = progress.next().await {
                match event {
                    Progress::Status(status) => {
                        let _ = shell.update(cx, |shell, cx| shell.show_update_status(status, cx));
                    }
                    Progress::Done(done) => {
                        result = done;
                        break;
                    }
                }
            }
        }
        Err(error) => result = Err(error.to_string()),
    }
    let ready = matches!(result, Ok(Some(_)));
    let _ = shell.update(cx, |shell, cx| shell.finish_update_check(result, cx));
    ready
}

pub(crate) fn check_now(cx: &mut gpui::Context<crate::shell::Shell>) {
    cx.spawn(async move |shell, cx| run_check(shell, true, cx).await)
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
            // The window handle, unlike a weak entity, fails once the window closes.
            let claimed = shell.update(cx, |shell, _, cx| {
                shell.begin_update_check(cx).then(|| cx.weak_entity())
            });
            match claimed {
                Ok(Some(weak)) => {
                    if run_check(weak, false, cx).await {
                        break;
                    }
                }
                Ok(None) => {}
                Err(_) => break,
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

    fn stages(deltas: usize, values: &[i16]) -> Vec<String> {
        let mut download = Download::new(deltas);
        values
            .iter()
            .map(|value| download.step(*value).describe("0.1.0-alpha.5"))
            .collect()
    }

    #[test]
    fn full_download_counts_bytes_then_prepares() {
        assert_eq!(
            stages(0, &[5, 40, 95, 100]),
            [
                "Downloading 0.1.0-alpha.5… 5%",
                "Downloading 0.1.0-alpha.5… 40%",
                "Downloading 0.1.0-alpha.5… 95%",
                "Preparing update…",
            ]
        );
    }

    #[test]
    fn delta_download_counts_finished_deltas_then_prepares_while_patching() {
        assert_eq!(
            stages(3, &[0, 23, 46, 70, 100]),
            [
                "Downloading 0.1.0-alpha.5… 33%",
                "Downloading 0.1.0-alpha.5… 66%",
                "Downloading 0.1.0-alpha.5… 100%",
                "Preparing update…",
                "Preparing update…",
            ]
        );
        assert_eq!(stages(7, &[0, 10])[1], "Downloading 0.1.0-alpha.5… 28%");
    }

    #[test]
    fn failed_delta_falls_back_to_counting_the_full_download() {
        assert_eq!(
            stages(1, &[0, 70, 5, 70, 100]),
            [
                "Downloading 0.1.0-alpha.5… 100%",
                "Preparing update…",
                "Downloading 0.1.0-alpha.5… 5%",
                "Downloading 0.1.0-alpha.5… 70%",
                "Preparing update…",
            ]
        );
        assert_eq!(
            stages(2, &[0, 5, 70]),
            [
                "Downloading 0.1.0-alpha.5… 50%",
                "Downloading 0.1.0-alpha.5… 5%",
                "Downloading 0.1.0-alpha.5… 70%",
            ]
        );
        assert_eq!(stages(1, &[50])[0], "Downloading 0.1.0-alpha.5… 50%");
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
