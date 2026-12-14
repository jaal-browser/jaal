//! The icon set from docs/design/jaal.html: 16 px outlines, one stroke
//! weight. GPUI draws an SVG as a mask in the element's text color, so every
//! icon takes the color of the text beside it.

use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

pub const BACK: &str = "icons/back.svg";
pub const FORWARD: &str = "icons/forward.svg";
pub const RELOAD: &str = "icons/reload.svg";
pub const PLUS: &str = "icons/plus.svg";
pub const CLOSE: &str = "icons/close.svg";
pub const SEARCH: &str = "icons/search.svg";
pub const PRINT: &str = "icons/print.svg";
pub const CODE: &str = "icons/code.svg";
pub const ACTIVITY: &str = "icons/activity.svg";
pub const CRASH: &str = "icons/crash.svg";
pub const SITE: &str = "icons/site.svg";
pub const SPACE: &str = "icons/space.svg";
pub const LINK: &str = "icons/link.svg";
pub const LOCK: &str = "icons/lock.svg";
pub const PIN: &str = "icons/pin.svg";
pub const EXTENSION: &str = "icons/extension.svg";
pub const FOLDER: &str = "icons/folder.svg";
pub const SPACES: &str = "icons/spaces.svg";
pub const CHEVRON: &str = "icons/chevron.svg";
pub const CHEVRON_DOWN: &str = "icons/chevron-down.svg";
pub const CHECK: &str = "icons/check.svg";
pub const UP: &str = "icons/up.svg";
pub const SIDEBAR: &str = "icons/sidebar.svg";
pub const DOWNLOAD: &str = "icons/download.svg";
pub const FILE: &str = "icons/file.svg";
pub const DOCUMENT: &str = "icons/document.svg";
pub const ARCHIVE: &str = "icons/archive.svg";
pub const CALENDAR: &str = "icons/calendar.svg";
pub const IMAGE: &str = "icons/image.svg";
pub const VIDEO: &str = "icons/video.svg";
pub const AUDIO: &str = "icons/audio.svg";
pub const APP: &str = "icons/app.svg";
pub const DOWN: &str = "icons/down.svg";
pub const STAR: &str = "icons/space-star.svg";
pub const SPARKLE: &str = "icons/sparkle.svg";
/// An MCP server: a plug. Settings › AI › Tools.
pub const PLUG: &str = "icons/plug.svg";
/// A skill, as the composer's `/` drawer draws one.
pub const CUBE: &str = "icons/cube.svg";
/// Another app's agent, such as Claude Code, connected to jaal.
pub const AGENT: &str = "icons/agent.svg";
/// A promise about secrets.
pub const SHIELD: &str = "icons/shield.svg";
pub const CLIPBOARD: &str = "icons/clipboard.svg";
/// Clean up's mark: a short broom, as on the landing page. Lucide's
/// "brush-cleaning" (ISC).
pub const BROOM: &str = "icons/broom.svg";
pub const UNDO: &str = "icons/undo.svg";
pub const LIST: &str = "icons/list.svg";
pub const EYE: &str = "icons/eye.svg";
pub const ARROW: &str = "icons/arrow.svg";
/// The AI mark from the landing page: a spool with its thread running off.
pub const SPOOL: &str = "icons/spool.svg";
pub const THREAD_CURVE: &str = "icons/thread-curve.svg";
pub const TAB_PAGE: &str = "icons/tab-page.svg";
/// Three quarters of a ring; turned by the caller while something works.
pub const SPINNER: &str = "icons/spinner.svg";
pub const SUN: &str = "icons/space-sun.svg";
pub const MOON: &str = "icons/space-moon.svg";
pub const MINUS: &str = "icons/minus.svg";
pub const HARMONY: &str = "icons/harmony.svg";
pub const TRASH: &str = "icons/trash.svg";
pub const LIBRARY: &str = "icons/library.svg";
pub const PLAY: &str = "icons/play.svg";
pub const SOUND: &str = "icons/sound.svg";
pub const MUTE: &str = "icons/mute.svg";
pub const CLOCK: &str = "icons/clock.svg";
pub const BOOKMARK: &str = "icons/bookmark.svg";
pub const OPEN: &str = "icons/open.svg";
pub const RESTORE: &str = "icons/restore.svg";
pub const PAUSE: &str = "icons/pause.svg";
pub const NEXT: &str = "icons/next.svg";
pub const AT: &str = "icons/at.svg";
pub const STOP: &str = "icons/stop.svg";
pub const SEND: &str = "icons/send.svg";
/// Send into the turn that is running (Codex takes it at once).
pub const STEER: &str = "icons/steer.svg";
/// Send after the turn that is running (Claude waits).
pub const QUEUE: &str = "icons/queue.svg";
pub const EDIT: &str = "icons/edit.svg";
pub const SKILL: &str = "icons/skill.svg";
/// Codex's fast tier.
pub const BOLT: &str = "icons/bolt.svg";
pub const SETTINGS: &str = "icons/settings.svg";
pub const REWIND: &str = "icons/rewind.svg";
pub const MORE: &str = "icons/more.svg";
pub const EYE_OFF: &str = "icons/eye-off.svg";
pub const RECENT: &str = "icons/recent.svg";
pub const EXPAND: &str = "icons/expand.svg";
pub const GRIP: &str = "icons/grip.svg";
pub const WINDOW_MINIMIZE: &str = "icons/window-minimize.svg";
pub const WINDOW_MAXIMIZE: &str = "icons/window-maximize.svg";
pub const WINDOW_RESTORE: &str = "icons/window-restore.svg";
pub const WINDOW_CLOSE: &str = "icons/window-close.svg";
pub const THREAD: &str = "icons/thread.svg";

/// The design's space icons, by the names sidebar::SPACE_ICONS uses.
pub fn space_icon(name: &str) -> &'static str {
    match name {
        "code" => "icons/space-code.svg",
        "book" => "icons/space-book.svg",
        "home" => "icons/space-home.svg",
        "star" => STAR,
        "heart" => "icons/space-heart.svg",
        "music" => "icons/space-music.svg",
        "bag" => "icons/space-bag.svg",
        "plane" => "icons/space-plane.svg",
        "leaf" => "icons/space-leaf.svg",
        "briefcase" => "icons/space-briefcase.svg",
        "flask" => "icons/space-flask.svg",
        "moon" => "icons/space-moon.svg",
        "globe" => "icons/space-globe.svg",
        "camera" => "icons/space-camera.svg",
        "game" => "icons/space-game.svg",
        "coffee" => "icons/space-coffee.svg",
        "mail" => "icons/space-mail.svg",
        "calendar" => "icons/space-calendar.svg",
        "chart" => "icons/space-chart.svg",
        "cloud" => "icons/space-cloud.svg",
        "bolt" => "icons/space-bolt.svg",
        "sun" => "icons/space-sun.svg",
        "mountain" => "icons/space-mountain.svg",
        "palette" => "icons/space-palette.svg",
        "pen" => "icons/space-pen.svg",
        "film" => "icons/space-film.svg",
        "cart" => "icons/space-cart.svg",
        "school" => "icons/space-school.svg",
        "dumbbell" => "icons/space-dumbbell.svg",
        "paw" => "icons/space-paw.svg",
        "rocket" => "icons/space-rocket.svg",
        "gift" => "icons/space-gift.svg",
        "people" => "icons/space-people.svg",
        "terminal" => "icons/space-terminal.svg",
        "map" => "icons/space-map.svg",
        "fire" => "icons/space-fire.svg",
        _ => SPACE,
    }
}

/// The drawing inside each icon's `<svg>`, in a 16 by 16 box. The window
/// buttons use the design's 10 by 10 glyphs with a 1 px stroke.
#[expect(clippy::too_many_lines, reason = "predates the slop gates")]
fn body(path: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let outline = |drawing| Some(("0 0 16 16", "1.4", drawing));
    let caption = |drawing| Some(("0 0 10 10", "1", drawing));
    match path {
        BACK => outline(r#"<path d="M9.5 3.5 5 8l4.5 4.5"/>"#),
        FORWARD => outline(r#"<path d="M6.5 3.5 11 8l-4.5 4.5"/>"#),
        RELOAD => {
            outline(r#"<path d="M12.5 8a4.5 4.5 0 1 1-1.4-3.25"/><path d="M12.7 2.8v2.7H10"/>"#)
        }
        PLUS => outline(r#"<path d="M8 3.5v9M3.5 8h9"/>"#),
        THREAD => outline(
            r#"<path d="M3 4.2c0-.9.7-1.6 1.6-1.6h6.8c.9 0 1.6.7 1.6 1.6v5c0 .9-.7 1.6-1.6 1.6H7.2L4.4 13v-2.2h0c-.8 0-1.4-.7-1.4-1.6z"/><path d="M5.8 6.2h4.4M5.8 8.2h2.6"/>"#,
        ),
        HAND => outline(
            r#"<path d="M5 8.2V4.4a1 1 0 0 1 2 0v3M7 7.2V3.2a1 1 0 0 1 2 0v4M9 7.4V4a1 1 0 0 1 2 0v4.4M11 8V5.8a1 1 0 0 1 2 0v3.6c0 2.6-1.6 4.4-4.2 4.4-2 0-3-.9-3.9-2.5L3.2 8.5a1 1 0 0 1 1.7-1z"/>"#,
        ),
        POINTER => outline(r##"<path fill="#000" d="M3 2.5 13.2 7.2 8.6 8.7 6.7 13.4z"/>"##),
        MINUS => outline(r#"<path d="M3.5 8h9"/>"#),
        PRINT => outline(
            r#"<path d="M4.8 6V2.8h6.4V6"/><path d="M4.8 11.2H3.2a.9.9 0 0 1-.9-.9V6.9a.9.9 0 0 1 .9-.9h9.6a.9.9 0 0 1 .9.9v3.4a.9.9 0 0 1-.9.9h-1.6"/><path d="M4.8 9.2h6.4v4H4.8z"/>"#,
        ),
        CODE => outline(r#"<path d="M5.5 4.5 2 8l3.5 3.5M10.5 4.5 14 8l-3.5 3.5M9 3 7 13"/>"#),
        ACTIVITY => outline(r#"<path d="M2 8.5h2.6l1.6-4 2.8 8 1.6-4H14"/>"#),
        CRASH => outline(
            r#"<circle cx="8" cy="8" r="5.5"/><path d="M5.8 6.2l1.4 1.4m0-1.4L5.8 7.6M8.8 6.2l1.4 1.4m0-1.4L8.8 7.6M5.8 11c1.3-1 3.1-1 4.4 0"/>"#,
        ),
        PLAY => outline(
            r##"<path fill="#000" d="M5.2 3.6c0-.5.5-.8 1-.5l6.2 4.3c.4.3.4.9 0 1.2l-6.2 4.3c-.5.3-1 0-1-.5z"/>"##,
        ),
        CLOCK => outline(r#"<circle cx="8" cy="8" r="5.5"/><path d="M8 5v3.2l2 1.3"/>"#),
        BOOKMARK => outline(r#"<path d="M4.5 2.8h7v10.4L8 10.8l-3.5 2.4z"/>"#),
        SOUND => outline(
            r#"<path d="M2.8 6.2h2.4L8.5 3.5v9L5.2 9.8H2.8z"/><path d="M10.6 5.6a3.4 3.4 0 0 1 0 4.8M12.4 4a5.6 5.6 0 0 1 0 8"/>"#,
        ),
        MUTE => outline(
            r#"<path d="M2.8 6.2h2.4L8.5 3.5v9L5.2 9.8H2.8z"/><path d="m10.6 6.3 3.4 3.4m0-3.4-3.4 3.4"/>"#,
        ),
        AT => outline(
            r#"<circle cx="8" cy="8" r="2.4"/><path d="M10.4 5.6v3.2c0 1 .7 1.7 1.6 1.7 1 0 1.5-1 1.5-2.5a5.5 5.5 0 1 0-2.4 4.5"/>"#,
        ),
        STOP => outline(r##"<rect x="4.5" y="4.5" width="7" height="7" rx="1.4" fill="#000"/>"##),
        SEND => outline(r#"<path d="M8 12.5v-9M4 7.5l4-4 4 4"/>"#),
        STEER => outline(r#"<path d="M4 3.4v4.2a2.2 2.2 0 0 0 2.2 2.2h6.4M9.6 6.8l3 3-3 3"/>"#),
        QUEUE => outline(r#"<path d="M2.8 4.4h7M2.8 8h7M2.8 11.6h4.4M12 9.6v4.4M9.8 11.8h4.4"/>"#),
        EDIT => outline(r#"<path d="M10.2 3.2a1.4 1.4 0 0 1 2 2L6 11.4l-2.8.8.8-2.8z"/>"#),
        BOLT => outline(r#"<path d="M8.8 2.4 4 9h3.6l-.6 4.6L12 7H8.4z"/>"#),
        SKILL => outline(r#"<path d="M8 2.2 13 5v6L8 13.8 3 11V5zM3 5l5 2.8L13 5M8 7.8v6"/>"#),
        SETTINGS => outline(
            r#"<circle cx="8" cy="8" r="2"/><path d="M8 2.4v1.4M8 12.2v1.4M13.6 8h-1.4M3.8 8H2.4M12 4l-1 1M5 11l-1 1M12 12l-1-1M5 5 4 4"/>"#,
        ),
        PAUSE => outline(r#"<path d="M5.6 3.8v8.4M10.4 3.8v8.4"/>"#),
        REWIND => {
            outline(r#"<path d="M2.8 8a5.2 5.2 0 1 0 1.6-3.8M2.6 2.8v2.6h2.6M8 5.2V8l2 1.2"/>"#)
        }
        MORE => outline(
            r#"<circle cx="3.8" cy="8" r=".7"/><circle cx="8" cy="8" r=".7"/><circle cx="12.2" cy="8" r=".7"/>"#,
        ),
        EYE_OFF => outline(
            r#"<path d="M6.4 4c.5-.1 1-.2 1.6-.2 4 0 6.2 4.2 6.2 4.2s-.6 1.2-1.8 2.4M9.6 11.9c-.5.2-1 .3-1.6.3C4 12.2 1.8 8 1.8 8s.8-1.5 2.4-2.8M2.6 2.6l10.8 10.8"/>"#,
        ),
        RECENT => outline(r#"<path d="M3 4.5h10M3 8h10M3 11.5h6"/>"#),
        EXPAND => outline(r#"<path d="M9.5 2.5h4v4M13.5 2.5 9 7M6.5 13.5h-4v-4M2.5 13.5 7 9"/>"#),
        GRIP => outline(
            r#"<circle cx="6" cy="4" r=".6"/><circle cx="10" cy="4" r=".6"/><circle cx="6" cy="8" r=".6"/><circle cx="10" cy="8" r=".6"/><circle cx="6" cy="12" r=".6"/><circle cx="10" cy="12" r=".6"/>"#,
        ),
        NEXT => outline(
            r##"<path d="M11.8 3.8v8.4"/><path fill="#000" d="M3.8 4.4c0-.4.4-.6.7-.4l5.4 3.6c.3.2.3.6 0 .8l-5.4 3.6c-.3.2-.7 0-.7-.4z"/>"##,
        ),
        PLUG => {
            outline(r#"<path d="M6 2.5v3M10 2.5v3M4.5 5.5h7v2.2a3.5 3.5 0 0 1-7 0zM8 11.2v2.3"/>"#)
        }
        CUBE => outline(r#"<path d="M8 2.2 13 5v6L8 13.8 3 11V5zM3 5l5 2.8L13 5M8 7.8v6"/>"#),
        AGENT => outline(
            r#"<rect x="3" y="4.6" width="10" height="8" rx="2.2"/><path d="M8 2.4v2.2M6 8.2v.6M10 8.2v.6"/>"#,
        ),
        SHIELD => outline(
            r#"<path d="M8 2.5 3.6 4.2v3.5c0 2.9 1.8 4.8 4.4 5.8 2.6-1 4.4-2.9 4.4-5.8V4.2z"/>"#,
        ),
        CLIPBOARD => outline(
            r#"<rect x="3.5" y="3.5" width="9" height="10" rx="1.6"/><path d="M6 3.5V3c0-.6.4-1 1-1h2c.6 0 1 .4 1 1v.5M6 7.5h4M6 10h2.5"/>"#,
        ),
        SPARKLE => outline(
            r#"<path d="M6.5 3.5 7.6 6.4l2.9 1.1-2.9 1.1-1.1 2.9-1.1-2.9-2.9-1.1 2.9-1.1zM11.5 9.5l.6 1.4 1.4.6-1.4.6-.6 1.4-.6-1.4-1.4-.6 1.4-.6z"/>"#,
        ),
        BROOM => Some((
            "0 0 24 24",
            "2.1",
            r#"<path d="m16 22-1-4M19 13.99a1 1 0 0 0 1-1V12a2 2 0 0 0-2-2h-3a1 1 0 0 1-1-1V4a2 2 0 0 0-4 0v5a1 1 0 0 1-1 1H6a2 2 0 0 0-2 2v.99a1 1 0 0 0 1 1M5 14h14l1.973 6.767A1 1 0 0 1 20 22H4a1 1 0 0 1-.973-1.233zM8 22l1-4"/>"#,
        )),
        UNDO => outline(r#"<path d="M5.5 3.5 2.5 6.5l3 3M2.5 6.5h7a3.5 3.5 0 0 1 0 7H7"/>"#),
        LIST => outline(r#"<path d="M6 4.5h7M6 8h7M6 11.5h7M3 4.5h.01M3 8h.01M3 11.5h.01"/>"#),
        EYE => outline(
            r#"<path d="M1.8 8s2.3-4.5 6.2-4.5S14.2 8 14.2 8s-2.3 4.5-6.2 4.5S1.8 8 1.8 8z"/><circle cx="8" cy="8" r="1.9"/>"#,
        ),
        ARROW => outline(r#"<path d="M3 8h10M9 4l4 4-4 4"/>"#),
        TAB_PAGE => {
            outline(r#"<rect x="1.5" y="2.5" width="13" height="11" rx="2.5"/><path d="M2 6h12"/>"#)
        }
        THREAD_CURVE => Some((
            "0 0 112 48",
            "1.5",
            r#"<path d="M2 32C21 32 27 8 43 8S63 40 78 40S94 18 110 18"/><path opacity=".8" d="M2 32C24 32 26 11 43 11S62 37 78 37S96 18 110 18"/><path opacity=".6" d="M2 32C27 32 28 14 43 14S60 34 78 34S98 18 110 18"/><path opacity=".42" d="M2 32C32 32 31 17 43 17S59 31 78 31S99 18 110 18"/>"#,
        )),
        SPOOL => Some((
            "0 0 24 24",
            "2",
            r##"<rect fill="#000" fill-opacity=".4" stroke="none" x="6.7" y="6" width="8.6" height="12"/><rect fill="#000" stroke="none" x="4.3" y="2.6" width="13.4" height="4.2" rx="1.7"/><rect fill="#000" stroke="none" x="4.3" y="17.2" width="13.4" height="4.2" rx="1.7"/><path stroke-linecap="butt" d="M6.7 10.6l8.6-2M6.7 14.8l8.6-2"/><path stroke-width="1.9" d="M15.3 13c3.6 0 5.9 1.6 5.9 4.1 0 1.8-1.2 3-2.9 3.3"/>"##,
        )),
        SPINNER => outline(r#"<path d="M8 2.5a5.5 5.5 0 1 1-5.5 5.5"/>"#),
        HARMONY => outline(
            r#"<circle cx="8" cy="4.8" r="2"/><circle cx="4.6" cy="10.8" r="2"/><circle cx="11.4" cy="10.8" r="2"/>"#,
        ),
        TRASH => outline(
            r#"<path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5M7 7v3.5M9 7v3.5"/>"#,
        ),
        LIBRARY => outline(r#"<path d="M3 3v10M6 3v10M9 3.4l3.6 9.3"/>"#),
        UP => outline(r#"<path d="M4.5 9.8 8 6.3l3.5 3.5"/>"#),
        DOWNLOAD => outline(r#"<path d="M8 3v7m0 0L5.2 7.3M8 10l2.8-2.7M3.5 12.5h9"/>"#),
        FILE => outline(r#"<path d="M4.5 2.5H9l3 3v8H4.5zM9 2.5v3h3"/>"#),
        DOCUMENT => outline(r#"<path d="M4.5 2.5H9l3 3v8H4.5zM9 2.5v3h3M6.5 8.5h3M6.5 10.8h3"/>"#),
        ARCHIVE => outline(r#"<path d="M8 2.5 13 5v6l-5 2.5L3 11V5zM3 5l5 2.5L13 5M8 7.5v6"/>"#),
        CALENDAR => outline(
            r#"<rect x="2.5" y="3.5" width="11" height="10" rx="2"/><path d="M2.5 6.8h11M5.5 2v3M10.5 2v3"/>"#,
        ),
        IMAGE => outline(
            r#"<rect x="2.5" y="3" width="11" height="10" rx="2"/><circle cx="6" cy="6.5" r="1.1"/><path d="m2.8 11.4 3.4-3.1 2.6 2.3 1.8-1.5 2.7 2.4"/>"#,
        ),
        VIDEO => outline(
            r#"<rect x="2.5" y="3.5" width="11" height="9" rx="2"/><path d="m7 6.2 3 1.8-3 1.8z"/>"#,
        ),
        AUDIO => outline(
            r#"<path d="M6 11.5V4l6-1.5V10"/><circle cx="4.6" cy="11.6" r="1.4"/><circle cx="10.6" cy="10.1" r="1.4"/>"#,
        ),
        APP => outline(
            r#"<rect x="2.5" y="3" width="11" height="10" rx="2"/><path d="M2.5 6h11M4.6 4.5h.1M6.4 4.5h.1"/>"#,
        ),
        SIDEBAR => {
            outline(r#"<rect x="2" y="3" width="12" height="10" rx="2.5"/><path d="M6.2 3v10"/>"#)
        }
        DOWN => outline(r#"<path d="M4.5 6.2 8 9.7l3.5-3.5"/>"#),
        CLOSE => outline(r#"<path d="m4.8 4.8 6.4 6.4m0-6.4-6.4 6.4"/>"#),
        SEARCH => outline(r#"<circle cx="7" cy="7" r="4.2"/><path d="m10.2 10.2 3 3"/>"#),
        SITE => outline(
            r#"<path d="M3 5.5h4.5m3.5 0h2M3 10.5h2m3.5 0H13"/><circle cx="9.3" cy="5.5" r="1.6"/><circle cx="6.7" cy="10.5" r="1.6"/>"#,
        ),
        SPACE => outline(r#"<path d="m6 4.5-3.5 3.5L6 11.5M10 4.5 13.5 8 10 11.5"/>"#),
        LINK => outline(
            r#"<path d="M7 9a2.5 2.5 0 0 0 3.5 0l2-2A2.5 2.5 0 0 0 9 3.5l-.8.8"/><path d="M9 7a2.5 2.5 0 0 0-3.5 0l-2 2A2.5 2.5 0 0 0 7 12.5l.8-.8"/>"#,
        ),
        LOCK => outline(
            r#"<rect x="3.5" y="7" width="9" height="6.5" rx="1.5"/><path d="M5.5 7V5.2a2.5 2.5 0 0 1 5 0V7"/>"#,
        ),
        PIN => outline(r#"<path d="M6 2.5h4M7 2.5v4L4.5 9h7L9 6.5v-4M8 9v4.5"/>"#),
        EXTENSION => outline(
            r#"<path d="M3.5 5.5h2.2a1.6 1.6 0 1 1 3.1 0h2.7v2.7a1.6 1.6 0 1 1 0 3.1v2.2h-8z"/>"#,
        ),
        FOLDER => outline(
            r#"<path d="M2.5 5A1.5 1.5 0 0 1 4 3.5h2.3L7.7 5H12a1.5 1.5 0 0 1 1.5 1.5V11a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 11z"/>"#,
        ),
        SPACES => {
            outline(r#"<path d="m8 2.8 5.3 2.9L8 8.6 2.7 5.7z"/><path d="m2.7 9 5.3 2.9L13.3 9"/>"#)
        }
        CHEVRON => outline(r#"<path d="m6 4 4 4-4 4"/>"#),
        OPEN => outline(
            r#"<path d="M9.5 2.5h4v4M13.5 2.5 8 8M11.5 9.5v2.5a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 12V6A1.5 1.5 0 0 1 4 4.5h2.5"/>"#,
        ),
        RESTORE => outline(r#"<path d="M3 3v3.5h3.5"/><path d="M3.4 6.5A5 5 0 1 1 3.6 10"/>"#),
        CHEVRON_DOWN => outline(r#"<path d="m4 6 4 4 4-4"/>"#),
        CHECK => outline(r#"<path d="m3.5 8.5 3 3 6-7"/>"#),
        "icons/space-code.svg" => {
            outline(r#"<path d="m6 4.5-3.5 3.5L6 11.5M10 4.5 13.5 8 10 11.5"/>"#)
        }
        "icons/space-book.svg" => outline(
            r#"<path d="M8 4.5C6.8 3.6 5 3.3 2.5 3.5V12c2.5-.2 4.3.1 5.5 1 1.2-.9 3-1.2 5.5-1V3.5C11 3.3 9.2 3.6 8 4.5zM8 4.5V13"/>"#,
        ),
        "icons/space-home.svg" => outline(r#"<path d="M2.5 7.5 8 3l5.5 4.5M4 6.5V13h8V6.5"/>"#),
        STAR => outline(
            r#"<path d="m8 2.5 1.7 3.5 3.8.5-2.8 2.7.7 3.8L8 11.2 4.6 13l.7-3.8-2.8-2.7 3.8-.5z"/>"#,
        ),
        "icons/space-heart.svg" => outline(
            r#"<path d="M8 13S2.5 9.8 2.5 6.3A2.8 2.8 0 0 1 8 5a2.8 2.8 0 0 1 5.5 1.3C13.5 9.8 8 13 8 13z"/>"#,
        ),
        "icons/space-globe.svg" => outline(
            r#"<circle cx="8" cy="8" r="5.5"/><path d="M2.5 8h11M8 2.5c1.8 1.6 2.6 3.4 2.6 5.5S9.8 11.9 8 13.5M8 2.5C6.2 4.1 5.4 5.9 5.4 8s.8 3.9 2.6 5.5"/>"#,
        ),
        "icons/space-camera.svg" => outline(
            r#"<rect x="2.5" y="4.5" width="11" height="8" rx="1.5"/><circle cx="8" cy="8.5" r="2.2"/><path d="M6 4.5 6.8 3h2.4l.8 1.5"/>"#,
        ),
        "icons/space-game.svg" => outline(
            r#"<rect x="2" y="5" width="12" height="7" rx="3"/><path d="M5 7.5v2M4 8.5h2M10.5 7.6v.1M11.7 9.2v.1"/>"#,
        ),
        "icons/space-coffee.svg" => outline(
            r#"<path d="M3.5 6h7.5v3.5a3 3 0 0 1-3 3h-1.5a3 3 0 0 1-3-3z"/><path d="M11 7h1a1.5 1.5 0 0 1 0 3h-1M5.5 2.5v1.5M8 2.5v1.5"/>"#,
        ),
        "icons/space-mail.svg" => outline(
            r#"<rect x="2.5" y="4" width="11" height="8.5" rx="1.5"/><path d="m3 5 5 4 5-4"/>"#,
        ),
        "icons/space-calendar.svg" => outline(
            r#"<rect x="2.5" y="3.5" width="11" height="10" rx="1.5"/><path d="M2.5 6.5h11M5.5 2v3M10.5 2v3"/>"#,
        ),
        "icons/space-chart.svg" => {
            outline(r#"<path d="M3 13V3M3 13h10M6 11V8M9 11V5.5M12 11V7"/>"#)
        }
        "icons/space-cloud.svg" => {
            outline(r#"<path d="M5 12.5a3 3 0 0 1-.4-6A4 4 0 0 1 12 6.8a2.9 2.9 0 0 1-.5 5.7z"/>"#)
        }
        "icons/space-bolt.svg" => outline(r#"<path d="M9 2 4 9h3.5L7 14l5-7H8.5z"/>"#),
        "icons/space-sun.svg" => outline(
            r#"<circle cx="8" cy="8" r="2.8"/><path d="M8 1.8v1.4M8 12.8v1.4M1.8 8h1.4M12.8 8h1.4M3.6 3.6l1 1M11.4 11.4l1 1M3.6 12.4l1-1M11.4 4.6l1-1"/>"#,
        ),
        "icons/space-mountain.svg" => outline(r#"<path d="m1.5 13 4.5-7 3 4.5 1.5-2 3.5 4.5z"/>"#),
        "icons/space-palette.svg" => outline(
            r#"<path d="M8 2.5a5.5 5.5 0 1 0 0 11c.9 0 1.2-.7.9-1.4-.4-.8.1-1.6 1-1.6H11a2.5 2.5 0 0 0 2.5-2.5C13.5 4.9 11 2.5 8 2.5z"/><path d="M5.3 7v.1M7.8 5v.1M10.5 6.3v.1"/>"#,
        ),
        "icons/space-pen.svg" => outline(r#"<path d="M10.5 2.5 13.5 5.5 6 13H3v-3z"/>"#),
        "icons/space-film.svg" => outline(
            r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5"/><path d="M5 3v10M11 3v10M2.5 6h2.5M2.5 10h2.5M11 6h2.5M11 10h2.5"/>"#,
        ),
        "icons/space-cart.svg" => outline(
            r#"<path d="M2 3h1.8l1.4 7h7l1.3-5H4.4"/><circle cx="6" cy="12.5" r=".9"/><circle cx="11.2" cy="12.5" r=".9"/>"#,
        ),
        "icons/space-school.svg" => outline(
            r#"<path d="M1.5 6.5 8 3.5l6.5 3L8 9.5z"/><path d="M4.5 8v3c1 .9 2.2 1.4 3.5 1.4s2.5-.5 3.5-1.4V8M14.5 6.5V10"/>"#,
        ),
        "icons/space-dumbbell.svg" => {
            outline(r#"<path d="M2 6.5v3M4 5v6M12 5v6M14 6.5v3M4 8h8"/>"#)
        }
        "icons/space-paw.svg" => outline(
            r#"<circle cx="5" cy="6" r="1.1"/><circle cx="8" cy="4.5" r="1.1"/><circle cx="11" cy="6" r="1.1"/><path d="M8 8c-2 0-3.5 2-3.5 3.3 0 1 .8 1.5 1.8 1.3l1.7-.3 1.7.3c1 .2 1.8-.3 1.8-1.3C11.5 10 10 8 8 8z"/>"#,
        ),
        "icons/space-rocket.svg" => outline(
            r#"<path d="M8 2c2.5 1.5 3.5 4 3 7.5L9.5 11h-3L5 9.5C4.5 6 5.5 3.5 8 2z"/><circle cx="8" cy="6.5" r="1.2"/><path d="M6.5 11 5.5 13.5M9.5 11l1 2.5"/>"#,
        ),
        "icons/space-gift.svg" => outline(
            r#"<rect x="2.5" y="6" width="11" height="3" rx=".8"/><path d="M3.5 9v4.5h9V9M8 6v7.5M8 6C6 6 4.8 5 5.4 3.8S7.5 3.8 8 6zm0 0c2 0 3.2-1 2.6-2.2S8.5 3.8 8 6z"/>"#,
        ),
        "icons/space-people.svg" => outline(
            r#"<circle cx="6" cy="6" r="2"/><path d="M2.5 13c.3-2 1.7-3 3.5-3s3.2 1 3.5 3"/><circle cx="11" cy="6.5" r="1.6"/><path d="M10.5 10c1.7 0 2.7.9 3 2.5"/>"#,
        ),
        "icons/space-terminal.svg" => outline(
            r#"<rect x="2" y="3" width="12" height="10" rx="1.5"/><path d="m4.5 6.5 2 1.5-2 1.5M8 10h3.5"/>"#,
        ),
        "icons/space-map.svg" => outline(
            r#"<path d="m2.5 4 3.5-1.5 4 1.5 3.5-1.5v9.5L10 13.5 6 12 2.5 13.5z"/><path d="M6 2.5V12M10 4v9.5"/>"#,
        ),
        "icons/space-fire.svg" => outline(
            r#"<path d="M8 13.5c2.5 0 4-1.7 4-4 0-2.5-2-4-2.5-6.5C8 4.5 7.5 6 7.5 7c-1-.5-1.5-1.5-1.5-2.5C4.8 5.8 4 7.5 4 9.5c0 2.3 1.5 4 4 4z"/>"#,
        ),
        "icons/space-music.svg" => outline(
            r#"<path d="M6 11.5V4l6.5-1.5V10"/><circle cx="4.5" cy="11.5" r="1.5"/><circle cx="11" cy="10" r="1.5"/>"#,
        ),
        "icons/space-bag.svg" => {
            outline(r#"<path d="M3.5 5.5h9l-.7 7.5H4.2zM6 5.5v-1a2 2 0 0 1 4 0v1"/>"#)
        }
        "icons/space-plane.svg" => {
            outline(r#"<path d="M13.5 2.5 2.5 7l4.2 1.8L8.5 13zM6.7 8.8l6.8-6.3"/>"#)
        }
        "icons/space-leaf.svg" => {
            outline(r#"<path d="M3.5 12.5c0-6 3.5-9 9-9 0 5.5-3 9-9 9zM3.5 12.5l5-5"/>"#)
        }
        "icons/space-briefcase.svg" => outline(
            r#"<rect x="2.5" y="5.5" width="11" height="7.5" rx="1.5"/><path d="M6 5.5V4.3a.8.8 0 0 1 .8-.8h2.4a.8.8 0 0 1 .8.8v1.2M2.5 9h11"/>"#,
        ),
        "icons/space-flask.svg" => outline(
            r#"<path d="M6.5 2.5h3M7 2.5v4L3.6 12a1 1 0 0 0 .9 1.5h7a1 1 0 0 0 .9-1.5L9 6.5v-4"/>"#,
        ),
        "icons/space-moon.svg" => outline(r#"<path d="M12.5 9.5a5 5 0 0 1-6-6 5 5 0 1 0 6 6z"/>"#),
        // Setup's icons (onboarding/), the design's 16 px drawings.
        "setup/tabs.svg" => {
            outline(r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5"/><path d="M6 3v10"/>"#)
        }
        "setup/planet.svg" => outline(
            r#"<circle cx="8" cy="8" r="3.6"/><path d="M2.2 10.3c.7 1.3 5.3.4 8.6-2s4.6-4.3 3.6-5"/>"#,
        ),
        "setup/bookmark.svg" => body(BOOKMARK),
        "setup/clock.svg" => body(CLOCK),
        "setup/puzzle.svg" => outline(
            r#"<path d="M3 5.5h2.6a1.4 1.4 0 0 1 2.8 0H11v2.6a1.4 1.4 0 0 1 0 2.8v2.6H3z"/>"#,
        ),
        "setup/key.svg" => {
            outline(r#"<circle cx="5.5" cy="10.5" r="2.5"/><path d="M7.3 8.7 13 3M11 5l1.6 1.6"/>"#)
        }
        "setup/lock.svg" => outline(
            r#"<rect x="3.5" y="7" width="9" height="6.5" rx="1.5"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2"/>"#,
        ),
        "setup/cookie.svg" => outline(
            r#"<circle cx="8" cy="8" r="5.5"/><circle cx="6" cy="6.5" r=".6"/><circle cx="9.8" cy="9.6" r=".6"/><circle cx="6.6" cy="10.2" r=".6"/>"#,
        ),
        "setup/check.svg" => Some(("0 0 16 16", "2.2", r#"<path d="M3.5 8.5l3 3 6-7"/>"#)),
        "setup/chevron.svg" => body(CHEVRON),
        "setup/inbox.svg" => Some((
            "0 0 16 16",
            "1.3",
            r#"<path d="M2.5 9.5l1.6-5.2A1.2 1.2 0 0 1 5.3 3.5h5.4a1.2 1.2 0 0 1 1.2.8l1.6 5.2v3a1 1 0 0 1-1 1h-9a1 1 0 0 1-1-1z"/><path d="M2.5 9.5h3l1 1.5h3l1-1.5h3"/>"#,
        )),
        "setup/minimize.svg" => Some(("0 0 16 16", "1.1", r#"<path d="M3 8h10"/>"#)),
        "setup/close.svg" => Some(("0 0 16 16", "1.1", r#"<path d="M4 4l8 8M12 4l-8 8"/>"#)),
        WINDOW_MINIMIZE => caption(r#"<path d="M0 5.5h10"/>"#),
        WINDOW_MAXIMIZE => caption(r#"<rect x=".5" y=".5" width="9" height="9"/>"#),
        WINDOW_RESTORE => {
            caption(r#"<rect x=".5" y="2.5" width="7" height="7"/><path d="M2.5 2.5v-2h7v7h-2"/>"#)
        }
        WINDOW_CLOSE => caption(r#"<path d="m0 0 10 10M10 0 0 10"/>"#),
        _ => None,
    }
}

pub struct Icons;

/// The kolam from scripts/make-icons.ts: the rose curve r = 34·cos 2θ
/// round four dots. GPUI draws an SVG in one color, so the line and the
/// dots are two images laid over each other.
/// Take over a tab from an agent.
pub const HAND: &str = "icons/hand.svg";
/// An agent's pointer on a page.
pub const POINTER: &str = "icons/pointer.svg";
pub const KOLAM_LINE: &str = "setup/kolam-line.svg";
pub const KOLAM_DOTS: &str = "setup/kolam-dots.svg";

fn kolam(path: &str) -> Option<String> {
    match path {
        KOLAM_LINE => {
            let points: Vec<String> = (0..360)
                .map(|degree| {
                    let t = (degree as f32).to_radians();
                    let r = 34. * (2. * t).cos();
                    format!("{:.2},{:.2}", 50. + r * t.cos(), 50. - r * t.sin())
                })
                .collect();
            Some(format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="none" stroke="#000" stroke-width="5.8" stroke-linejoin="round"><path d="M{}Z"/></svg>"##,
                points.join("L")
            ))
        }
        KOLAM_DOTS => Some(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="#000"><circle cx="50" cy="33" r="4.5"/><circle cx="67" cy="50" r="4.5"/><circle cx="50" cy="67" r="4.5"/><circle cx="33" cy="50" r="4.5"/></svg>"##
                .to_string(),
        ),
        _ => None,
    }
}

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(svg) = kolam(path) {
            return Ok(Some(Cow::Owned(svg.into_bytes())));
        }
        Ok(body(path).map(|(view_box, stroke_width, drawing)| {
            Cow::Owned(
                format!(
                    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view_box}" fill="none" stroke="#000" stroke-width="{stroke_width}" stroke-linecap="round" stroke-linejoin="round">{drawing}</svg>"##
                )
                .into_bytes(),
            )
        }))
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon the UI names, in one place for the test below.
    const NAMED: &[&str] = &[
        SPOOL,
        THREAD_CURVE,
        TAB_PAGE,
        PLUG,
        CUBE,
        AGENT,
        SHIELD,
        CLIPBOARD,
        SPINNER,
        DOCUMENT,
        ARCHIVE,
        CALENDAR,
        IMAGE,
        VIDEO,
        AUDIO,
        APP,
        BACK,
        FORWARD,
        RELOAD,
        PLUS,
        AT,
        STOP,
        SEND,
        STEER,
        QUEUE,
        EDIT,
        SKILL,
        BOLT,
        SETTINGS,
        CLOSE,
        SEARCH,
        SITE,
        SPACE,
        LINK,
        WINDOW_MINIMIZE,
        WINDOW_MAXIMIZE,
        WINDOW_RESTORE,
        WINDOW_CLOSE,
        FOLDER,
        SPACES,
        CHEVRON,
        CHEVRON_DOWN,
        CHECK,
        SPARKLE,
        BROOM,
        UNDO,
        LIST,
        EYE,
        ARROW,
        SUN,
        MOON,
        MINUS,
        PRINT,
        CODE,
        ACTIVITY,
        CRASH,
        HARMONY,
        TRASH,
        LIBRARY,
        PLAY,
        SOUND,
        MUTE,
        CLOCK,
        BOOKMARK,
        OPEN,
        RESTORE,
        PAUSE,
        NEXT,
        THREAD,
        REWIND,
        MORE,
        EYE_OFF,
        RECENT,
        EXPAND,
        GRIP,
    ];

    #[test]
    fn every_named_icon_loads_as_an_svg() {
        for path in NAMED
            .iter()
            .copied()
            .chain([
                "setup/tabs.svg",
                "setup/planet.svg",
                "setup/bookmark.svg",
                "setup/clock.svg",
                "setup/puzzle.svg",
                "setup/key.svg",
                "setup/lock.svg",
                "setup/cookie.svg",
                "setup/check.svg",
                "setup/chevron.svg",
                "setup/inbox.svg",
                "setup/minimize.svg",
                "setup/close.svg",
                KOLAM_LINE,
                KOLAM_DOTS,
            ])
            .chain(
                crate::sidebar::SPACE_ICONS
                    .iter()
                    .map(|name| space_icon(name)),
            )
        {
            let bytes = Icons
                .load(path)
                .unwrap()
                .unwrap_or_else(|| panic!("{path} is missing"));
            let text = String::from_utf8(bytes.into_owned()).unwrap();
            assert!(
                text.starts_with("<svg ") && text.ends_with("</svg>"),
                "{path}: {text}"
            );
        }
    }

    #[test]
    fn every_space_icon_has_its_own_drawing() {
        let paths: std::collections::HashSet<_> = crate::sidebar::SPACE_ICONS
            .iter()
            .map(|name| space_icon(name))
            .collect();
        assert_eq!(paths.len(), crate::sidebar::SPACE_ICONS.len());
        assert!(!paths.contains(SPACE));
    }

    #[test]
    fn an_unknown_path_is_not_an_asset() {
        assert!(Icons.load("icons/nope.svg").unwrap().is_none());
    }
}
