//! jaal's setup window uses option A from docs/plan.md, the quiet column.
//! A top-level window of its own, 520 by 680, in the icon's Clay and Ink
//! colors, one choice per screen, with music and sound. On a first run it
//! shows before the browser window exists and hands over to it at the end;
//! from the command bar it runs again over the browser.
//!
//! Under --jaal-background (jaal's checks) it opens behind every other
//! window, never takes activation and plays no sound.

pub mod browser_icon;
pub mod first_run;
pub mod import;
pub mod palette;
pub mod sound;
pub mod steps;
pub mod system;
mod view;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext, Bounds, Context, FocusHandle, Focusable, KeyBinding, Task, TitlebarOptions,
    Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
    actions, px, size,
};

use crate::log;
use crate::look::Look;
use import::{Importer, Kind, Run};
use palette::Palette;
use sound::{Sfx, Sound};
use steps::{DefaultStage, Flow, Mode, PasswordStage, Screen, Theme};
use system::CsvWatch;

pub const WIDTH: f32 = 520.;
pub const HEIGHT: f32 = 680.;
/// How long the window's colors take to follow a look change.
const FADE: Duration = Duration::from_millis(500);

actions!(setup, [Primary, Back, ToggleMute, FocusNext, FocusPrevious]);
#[cfg(target_os = "macos")]
actions!(setup, [Close]);

const CONTEXT: &str = "Setup";

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Primary, Some(CONTEXT)),
        KeyBinding::new("space", Primary, Some(CONTEXT)),
        KeyBinding::new("tab", FocusNext, Some(CONTEXT)),
        KeyBinding::new("shift-tab", FocusPrevious, Some(CONTEXT)),
        KeyBinding::new("down", FocusNext, Some(CONTEXT)),
        KeyBinding::new("right", FocusNext, Some(CONTEXT)),
        KeyBinding::new("up", FocusPrevious, Some(CONTEXT)),
        KeyBinding::new("left", FocusPrevious, Some(CONTEXT)),
        KeyBinding::new("escape", Back, Some(CONTEXT)),
        KeyBinding::new("m", ToggleMute, Some(CONTEXT)),
    ]);
    #[cfg(target_os = "macos")]
    cx.bind_keys([KeyBinding::new("cmd-w", Close, Some(CONTEXT))]);
}

/// `JAAL_UI_THEME`, as the browser reads it: light or dark in place of
/// the system's.
fn theme_override() -> Option<bool> {
    match std::env::var("JAAL_UI_THEME").as_deref() {
        Ok("dark") => Some(true),
        Ok("light") => Some(false),
        _ => None,
    }
}

fn background() -> bool {
    std::env::args().any(|arg| arg == "--jaal-background")
}

/// Setup imports into the current window's profile, or the profile the
/// engine will open after first run.
pub fn importer(
    engine: jaal_engine::Engine,
    window: Option<jaal_engine::Window>,
) -> Box<dyn Importer> {
    if std::env::var("JAAL_UI_FAKE_IMPORT").as_deref() == Ok("1") {
        let mut fake = import::FakeImporter::default();
        if let Some(ms) = std::env::var("JAAL_UI_FAKE_IMPORT_MS")
            .ok()
            .and_then(|ms| ms.parse().ok())
        {
            fake.length = Duration::from_millis(ms);
        }
        Box::new(fake)
    } else if engine.supports_import() {
        Box::new(import::EngineImporter::new(engine, window))
    } else {
        Box::new(import::NoImporter)
    }
}

/// An import that may still be running when setup closes, with the
/// importer it runs on. The browser finishes it.
pub struct ImportJob {
    pub run: Run,
    pub importer: Box<dyn Importer>,
}

impl ImportJob {
    /// What the run brought, for the browser's toast: "66 tabs, 508
    /// bookmarks and 6 spaces".
    pub fn summary(&self, spaces: usize, passwords: i64) -> Vec<String> {
        let mut parts = Vec::new();
        let mut add = |n: i64, one: &str, many: &str| {
            if n > 0 {
                parts.push(format!("{} {}", fmt(n), if n == 1 { one } else { many }));
            }
        };
        add(self.run.count(Kind::Tabs).total, "tab", "tabs");
        add(
            self.run.count(Kind::Bookmarks).total,
            "bookmark",
            "bookmarks",
        );
        add(spaces as i64, "space", "spaces");
        add(
            self.run.count(Kind::History).total,
            "page of history",
            "pages of history",
        );
        add(
            passwords + self.run.count(Kind::Passwords).total,
            "password",
            "passwords",
        );
        parts
    }
}

/// What setup decided, for the browser.
pub struct Outcome {
    pub mode: Mode,
    /// The first space's look, from the look step. None when only the
    /// import ran, or setup was skipped.
    pub first_look: Option<Look>,
    /// A browser's other profiles, as new spaces.
    pub profile_spaces: Vec<String>,
    pub import: Option<ImportJob>,
    pub passwords: i64,
    pub search_engine: Option<&'static str>,
    pub skipped: bool,
}

impl Outcome {
    /// The toast the browser shows when it opens.
    pub fn toast(&self) -> String {
        let spaces = self.profile_spaces.len()
            + self.import.as_ref().map_or(0, |job| {
                job.run.sidebars().iter().map(|(_, s)| s.spaces.len()).sum()
            });
        let parts = self
            .import
            .as_ref()
            .map(|job| job.summary(spaces, self.passwords))
            .unwrap_or_default();
        // The toast sits in the sidebar: the two biggest things only.
        if parts.is_empty() {
            "jaal is ready".into()
        } else {
            format!("Brought over {}", and_list(&parts[..parts.len().min(2)]))
        }
    }
}

pub fn fmt(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 { format!("-{out}") } else { out }
}

pub fn and_list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

pub fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{} {}", fmt(n), if n == 1 { one } else { many })
}

type OnFinish = Box<dyn FnOnce(Outcome, &mut App)>;
pub type OnClose = Box<dyn FnOnce(&mut App)>;

pub struct Setup {
    flow: Flow,
    importer: Option<Box<dyn Importer>>,
    scanning: bool,
    run: Option<Run>,
    /// How many kinds have rung their bell.
    rung: usize,
    rang_done: bool,
    sound: Sound,
    muted: bool,
    focus: FocusHandle,
    /// When the screen came in, and from which side.
    entered: Instant,
    direction: i8,
    leaving: Option<(Screen, Instant)>,
    painting_leaving: bool,
    watch: Option<CsvWatch>,
    csv: Option<(PathBuf, i64)>,
    csv_importing: bool,
    csv_queued: bool,
    csv_error: Option<String>,
    /// Whether a found password file was moved to the system Trash or Recycle Bin.
    csv_recycled: bool,
    system_dark: bool,
    on_finish: Option<OnFinish>,
    /// Called when the user closes the window on a first run: jaal quits.
    on_close: Option<OnClose>,
    window: gpui::AnyWindowHandle,
    /// Keyboard stops on this screen, in drawing order (view.rs, `act`).
    focusables: std::cell::RefCell<Vec<FocusHandle>>,
    focus_count: std::cell::Cell<usize>,
    /// The colors a look change fades from, and since when.
    fade_from: Option<(Palette, Instant)>,
    /// The screen changed: the window's root takes the keyboard back.
    refocus: std::cell::Cell<bool>,
    _poll: Task<()>,
}

/// Opens setup. `on_finish` gets what was decided when it ends; on a first
/// run `on_close` runs instead if the user closes the window.
pub fn open(
    mode: Mode,
    importer: Box<dyn Importer>,
    on_finish: impl FnOnce(Outcome, &mut App) + 'static,
    on_close: Option<OnClose>,
    cx: &mut App,
) -> Option<WindowHandle<Setup>> {
    let background = background();
    let args: Vec<String> = std::env::args().collect();
    let sound = Sound::start(&args);
    let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Set up jaal".into()),
            appears_transparent: !cfg!(target_os = "macos"),
            traffic_light_position: None,
        }),
        focus: !background,
        // In the background the window is shown behind the others below.
        show: !background,
        kind: WindowKind::Normal,
        is_movable: true,
        is_resizable: false,
        is_minimizable: true,
        window_background: WindowBackgroundAppearance::Opaque,
        app_id: Some("jaal.setup".into()),
        ..Default::default()
    };
    let on_finish: OnFinish = Box::new(on_finish);
    let handle = cx
        .open_window(options, move |window, cx| {
            cx.new(|cx| Setup::new(mode, importer, sound, on_finish, on_close, window, cx))
        })
        .map_err(|error| log(&format!("ui: setup window: {error}")))
        .ok()?;
    let _placed = handle.update(cx, |setup, window, cx| {
        if !background {
            window.activate_window();
        }
        window.focus(&setup.focus);
        setup.enter(setup.flow.screen, 1, cx);
        #[cfg(target_os = "windows")]
        if background {
            return Some((
                crate::native_view(window).as_ptr() as isize,
                window.scale_factor(),
            ));
        }
        #[cfg(target_os = "windows")]
        None
    });
    if background {
        #[cfg(target_os = "macos")]
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| crate::show_behind(window));
        });
        #[cfg(target_os = "windows")]
        if let Ok(Some((hwnd, scale))) = _placed {
            // Moving the window sends WM_SIZE immediately. Do it outside the update.
            cx.spawn(async move |_| show_behind(hwnd, scale, bounds))
                .detach();
        }
    }
    log(&format!("ui: setup opened ({mode:?})"));
    Some(handle)
}

/// Shows a window behind every other one without activating it, as the
/// engine opens its own windows under --jaal-background.
/// GPUI places a window it doesn't show itself only when it is activated,
/// so the bounds are set here, in physical pixels.
#[cfg(target_os = "windows")]
fn show_behind(hwnd: isize, scale: f32, bounds: Bounds<gpui::Pixels>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_BOTTOM, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        SetWindowLongPtrW, SetWindowPos, WS_EX_NOACTIVATE,
    };
    let physical = |value: gpui::Pixels| (f32::from(value) * scale).round() as i32;
    // SAFETY: the window's own HWND, on its thread.
    unsafe {
        // Never the foreground window, not even when Windows picks a window
        // to activate after another closes: a check's window in front would
        // take the keys of the person using the laptop.
        let style = GetWindowLongPtrW(hwnd as _, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd as _, GWL_EXSTYLE, style | WS_EX_NOACTIVATE as isize);
        SetWindowPos(
            hwnd as _,
            HWND_BOTTOM,
            physical(bounds.origin.x),
            physical(bounds.origin.y),
            physical(bounds.size.width),
            physical(bounds.size.height),
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

impl Setup {
    fn new(
        mode: Mode,
        mut importer: Box<dyn Importer>,
        sound: Sound,
        on_finish: OnFinish,
        on_close: Option<OnClose>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let seed = if std::env::var("JAAL_UI_SETUP_SHUFFLE").as_deref() == Ok("0") {
            0
        } else {
            import::now_seconds() as u64 | 1
        };
        let sources = importer.sources();
        let scanning = sources.is_none();
        let flow = Flow::new(mode, sources.unwrap_or_default(), seed);
        let system_dark = theme_override().unwrap_or_else(|| {
            matches!(
                window.appearance(),
                gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
            )
        });
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = this.update(cx, |setup, cx| setup.closed_by_user(cx));
            true
        });
        cx.observe_window_appearance(window, |this, window, cx| {
            this.system_dark = theme_override().unwrap_or_else(|| {
                matches!(
                    window.appearance(),
                    gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark
                )
            });
            cx.notify();
        })
        .detach();
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
            }
        });
        sound.start_music();
        Setup {
            flow,
            importer: Some(importer),
            scanning,
            run: None,
            rung: 0,
            rang_done: false,
            sound,
            muted: false,
            focus: cx.focus_handle(),
            entered: Instant::now(),
            leaving: None,
            painting_leaving: false,
            direction: 1,
            watch: None,
            csv: None,
            csv_importing: false,
            csv_queued: false,
            csv_error: None,
            csv_recycled: false,
            system_dark,
            on_finish: Some(on_finish),
            on_close,
            window: window.window_handle(),
            focusables: Default::default(),
            focus_count: Default::default(),
            refocus: Default::default(),
            fade_from: None,
            _poll: poll,
        }
    }

    pub fn palette(&self) -> Palette {
        let swatch = &steps::SWATCHES[self.flow.swatch];
        let dark = match self.flow.theme {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => self.system_dark,
        } || (swatch.galaxy
            && self.flow.screen != Screen::Welcome
            && self.flow.theme != Theme::Light);
        Palette::new(dark, swatch.paper, swatch.hue, swatch.tint)
    }

    /// What is on screen now: the palette, or partway through a fade to it.
    pub fn shown_palette(&self) -> Palette {
        let target = self.palette();
        match &self.fade_from {
            Some((from, since)) if !crate::motion::reduced() => {
                let t = since.elapsed().as_secs_f32() / FADE.as_secs_f32();
                if t >= 1. {
                    target
                } else {
                    from.mix(&target, crate::motion::ease_out(t))
                }
            }
            _ => target,
        }
    }

    pub(crate) fn fading(&self) -> bool {
        self.fade_from
            .as_ref()
            .is_some_and(|(_, since)| since.elapsed() < FADE)
    }

    fn sfx(&self, sfx: Sfx) {
        if !self.muted {
            self.sound.play(sfx);
        }
    }

    pub(crate) fn hover_sound(&self) -> Sound {
        if self.muted {
            Sound::off()
        } else {
            self.sound.clone()
        }
    }

    fn enter(&mut self, screen: Screen, direction: i8, cx: &mut Context<Self>) {
        self.leaving = (self.flow.screen != screen).then_some((self.flow.screen, self.entered));
        self.flow.screen = screen;
        self.entered = Instant::now();
        self.direction = direction;
        self.refocus.set(true);
        log(&format!("ui: setup screen {screen:?}"));
        if screen == Screen::Welcome {
            self.ring_dots(cx);
        }
        cx.notify();
    }

    fn move_focus(&self, backward: bool, window: &mut Window, cx: &App) {
        let handles = self.focusables.borrow();
        let stops = &handles[..self.focus_count.get()];
        if stops.is_empty() {
            return;
        }
        let current = window
            .focused(cx)
            .and_then(|focus| stops.iter().position(|stop| *stop == focus));
        let next = match (backward, current) {
            (false, Some(index)) => (index + 1) % stops.len(),
            (true, Some(index)) => index.checked_sub(1).unwrap_or(stops.len() - 1),
            (false, None) => 0,
            (true, None) => stops.len() - 1,
        };
        window.focus(&stops[next]);
    }

    /// The welcome mark's four dots each ring as they appear.
    fn ring_dots(&mut self, cx: &mut Context<Self>) {
        if crate::motion::reduced() {
            return;
        }
        cx.spawn(async move |this, cx| {
            for (index, at) in [1350u64, 200, 200, 200].into_iter().enumerate() {
                cx.background_executor()
                    .timer(Duration::from_millis(at))
                    .await;
                let alive = this.update(cx, |this, _| {
                    if this.flow.screen == Screen::Welcome {
                        this.sfx(Sfx::Dot(index));
                    }
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn go(&mut self, screen: Screen, cx: &mut Context<Self>) {
        let forward = screen_index(screen) > screen_index(self.flow.screen);
        let direction = if forward { 1 } else { -1 };
        self.sfx(Sfx::Step(direction));
        self.enter(screen, direction, cx);
    }

    pub(crate) fn next(&mut self, cx: &mut Context<Self>) {
        match self.flow.next() {
            Some(screen) => self.go(screen, cx),
            None => self.finish(false, cx),
        }
    }

    pub(crate) fn back(&mut self, cx: &mut Context<Self>) {
        if self.flow.screen == Screen::Tour && self.flow.tip > 0 {
            self.flow.tip -= 1;
            self.sfx(Sfx::Select(false));
            cx.notify();
            return;
        }
        if let Some(screen) = self.flow.back() {
            self.go(screen, cx);
        }
    }

    /// Enter: the screen's main button.
    pub(crate) fn primary(&mut self, cx: &mut Context<Self>) {
        match self.flow.screen {
            Screen::Import if self.scanning => {}
            Screen::Import if self.flow.chosen().is_empty() => self.start_fresh(cx),
            Screen::Import | Screen::Choose => self.start_import(cx),
            Screen::Passwords => match self.flow.password_stage {
                PasswordStage::Start
                    if self
                        .flow
                        .password_browser()
                        .is_some_and(import::Browser::is_gecko) =>
                {
                    self.choose_csv(cx);
                }
                PasswordStage::Start => self.open_password_page(cx),
                PasswordStage::Found => self.import_csv(cx),
                PasswordStage::Done => self.password_continue(cx),
                PasswordStage::Opened | PasswordStage::Importing => {}
            },
            Screen::Default => match self.flow.default {
                DefaultStage::Ask => self.open_default_apps(cx),
                _ => self.next(cx),
            },
            Screen::Tour => self.next_tip(cx),
            _ => self.next(cx),
        }
    }

    pub(crate) fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        self.sound.set_muted(self.muted);
        log(&format!(
            "ui: setup sound {}",
            if self.muted { "muted" } else { "on" }
        ));
        cx.notify();
    }

    pub(crate) fn start_fresh(&mut self, cx: &mut Context<Self>) {
        self.flow.fresh_start = true;
        self.sfx(Sfx::Select(false));
        match self.flow.next() {
            Some(screen) => self.go(screen, cx),
            None => self.finish(false, cx),
        }
    }

    pub(crate) fn start_import(&mut self, cx: &mut Context<Self>) {
        let requests = self.flow.requests();
        if requests.is_empty() {
            if self.flow.needs_passwords() {
                self.go(Screen::Passwords, cx);
            }
            return;
        }
        if self.run.is_none() {
            log(&format!(
                "ui: setup imports {}",
                requests
                    .iter()
                    .map(|r| format!("{}/{}", r.browser, r.profile))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            let mut run = Run::new(requests);
            if let Some(importer) = self.importer.as_deref_mut() {
                run.poll(importer);
            }
            self.run = Some(run);
            self.flow.importing = true;
        }
        self.go(Screen::Coming, cx);
    }

    /// "Try again" after a browser couldn't be read.
    pub(crate) fn retry_import(&mut self, cx: &mut Context<Self>) {
        if let (Some(run), Some(importer)) = (self.run.as_mut(), self.importer.as_deref_mut()) {
            log(&format!(
                "ui: setup retries {}",
                run.failed_browsers().join(", ")
            ));
            run.retry_failed();
            run.poll(importer);
            self.rang_done = false;
        }
        self.sfx(Sfx::Select(true));
        cx.notify();
    }

    pub(crate) fn run(&self) -> Option<&Run> {
        self.run.as_ref()
    }

    pub(crate) fn import_finished(&self) -> bool {
        self.run.as_ref().is_some_and(Run::is_done)
    }

    /// Polls the import, the password file and the default browser.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut changed = view::ICONS_LOADED.swap(false, std::sync::atomic::Ordering::SeqCst);
        if self.scanning
            && let Some(importer) = self.importer.as_deref_mut()
            && let Some(sources) = importer.sources()
        {
            self.scanning = false;
            log(&format!(
                "ui: setup found {} browser sources",
                sources.browsers.len()
            ));
            self.flow.set_sources(sources);
            changed = true;
        }
        if let (Some(run), Some(importer)) = (self.run.as_mut(), self.importer.as_deref_mut())
            && !run.is_done()
        {
            changed |= run.poll(importer);
            let finished = Kind::ALL
                .iter()
                .filter(|kind| run.count(**kind).finished)
                .count();
            while self.rung < finished {
                self.sound.play(Sfx::Kind(self.rung));
                self.rung += 1;
            }
            if run.is_done() && !self.rang_done {
                self.rang_done = true;
                log(&format!(
                    "ui: setup import done: {} bookmarks, {} history, {} spaces, {} passwords",
                    run.count(Kind::Bookmarks).total,
                    run.count(Kind::History).total,
                    run.sidebars()
                        .iter()
                        .map(|(_, s)| s.spaces.len())
                        .sum::<usize>(),
                    run.count(Kind::Passwords).done
                ));
                self.sfx(Sfx::Done);
            }
        }
        if self.flow.password_stage == PasswordStage::Opened
            && let Some(watch) = &mut self.watch
            && let Some(path) = watch.poll()
        {
            self.found_csv(path, cx);
            changed = true;
        }
        if self.csv_queued && self.run.as_ref().is_none_or(Run::is_done) {
            self.start_csv(cx);
            changed = true;
        }
        if self.csv_importing
            && let Some(importer) = self.importer.as_deref_mut()
        {
            let status = importer.status();
            if status.state != "running" {
                self.csv_importing = false;
                if status.state == "done"
                    && status.passwords_csv.is_some()
                    && status.error.is_empty()
                {
                    let added = status.passwords.map_or(0, |p| p.added);
                    self.passwords_done(added, cx);
                } else {
                    self.passwords_failed(&status.error);
                }
                changed = true;
            }
        }
        if self.flow.screen == Screen::Default
            && self.flow.default == DefaultStage::Opened
            && system::jaal_is_default()
        {
            self.flow.default = DefaultStage::Done;
            self.sfx(Sfx::Done);
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    // ---------------------------------------------------------------- passwords

    pub(crate) fn open_password_page(&mut self, cx: &mut Context<Self>) {
        let Some(browser) = self.flow.password_browser().map(|b| b.id.clone()) else {
            return;
        };
        if !background()
            && let Some((_, page)) = system::password_page(&browser)
        {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(page.to_string()));
        }
        if let Err(error) = system::open_password_page(&browser) {
            log(&format!(
                "ui: setup could not open {browser}'s passwords: {error}"
            ));
        }
        self.watch = system::downloads_dir().map(CsvWatch::new);
        log(&format!(
            "ui: setup watches {} for {browser}'s passwords",
            self.watch
                .as_ref()
                .map_or("nothing".into(), |w| w.dir().display().to_string())
        ));
        self.flow.password_stage = PasswordStage::Opened;
        self.sfx(Sfx::Select(true));
        cx.notify();
    }

    pub(crate) fn choose_csv(&mut self, cx: &mut Context<Self>) {
        if background() {
            return;
        }
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.found_csv(path, cx));
            }
        })
        .detach();
    }

    fn found_csv(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let rows = std::fs::read_to_string(&path)
            .map(|text| import::count_csv_rows(&text))
            .unwrap_or(0);
        log(&format!(
            "ui: setup found {} ({rows} passwords)",
            path.display()
        ));
        self.csv = Some((path, rows));
        self.csv_error = None;
        self.flow.password_stage = PasswordStage::Found;
        self.sfx(Sfx::Done);
        cx.notify();
    }

    pub(crate) fn import_csv(&mut self, cx: &mut Context<Self>) {
        if self.flow.password_stage != PasswordStage::Found || self.csv.is_none() {
            return;
        }
        self.csv_error = None;
        self.flow.password_stage = PasswordStage::Importing;
        if self.run.as_ref().is_some_and(|run| !run.is_done()) {
            self.csv_queued = true;
            log("ui: setup waits for the import before the password file");
        } else {
            self.start_csv(cx);
        }
        cx.notify();
    }

    fn start_csv(&mut self, cx: &mut Context<Self>) {
        self.csv_queued = false;
        let (Some((path, _)), Some(importer)) = (self.csv.as_ref(), self.importer.as_deref_mut())
        else {
            return;
        };
        match importer.passwords_csv(path) {
            Ok(()) => {
                self.csv_importing = true;
                log("ui: setup started importing the password file");
            }
            Err(error) => self.passwords_failed(&error),
        }
        cx.notify();
    }

    fn passwords_failed(&mut self, error: &str) {
        log(&format!(
            "ui: setup could not import the password file: {error}"
        ));
        self.flow.password_stage = PasswordStage::Found;
        self.csv_error = Some(
            match error {
                "bad_format" => "Choose a password CSV exported by your browser.",
                "too_big" | "too_many" => "This file has too many passwords to import at once.",
                _ => "jaal couldn't read the password file. Try again or choose another file.",
            }
            .into(),
        );
    }

    fn passwords_done(&mut self, added: i64, cx: &mut Context<Self>) {
        self.flow.passwords_in += added;
        self.flow.password_stage = PasswordStage::Done;
        self.csv_recycled = false;
        if self.flow.delete_csv
            && let Some((path, _)) = &self.csv
        {
            match system::recycle(path) {
                Ok(()) => {
                    self.csv_recycled = true;
                    log(&format!(
                        "ui: setup moved {} to the {}",
                        path.display(),
                        system::TRASH_NAME
                    ));
                }
                Err(error) => log(&format!(
                    "ui: setup could not delete the password file: {error}"
                )),
            }
        }
        log(&format!("ui: setup imported {added} passwords"));
        self.sfx(Sfx::Done);
        cx.notify();
    }

    pub(crate) fn password_continue(&mut self, cx: &mut Context<Self>) {
        if self.csv_importing {
            return;
        }
        self.csv_queued = false;
        self.csv_error = None;
        self.watch = None;
        self.csv = None;
        if self.flow.next_password_browser() {
            self.sfx(Sfx::Step(1));
            self.entered = Instant::now();
            cx.notify();
        } else {
            self.next(cx);
        }
    }

    pub(crate) fn toggle_delete_csv(&mut self, cx: &mut Context<Self>) {
        self.flow.delete_csv = !self.flow.delete_csv;
        self.sfx(Sfx::Select(self.flow.delete_csv));
        cx.notify();
    }

    pub(crate) fn csv(&self) -> Option<&(PathBuf, i64)> {
        self.csv.as_ref()
    }

    pub(crate) fn csv_recycled(&self) -> bool {
        self.csv_recycled
    }

    // ---------------------------------------------------------------- picks

    pub(crate) fn toggle_browser(&mut self, id: &str, cx: &mut Context<Self>) {
        let on = self.flow.toggle_browser(id);
        self.sfx(Sfx::Select(on));
        cx.notify();
    }

    pub(crate) fn toggle_profile(&mut self, browser: &str, dir: &str, cx: &mut Context<Self>) {
        let on = self.flow.toggle_profile(browser, dir);
        self.sfx(Sfx::Select(on));
        cx.notify();
    }

    pub(crate) fn toggle_item(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let on = self.flow.toggle_item(kind);
        self.sfx(Sfx::Select(on));
        cx.notify();
    }

    pub(crate) fn show_files(&mut self, cx: &mut Context<Self>) {
        self.flow.show_files = true;
        self.sfx(Sfx::Select(true));
        cx.notify();
    }

    pub(crate) fn choose(&mut self, cx: &mut Context<Self>) {
        self.go(Screen::Choose, cx);
    }

    pub(crate) fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        if self.flow.theme != theme {
            self.fade_from = Some((self.shown_palette(), Instant::now()));
            self.flow.theme = theme;
            self.sfx(Sfx::Select(true));
            log(&format!("ui: setup theme {theme:?}"));
            cx.notify();
        }
    }

    pub(crate) fn set_swatch(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.flow.swatch != index {
            self.fade_from = Some((self.shown_palette(), Instant::now()));
            self.flow.swatch = index;
            self.sfx(Sfx::Select(true));
            log(&format!("ui: setup color {}", steps::SWATCHES[index].name));
            cx.notify();
        }
    }

    pub(crate) fn set_engine(&mut self, engine: &'static str, cx: &mut Context<Self>) {
        if self.flow.engine != engine {
            self.flow.engine = engine;
            self.sfx(Sfx::Select(true));
            log(&format!("ui: setup search engine {engine}"));
            cx.notify();
        }
    }

    pub(crate) fn open_default_apps(&mut self, cx: &mut Context<Self>) {
        if let Err(error) = system::open_default_apps() {
            log(&format!(
                "ui: setup could not open default browser settings: {error}"
            ));
        }
        self.flow.default = DefaultStage::Opened;
        self.sfx(Sfx::Select(true));
        cx.notify();
    }

    pub(crate) fn default_later(&mut self, cx: &mut Context<Self>) {
        self.flow.default = DefaultStage::Later;
        self.next(cx);
    }

    pub(crate) fn set_tip(&mut self, tip: usize, cx: &mut Context<Self>) {
        self.flow.tip = tip.min(steps::TIPS - 1);
        self.sfx(Sfx::Select(true));
        cx.notify();
    }

    pub(crate) fn next_tip(&mut self, cx: &mut Context<Self>) {
        if self.flow.tip + 1 < steps::TIPS {
            self.flow.tip += 1;
            self.sfx(Sfx::Select(true));
            log(&format!("ui: setup tip {}", self.flow.tip + 1));
            cx.notify();
        } else {
            self.finish(false, cx);
        }
    }

    /// The search engine the import brought, once known.
    pub(crate) fn imported_engine(&self) -> Option<&'static str> {
        let name = self.run.as_ref().and_then(Run::search_engine);
        self.flow.imported_engine(name.as_deref())
    }

    // ---------------------------------------------------------------- the end

    fn closed_by_user(&mut self, cx: &mut Context<Self>) {
        if self.flow.ended {
            return;
        }
        log("ui: setup closed by the user");
        if self.flow.mode == Mode::FirstRun {
            self.flow.ended = true;
            self.sound.fade_music(0.5);
            self.sound.close_when_quiet();
            if let Some(on_close) = self.on_close.take() {
                cx.defer(on_close);
            }
        } else {
            self.finish(true, cx);
        }
    }

    /// The hand-off: the finish bells ring, the music fades, this window
    /// goes and the browser gets what was decided.
    pub(crate) fn finish(&mut self, skipped: bool, cx: &mut Context<Self>) {
        if self.flow.ended {
            return;
        }
        self.flow.ended = true;
        if skipped {
            self.flow.fresh_start = self.run.is_none();
        }
        self.sfx(Sfx::Finish);
        self.sound.fade_music(4.);
        self.sound.close_when_quiet();
        let profile_spaces = if self.flow.item(Kind::Spaces) && self.run.is_some() {
            self.flow
                .chosen()
                .iter()
                .filter(|browser| !browser.can("sidebar"))
                .filter_map(|browser| {
                    let profiles = self.flow.chosen_profiles(browser);
                    (profiles.len() > 1).then(|| {
                        profiles
                            .iter()
                            .skip(1)
                            .map(|p| p.name.clone())
                            .collect::<Vec<_>>()
                    })
                })
                .flatten()
                .collect()
        } else {
            Vec::new()
        };
        let outcome = Outcome {
            mode: self.flow.mode,
            first_look: (self.flow.mode != Mode::ImportOnly && !skipped)
                .then(|| self.flow.first_space_look()),
            profile_spaces,
            import: self.run.take().and_then(|run| {
                self.importer
                    .take()
                    .map(|importer| ImportJob { run, importer })
            }),
            passwords: self.flow.passwords_in,
            search_engine: (!skipped && self.flow.mode != Mode::ImportOnly)
                .then_some(self.flow.engine),
            skipped,
        };
        log(&format!(
            "ui: setup finished (skipped: {skipped}, look: {})",
            outcome
                .first_look
                .as_ref()
                .map_or("none".into(), |look| format!("hue {:.0}", look.hue()))
        ));
        if let Some(on_finish) = self.on_finish.take() {
            cx.defer(move |cx| on_finish(outcome, cx));
        }
        let window = self.window;
        cx.spawn(async move |_, cx| {
            // The window leaves after the bells start, as the design's
            // hand-off does.
            cx.background_executor()
                .timer(Duration::from_millis(230))
                .await;
            let _ = cx.update_window(window, |_, window, _| window.remove_window());
        })
        .detach();
        cx.notify();
    }
}

fn screen_index(screen: Screen) -> usize {
    use Screen::*;
    [
        Welcome, Import, Choose, Coming, Passwords, Look, Search, Default, Tour,
    ]
    .iter()
    .position(|s| *s == screen)
    .unwrap_or(0)
}

impl Focusable for Setup {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_with_thousands() {
        assert_eq!(fmt(17_618), "17,618");
        assert_eq!(fmt(508), "508");
        assert_eq!(fmt(1_000_000), "1,000,000");
    }

    #[test]
    fn lists_end_with_and() {
        let words = |list: &[&str]| list.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        assert_eq!(and_list(&words(&["66 tabs"])), "66 tabs");
        assert_eq!(
            and_list(&words(&["66 tabs", "508 bookmarks", "6 spaces"])),
            "66 tabs, 508 bookmarks and 6 spaces"
        );
    }

    #[test]
    fn a_skipped_setup_just_says_ready() {
        let outcome = Outcome {
            mode: Mode::FirstRun,
            first_look: None,
            profile_spaces: Vec::new(),
            import: None,
            passwords: 0,
            search_engine: None,
            skipped: true,
        };
        assert_eq!(outcome.toast(), "jaal is ready");
    }
}
