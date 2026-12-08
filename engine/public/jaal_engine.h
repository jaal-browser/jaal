// jaal_engine.h: the only thing that crosses between the jaal engine and the
// app's UI library. Plain C, so the Rust side can use bindgen output and no
// C++, Objective-C or Rust types cross. Rules are in docs/engine.md › The C API.
//
// Who exports what:
// - The UI library (jaal_ui.dll, libjaal_ui.dylib) exports
//   `jaal_ui_abi_major` and `jaal_ui_main`.
// - The engine passes `jaal_engine_get_api` to `jaal_ui_main`, so the UI
//   library never links against the engine.
//
// Every call happens on the engine's UI thread, which is the main thread.
// Events are never delivered from inside a call: they are posted and arrive at
// the top of the loop.

#ifndef JAAL_ENGINE_H_
#define JAAL_ENGINE_H_

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// Bump the major version for any change an older UI library can't handle.
// The engine refuses a UI library with a different major before any profile
// opens. Minor versions only add calls at the end of the table.
#define JAAL_ENGINE_ABI_MAJOR 1
#define JAAL_ENGINE_ABI_MINOR 24

typedef enum jaal_status {
  JAAL_OK = 0,
  // The arguments are wrong: a null pointer, an unknown kind, a bad URL.
  JAAL_ERR_INVALID = 1,
  // The handle names a window or tab that has been removed.
  JAAL_ERR_GONE = 2,
  JAAL_ERR_CANCELLED = 3,
  // The engine doesn't do this yet. Never returned as an empty success.
  JAAL_ERR_UNSUPPORTED = 4,
  JAAL_ERR_DENIED = 5,
  JAAL_ERR_INTERNAL = 6,
} jaal_status;

// A window or tab. `slot` is reused after removal; `generation` changes on
// every reuse, so a stale handle returns JAAL_ERR_GONE instead of reaching a
// different window or tab. The zero handle names nothing.
typedef struct jaal_handle {
  uint32_t slot;
  uint32_t generation;
} jaal_handle;

typedef struct jaal_rect {
  int32_t x;
  int32_t y;
  int32_t width;
  int32_t height;
} jaal_rect;

// Marks a jaal_placement field as not set.
#define JAAL_AUTO INT32_MIN

// Where something sits in a window's client area, in DIPs, like CSS absolute
// positioning. left, top, right and bottom are distances from that edge of
// the client area; width and height are sizes. On each axis:
// - two edges: the box stretches between them;
// - one edge and a size: the box keeps that size at that edge;
// - both edges and a size: the box keeps that size, centered between them;
// - a size alone: centered in the client area.
// The engine applies it again on every resize, in the same layout pass as
// the page, so nothing waits for the app.
typedef struct jaal_placement {
  int32_t left;
  int32_t top;
  int32_t right;
  int32_t bottom;
  int32_t width;
  int32_t height;
} jaal_placement;

typedef enum jaal_window_state {
  JAAL_WINDOW_NORMAL = 0,
  JAAL_WINDOW_MINIMIZED = 1,
  JAAL_WINDOW_MAXIMIZED = 2,
  JAAL_WINDOW_FULLSCREEN = 3,
} jaal_window_state;

typedef enum jaal_nav_action {
  JAAL_NAV_BACK = 0,
  JAAL_NAV_FORWARD = 1,
  JAAL_NAV_RELOAD = 2,
  JAAL_NAV_STOP = 3,
} jaal_nav_action;

// Bits of a key's modifiers.
#define JAAL_MOD_SHIFT 1u
#define JAAL_MOD_CTRL 2u
#define JAAL_MOD_ALT 4u
#define JAAL_MOD_META 8u

// One of the app's own native views (an HWND on Windows) shown inside an
// engine window: the sidebar, the command bar. See window_attach_view.
typedef struct jaal_view_options {
  uint32_t struct_size;
  jaal_placement placement;
  uint8_t visible;
  // For a see-through view over the page: the engine blurs what is under it,
  // with this Gaussian sigma in DIPs. 0 for no blur.
  float backdrop_blur;
  // The blurred area is the view's rectangle shrunk by this many DIPs on
  // every side, with corners of this radius, so the view can draw its own
  // shadow around it.
  int32_t backdrop_inset;
  float backdrop_corner_radius;
} jaal_view_options;

// A body and its clip, in the overlay child's client DIPs.
typedef struct jaal_overlay_blur {
  float x;
  float y;
  float width;
  float height;
  float clip_x;
  float clip_y;
  float clip_width;
  float clip_height;
  float radius;
  float sigma;
} jaal_overlay_blur;

// How a new window is made. See window_create_with.
typedef struct jaal_window_options {
  uint32_t struct_size;
  // 1 for a window without the system title bar: the app draws its own
  // minimize, maximize and close buttons and starts window drags with
  // window_begin_drag. The window keeps the system's resize borders, shadow,
  // rounded corners and snapping.
  uint8_t frameless;
} jaal_window_options;

// What the engine paints in a window's client area around the page. Colors
// are 0xAARRGGBB.
typedef struct jaal_window_style {
  uint32_t struct_size;
  // Behind the page and the app's views: a top-to-bottom gradient.
  uint32_t background_top;
  uint32_t background_bottom;
  // The page's corners, in DIPs.
  float page_corner_radius;
  // A soft shadow under the page and a hairline around it. A color with
  // zero alpha draws nothing.
  uint32_t page_shadow_color;
  float page_shadow_blur;
  float page_shadow_offset_y;
  uint32_t page_outline_color;
} jaal_window_style;

// What tab_media does to a tab's sound (added in 1.9).
typedef enum jaal_media_action {
  // Pauses what the tab plays, as the keyboard's media keys do.
  JAAL_MEDIA_PAUSE = 0,
  // Plays it again after JAAL_MEDIA_PAUSE.
  JAAL_MEDIA_PLAY = 1,
  // The next track, when the page offers one.
  JAAL_MEDIA_NEXT = 2,
  JAAL_MEDIA_MUTE = 3,
  JAAL_MEDIA_UNMUTE = 4,
} jaal_media_action;

// One gradient in a jaal_window_paint (added in 1.9).
typedef enum jaal_paint_layer_kind {
  // From `from` to `to` along `angle`, in CSS degrees: 0 runs up, 90 runs
  // right, 180 runs down. It covers the whole window.
  JAAL_PAINT_LINEAR = 0,
  // An ellipse centered at (`center_x`, `center_y`) with radii `radius_x`
  // and `radius_y`, all fractions of the window's width and height. It is
  // `from` at the center and `to` at `to_at` of the way out, and `to` past
  // it.
  JAAL_PAINT_RADIAL = 1,
} jaal_paint_layer_kind;

typedef struct jaal_paint_layer {
  uint32_t kind;
  uint32_t from;
  uint32_t to;
  float angle;
  float center_x;
  float center_y;
  float radius_x;
  float radius_y;
  float to_at;
} jaal_paint_layer;

#define JAAL_PAINT_MAX_LAYERS 4

// The window's own look, painted behind the page and the app's views in
// place of jaal_window_style's gradient (added in 1.9). Colors are
// 0xAARRGGBB.
typedef struct jaal_window_paint {
  uint32_t struct_size;
  // A solid color, then the layers over it in order.
  uint32_t base;
  jaal_paint_layer layers[JAAL_PAINT_MAX_LAYERS];
  uint32_t layer_count;
  // How much of the paint covers what is behind it, 0 to 1. Under 1 the
  // window shows the desktop behind it, blurred where `blur_behind` is set.
  float opacity;
  // 1 to blur what is behind the window, as Windows' acrylic does.
  uint8_t blur_behind;
  // 1 when the paint is dark: the blur behind it is darkened to match.
  uint8_t dark;
  // How many small stars to scatter over the paint, at fixed places. 0 for
  // none.
  uint32_t stars;
  // Film grain over the paint, 0 (none) to 1.
  float grain;
} jaal_window_paint;

// What download_act does to a download (added in 1.8).
typedef enum jaal_download_action {
  // Opens the finished file with its app, as a click on it does in Chrome.
  JAAL_DOWNLOAD_OPEN = 0,
  // Shows the finished file in its folder.
  JAAL_DOWNLOAD_SHOW_IN_FOLDER = 1,
  JAAL_DOWNLOAD_CANCEL = 2,
  JAAL_DOWNLOAD_PAUSE = 3,
  JAAL_DOWNLOAD_RESUME = 4,
  // For a download Chrome holds as dangerous or insecure: keep the file
  // anyway, or delete it. Chrome tells Safe Browsing either way.
  JAAL_DOWNLOAD_KEEP = 5,
  JAAL_DOWNLOAD_DISCARD = 6,
  // Takes a finished, failed or cancelled download off the list. The file
  // stays.
  JAAL_DOWNLOAD_REMOVE = 7,
} jaal_download_action;

// What tab_command runs on a tab (added in 1.10): Chrome's own commands, as
// its menu and shortcuts run them.
typedef enum jaal_tab_command {
  // Reloads without the cache, as Ctrl+Shift+R and Ctrl+F5 do.
  JAAL_TAB_RELOAD_HARD = 0,
  // Chrome's zoom steps for the page's site: 25% to 500%. The tab's new
  // level arrives in its next tab event's `zoom_percent`.
  JAAL_TAB_ZOOM_IN = 1,
  JAAL_TAB_ZOOM_OUT = 2,
  JAAL_TAB_ZOOM_RESET = 3,
  // Chrome's print preview, over the page.
  JAAL_TAB_PRINT = 4,
  // Opens DevTools for the page, or closes them when they are open (F12).
  // They open in their own window.
  JAAL_TAB_DEVTOOLS = 5,
  // DevTools on the console (Ctrl+Shift+J), and in inspect mode, picking an
  // element on the page (Ctrl+Shift+C).
  JAAL_TAB_DEVTOOLS_CONSOLE = 6,
  JAAL_TAB_DEVTOOLS_INSPECT = 7,
  // The page's source in a new tab after it (Ctrl+U).
  JAAL_TAB_VIEW_SOURCE = 8,
  // Chrome's "Save page as" file dialog.
  JAAL_TAB_SAVE_PAGE = 9,
  // Chrome's task manager window (Shift+Esc).
  JAAL_TAB_TASK_MANAGER = 10,
} jaal_tab_command;

// Why a tab's page is gone (added in 1.10), in tab events' `crash_status`.
typedef enum jaal_crash_status {
  JAAL_CRASH_NONE = 0,
  // The page's process crashed.
  JAAL_CRASH_CRASHED = 1,
  // Something killed it: the task manager, the OS, a debugger.
  JAAL_CRASH_KILLED = 2,
  JAAL_CRASH_OUT_OF_MEMORY = 3,
} jaal_crash_status;

typedef enum jaal_event_kind {
  // The engine has called jaal_ui_main and finished starting.
  JAAL_EVENT_STARTED = 0,
  // A quit is committed: every window passed its beforeunload checks.
  JAAL_EVENT_WILL_QUIT = 1,
  // A page's beforeunload (or a running download) cancelled the quit.
  JAAL_EVENT_QUIT_CANCELLED = 2,
  // A window is gone. `window` is already stale when this arrives.
  JAAL_EVENT_WINDOW_CLOSED = 3,
  // A tab joined a window: opened by the app, a page or an extension.
  JAAL_EVENT_TAB_INSERTED = 4,
  // A tab left its window. `tab` is already stale when this arrives.
  JAAL_EVENT_TAB_REMOVED = 5,
  // The tab's URL, title or loading state changed.
  JAAL_EVENT_TAB_STATE = 6,
  // A key went down while a page had focus, and either the app's shortcut
  // filter claimed it (`key_reserved` is 1, the page never saw it) or the
  // page left it unhandled (`key_reserved` is 0).
  JAAL_EVENT_KEY = 7,
  // The window's size, state or activation changed. Also sent once after
  // window_create.
  JAAL_EVENT_WINDOW_STATE = 8,
  // Added in 1.3. Something extensions_list reports may have changed: an
  // extension was added, removed or pinned, or an action's icon, badge or
  // title changed on some tab. Several changes close together arrive as one
  // event. The app calls extensions_list again for the tab it shows.
  JAAL_EVENT_EXTENSIONS_CHANGED = 9,
  // Added in 1.4. The restore window_restore_session started for `window`
  // is done: the restored tabs' JAAL_EVENT_TAB_INSERTED events came first.
  // Also sent when there was nothing to restore.
  JAAL_EVENT_SESSION_RESTORED = 10,
  // Added in 1.5. A tab moved within its window, to `index`: the app moved
  // it, or an extension did.
  JAAL_EVENT_TAB_MOVED = 11,
  // Added in 1.6. tab_find has new numbers for `tab`: `find_matches` and
  // `find_active`. Several arrive per search as the page is counted;
  // `find_final` marks the last.
  JAAL_EVENT_FIND_RESULT = 12,
  // Added in 1.8. Something downloads_list reports may have changed: a
  // download started, moved on, finished, failed or left the list. Several
  // changes close together arrive as one event. The app calls
  // downloads_list again.
  JAAL_EVENT_DOWNLOADS_CHANGED = 13,
  // Added in 1.8. The user or a page started a download in `window`'s
  // profile, where Chrome would open its download bubble.
  JAAL_EVENT_DOWNLOAD_STARTED = 14,
  // Added in 1.10. Closing `window` would cancel `download_count` running
  // downloads: the user closed the profile's last window, or a quit is
  // under way. Chrome waits for window_confirm_close. A quit that waits
  // ends with JAAL_EVENT_WILL_QUIT or JAAL_EVENT_QUIT_CANCELLED as usual.
  JAAL_EVENT_CLOSE_WITH_DOWNLOADS = 15,
  // Added in 1.11. What suggestions_list reports for `window` changed: more
  // suggestions arrived for the text suggest_start was given, or they are
  // done. Several changes close together arrive as one event.
  JAAL_EVENT_SUGGESTIONS = 16,
  // Added in 1.12. The scan import_scan started is done: import_sources
  // has its answer.
  JAAL_EVENT_IMPORT_SOURCES = 17,
  // Added in 1.12. What import_status reports changed: the import that
  // import_start or import_passwords_csv started moved on or ended.
  // Several changes close together arrive as one event.
  JAAL_EVENT_IMPORT_PROGRESS = 18,
  // Added in 1.15. Whether a Chromium tab-modal dialog owns the active page.
  // The app suspends its page overlays while active is true.
  JAAL_EVENT_NATIVE_MODAL = 19,
  // ABI 1.16. A user interacted with the leased tab. End this lease before
  // asking for a new one. The event carries `tab` and `lease_epoch`.
  JAAL_EVENT_BROWSER_LEASE_PAUSED = 20,
  // ABI 1.16. The lease ended. Carries `tab` and `lease_epoch`.
  JAAL_EVENT_BROWSER_LEASE_ENDED = 21,
  // Added in 1.17. A favicon request completed for `window` and `url`.
  JAAL_EVENT_PAGE_FAVICON = 22,
  // The window's effective preference changed. `title` holds its API name.
  JAAL_EVENT_PREF_CHANGED = 23,
  // 1.19. `url` carries a local composer catalog (JSON), or buffered UTF-8
  // input for the composer. History deletion is scoped to `window`'s profile.
  JAAL_EVENT_COMPOSER_CATALOG = 24,
  JAAL_EVENT_COMPOSER_HISTORY_CLEARED = 25,
  JAAL_EVENT_COMPOSER_INPUT = 26,
  // 1.21. The leased tab has a request awaiting user approval. `url`
  // contains a JSON summary. `tab` and `lease_epoch` identify the lease.
  JAAL_EVENT_BROWSER_APPROVAL = 27,
  // 1.24 (1.22 and 1.23 are Rewind and the agent profile). `active` is 1
  // from a vault fill until the tab leaves the filled document, then 0.
  JAAL_EVENT_VAULT_SEAL = 28,
  // 1.24. `window`'s profile locked its vault: the user locked Windows or
  // the app called vault_lock. Fills answer "locked" until
  // vault_authenticate succeeds.
  JAAL_EVENT_VAULT_LOCKED = 29,
} jaal_event_kind;

// One event. Fields that don't apply to `kind` are zero or null. Strings are
// UTF-8 and valid only during the callback; copy what you keep.
typedef struct jaal_event {
  uint32_t struct_size;
  jaal_event_kind kind;
  jaal_handle window;
  jaal_handle tab;
  // JAAL_EVENT_TAB_REMOVED: an empty string means the initial blank tab
  // closed before a page committed. Null means no such information.
  const char* url;
  const char* title;
  uint8_t loading;
  uint8_t active;
  // Check `struct_size` before reading fields added in 1.1.
  // JAAL_EVENT_KEY: a Windows virtual-key code and JAAL_MOD_* bits.
  uint32_t key_code;
  uint32_t modifiers;
  uint8_t key_reserved;
  // JAAL_EVENT_WINDOW_STATE: client area in DIPs, scale and activation.
  uint8_t window_active;
  jaal_window_state window_state;
  int32_t client_width;
  int32_t client_height;
  float scale;
  // Tab events: whether the tab has history to go back or forward to.
  uint8_t can_go_back;
  uint8_t can_go_forward;
  // Added in 1.2.
  // Tab events: the tab's favicon as an image ID for image_copy, or 0 while
  // the page has none. The ID changes whenever the icon does, so the app
  // copies the pixels only when it sees a new ID.
  uint32_t favicon;
  // Added in 1.5.
  // JAAL_EVENT_TAB_INSERTED and JAAL_EVENT_TAB_MOVED: the tab's place in
  // its window's list of tabs, from 0. Session restore inserts tabs in the
  // order they had, so an app that remembers each place can tell restored
  // tabs apart. -1 on other events.
  int32_t index;
  // JAAL_EVENT_TAB_REMOVED: 1 when the tab left because its window is
  // closing all its tabs, as when the window closes or the app quits, and
  // not because the user or a page closed it.
  uint8_t window_closing;
  // Added in 1.6.
  // JAAL_EVENT_FIND_RESULT: how many matches the page has, which one is
  // selected (from 1; 0 while none is), and whether the count is done.
  int32_t find_matches;
  int32_t find_active;
  uint8_t find_final;
  // Added in 1.9.
  // Tab events: whether the tab plays sound (Chrome keeps it set for two
  // seconds after the sound stops, so a pause between tracks doesn't
  // flicker), and whether its sound is muted.
  uint8_t audible;
  uint8_t muted;
  // Keeps the 1.10 fields past the end of the 1.9 struct, which the
  // compiler rounded up to 104 bytes: in an older engine's event the bytes
  // up to there are padding, so a field there would read garbage while
  // `struct_size` said it was present. Fields added later must start past
  // the previous struct's size the same way.
  uint8_t reserved_1_10[5];
  // Added in 1.10.
  // Tab events: the page's zoom, in percent (100 when not zoomed), and
  // whether its page is gone (a jaal_crash_status). A crashed tab shows
  // nothing until it is reloaded; the next tab event then says
  // JAAL_CRASH_NONE.
  int32_t zoom_percent;
  int32_t crash_status;
  // JAAL_EVENT_CLOSE_WITH_DOWNLOADS: how many downloads would be cancelled.
  int32_t download_count;
  // ABI 1.16. The 64-bit field starts after the 1.15 struct and its padding.
  uint64_t lease_epoch;
  // Added in 1.17. JAAL_EVENT_PAGE_FAVICON: PNG bytes borrowed until the
  // callback returns, or null and size 0 when the profile has no icon.
  const uint8_t* favicon_png;
  uint32_t favicon_png_size;
} jaal_event;

typedef void (*jaal_event_sink)(void* user_data, const jaal_event* event);

// An accepted browser request calls this once on the UI loop, after the
// initiating call returns. UTF-8 JSON is borrowed until the callback returns.
// On error `json` is null. A request rejected inline never calls the reply.
typedef void (*jaal_browser_reply)(void* user_data,
                                   jaal_status status,
                                   const char* json);
typedef void (*jaal_rewind_reply)(void* user_data, jaal_status status,
                                  const char* json, const uint8_t* webp,
                                  uint32_t webp_size);

// Answers 1 when a key down is one of the app's reserved shortcuts (Ctrl+T,
// Ctrl+W, Ctrl+L), so the page must not get it. This is the one call the
// engine makes into the app from the middle of Chrome's work, because
// Chrome's key path is synchronous. It must only look the key up: no engine
// calls, no UI work. The key then arrives as a JAAL_EVENT_KEY like every
// other event.
typedef uint8_t (*jaal_shortcut_filter)(void* user_data,
                                        uint32_t key_code,
                                        uint32_t modifiers);

// The engine's calls. Check `struct_size` before using a call added in a later
// minor version.
typedef struct jaal_engine_api {
  uint32_t struct_size;
  uint32_t abi_major;
  uint32_t abi_minor;

  // Engine.
  jaal_status (*set_event_sink)(jaal_event_sink sink, void* user_data);
  // Starts quitting. Every window runs its beforeunload checks first; the app
  // then gets JAAL_EVENT_WILL_QUIT or JAAL_EVENT_QUIT_CANCELLED.
  jaal_status (*quit)(void);

  // Windows. Profiles start simple: every window uses the last used profile.
  jaal_status (*window_create)(jaal_handle* out_window);
  // Asks the window to close. A page's beforeunload can refuse.
  jaal_status (*window_close)(jaal_handle window);
  // The window's HWND on Windows or NSWindow* on the Mac.
  jaal_status (*window_native_handle)(jaal_handle window, void** out_handle);
  // Where the page goes, in the window's client coordinates (DIPs). Until the
  // app sets one, the page fills the window.
  jaal_status (*window_set_page_rect)(jaal_handle window, jaal_rect rect);

  // Tabs.
  jaal_status (*tab_open)(jaal_handle window,
                          const char* url,
                          uint8_t foreground,
                          jaal_handle* out_tab);
  jaal_status (*tab_close)(jaal_handle tab);
  jaal_status (*tab_activate)(jaal_handle tab);
  jaal_status (*tab_load)(jaal_handle tab, const char* url);

  // Added in 1.1.
  jaal_status (*set_shortcut_filter)(jaal_shortcut_filter filter,
                                     void* user_data);
  // Where the page goes, kept as the window resizes. Replaces any
  // window_set_page_rect.
  jaal_status (*window_set_page_placement)(jaal_handle window,
                                           jaal_placement placement);
  // Shows one of the app's native views inside the window, above the page.
  // The engine makes it a child of the window, keeps it placed, and keeps
  // later views above earlier ones. The app still owns the view and destroys
  // it; the engine lets go of it when either goes away.
  jaal_status (*window_attach_view)(jaal_handle window,
                                    void* native_view,
                                    const jaal_view_options* options);
  jaal_status (*window_update_view)(jaal_handle window,
                                    void* native_view,
                                    const jaal_view_options* options);
  jaal_status (*window_detach_view)(jaal_handle window, void* native_view);
  // Gives keyboard focus back to the page, after one of the app's views had
  // it.
  jaal_status (*window_focus_page)(jaal_handle window);
  jaal_status (*window_set_state)(jaal_handle window, jaal_window_state state);
  // window_create, with options.
  jaal_status (*window_create_with)(const jaal_window_options* options,
                                    jaal_handle* out_window);
  jaal_status (*window_set_style)(jaal_handle window,
                                  const jaal_window_style* style);
  // Starts moving the window with the mouse, as a drag on a title bar does.
  // Call it from a mouse-down in one of the app's views, while the button is
  // still down.
  jaal_status (*window_begin_drag)(jaal_handle window);
  // Back, forward, reload or stop. Back and forward answer JAAL_ERR_INVALID
  // when the tab has nowhere to go.
  jaal_status (*tab_navigate)(jaal_handle tab, jaal_nav_action action);

  // Added in 1.2.
  // Copies image `id` (a tab's favicon) as 8-bit BGRA with straight, not
  // premultiplied, alpha: rows of `width * 4` bytes, top row first. Call it
  // with a null `pixels` to learn the size; it then sets only the width and
  // height. Answers JAAL_ERR_GONE once the image is no longer current, after
  // the tab's icon changed again or the tab closed, and JAAL_ERR_INVALID when
  // `pixels_size` is too small.
  jaal_status (*image_copy)(uint32_t id,
                            int32_t* out_width,
                            int32_t* out_height,
                            uint8_t* pixels,
                            uint32_t pixels_size);

  // Added in 1.3.
  // The extensions of the tab's profile that have a toolbar action, sorted by
  // name, with their state on that tab, as UTF-8 JSON (not NUL-terminated):
  //   [{"id": "...", "name": "uBlock Origin", "title": "uBlock Origin",
  //     "badge": "12", "badge_color": "#d93025", "pinned": true,
  //     "enabled": true, "icon": 7}]
  // `icon` is an image ID for image_copy at the window's scale, or 0. It
  // stays the same while the icon does. Writes the length to `out_size`;
  // copies the JSON only when `json` is not null and `json_size` is big
  // enough, and answers JAAL_ERR_INVALID when it isn't. The list is empty
  // until the profile's extensions have loaded, and a
  // JAAL_EVENT_EXTENSIONS_CHANGED follows when they have.
  jaal_status (*extensions_list)(jaal_handle tab,
                                 char* json,
                                 uint32_t json_size,
                                 uint32_t* out_size);
  // Pins an extension's button for the window's profile, or unpins it.
  // Chrome keeps the pins in the profile.
  jaal_status (*extension_set_pinned)(jaal_handle window,
                                      const char* extension_id,
                                      uint8_t pinned);
  // What a click on the extension's button does in Chrome, on `tab`, which
  // must be its window's active tab: grants the extension the tab, runs its
  // click handler, or opens its popup. The popup drops down from `anchor`,
  // the button's rectangle in the window's client area in DIPs. Answers
  // JAAL_ERR_UNSUPPORTED for an extension whose button opens a side panel.
  jaal_status (*extension_run_action)(jaal_handle tab,
                                      const char* extension_id,
                                      jaal_rect anchor);

  // Added in 1.4.
  // Reopens what the user closed last in the window's profile, like Chrome's
  // Ctrl+Shift+T: a tab goes back to its old place when it was closed from
  // this window, and otherwise to the end of this one. A closed window's
  // tabs, a group or a split come back into this window too, never into a
  // new one. The list of closed tabs survives a restart. The tabs arrive as
  // JAAL_EVENT_TAB_INSERTED; at startup, while Chrome still reads the list
  // from disk, they arrive once it has. Answers JAAL_ERR_CANCELLED when
  // there is nothing to reopen.
  jaal_status (*tab_restore_closed)(jaal_handle window);
  // Brings the tabs of the profile's last session back into `window`, with
  // their history, and keeps session cookies from now on, like Chrome's
  // "Continue where you left off", which it turns on. Call it once, right
  // after window_create_with, before the window has tabs. The tabs arrive
  // as JAAL_EVENT_TAB_INSERTED, then JAAL_EVENT_SESSION_RESTORED, which
  // also comes when there was nothing to restore. Answers JAAL_ERR_CANCELLED
  // when the profile's last session was already restored. Known gap: a last
  // session with more than one window brings the others back as Chrome
  // windows the app doesn't know about; the app has one window today.
  jaal_status (*window_restore_session)(jaal_handle window);

  // Added in 1.5.
  // Moves a tab to `index` in its window's list of tabs; an index past the
  // end means the end. A JAAL_EVENT_TAB_MOVED follows when the place changed.
  jaal_status (*tab_move)(jaal_handle tab, int32_t index);
  // The folder of the window's profile, as UTF-8 (not NUL-terminated), for
  // the app's own files: Chrome keeps the profile's data there and deletes
  // the folder with the profile. Sizes work as in extensions_list.
  jaal_status (*window_profile_dir)(jaal_handle window,
                                    char* path,
                                    uint32_t path_size,
                                    uint32_t* out_size);

  // Added in 1.6.
  // Finds `text` in the tab's page, as Chrome's find bar does: matches are
  // highlighted, and the next one (or the previous, with `forward` 0) is
  // selected and scrolled to. The same text again moves on; new text starts
  // from where the page is. Results arrive as JAAL_EVENT_FIND_RESULT. Empty
  // text clears the highlights.
  jaal_status (*tab_find)(jaal_handle tab,
                          const char* text,
                          uint8_t forward,
                          uint8_t match_case);
  // Ends finding in the tab: the highlights go, and the selected match stays
  // selected, as when Chrome's find bar closes.
  jaal_status (*tab_find_stop)(jaal_handle tab);

  // Added in 1.7.
  // Where Chrome's own prompts hang from, in client DIPs: "Save password?",
  // "Save address?", a site asking for notifications or the camera. Chrome
  // hangs them from its address bar; the app names its own address field.
  // Until it does, they hang from the window's top left corner.
  jaal_status (*window_set_prompt_anchor)(jaal_handle window, jaal_rect anchor);

  // Added in 1.8.
  // The recent downloads of `window`'s profile, newest first, as a JSON
  // array (UTF-8, not NUL-terminated). Each has: "id" (for download_act),
  // "name" (the file's name), "host" (where it came from), "state"
  // ("in_progress", "complete", "cancelled" or "interrupted"), "paused",
  // "received" and "total" (bytes; total 0 when unknown), "seconds_left"
  // (-1 when unknown), "dangerous" (Chrome holds it until download_act
  // keeps or discards it), "can_resume" and "file_exists". Sizes work as in
  // extensions_list.
  jaal_status (*downloads_list)(jaal_handle window,
                                char* json,
                                uint32_t json_size,
                                uint32_t* out_size);
  // Does `action` to a download from downloads_list. Answers
  // JAAL_ERR_INVALID when the action doesn't apply to it now, such as
  // opening an unfinished file, or when it is no longer listed.
  jaal_status (*download_act)(jaal_handle window,
                              uint32_t id,
                              jaal_download_action action);

  // Added in 1.9.
  // Paints the window's chrome with `paint` from now on, in place of
  // window_set_style's gradient. The page's corners, shadow and outline
  // still come from window_set_style.
  jaal_status (*window_set_paint)(jaal_handle window,
                                  const jaal_window_paint* paint);
  // Pauses, plays, skips or mutes what the tab plays, for the app's media
  // player. A tab with nothing to play takes the call and does nothing.
  jaal_status (*tab_media)(jaal_handle tab, jaal_media_action action);

  // Added in 1.10.
  // Runs one of Chrome's commands on `tab`, which must be its window's
  // active tab (JAAL_ERR_INVALID otherwise). Answers JAAL_ERR_UNSUPPORTED
  // when Chrome has the command turned off for the page, such as printing
  // when a policy blocks it or zooming past 500%.
  jaal_status (*tab_command)(jaal_handle tab, jaal_tab_command command);
  // Answers JAAL_EVENT_CLOSE_WITH_DOWNLOADS: `close` 1 cancels the downloads
  // and goes on closing (or quitting), 0 keeps them and cancels the close.
  // Answers JAAL_ERR_INVALID when the window isn't waiting.
  jaal_status (*window_confirm_close)(jaal_handle window, uint8_t close);

  // Added in 1.11.
  // Asks Chrome's address bar for suggestions for `text` (UTF-8), typed in
  // `window`, with the cursor at byte `cursor`: history, bookmarks, open
  // tabs, the default search engine's suggestions, a calculator answer, the
  // text itself as an address or a search. `prevent_inline` 1 asks for no
  // inline completion, as after the user deleted text. Each call replaces
  // the last; results come through suggestions_list as
  // JAAL_EVENT_SUGGESTIONS says they changed.
  jaal_status (*suggest_start)(jaal_handle window,
                               const char* text,
                               uint32_t cursor,
                               uint8_t prevent_inline);
  // Ends the window's query, as when the address bar closes.
  jaal_status (*suggest_stop)(jaal_handle window);
  // The window's suggestions as JSON (UTF-8, not NUL-terminated), best
  // first. Sizes work as in extensions_list.
  //   {"text": "what was typed", "done": true, "matches": [
  //     {"kind": "search", "type": "search-suggest", "contents": "...",
  //      "description": "...", "url": "https://...", "fill": "...",
  //      "inline": "...", "default": true, "relevance": 1300,
  //      "open_tab": false}]}
  // `kind` is one of "address" (the text as a URL), "history", "bookmark",
  // "open_tab", "search" (the text or a suggestion as a search), "answer"
  // (a calculator result) or "other". `type` is Chrome's own match type.
  // `url` is where Enter on it goes: a search's results page for a search.
  // `fill` is what the field shows when it is selected, and `inline` the
  // completion to show after the typed text when it is first and
  // `default` is true. `open_tab` is true when the page is already open in
  // a tab.
  jaal_status (*suggestions_list)(jaal_handle window,
                                  char* json,
                                  uint32_t json_size,
                                  uint32_t* out_size);

  // Added in 1.12: bringing the user's things over from other browsers on
  // this computer. Reading another browser's files never writes to them:
  // the engine copies a database before it opens it. Nothing here asks for
  // elevation or reads what the other browser locked with app-bound
  // encryption.
  //
  // Starts looking for other browsers' data, off the UI thread. A
  // JAAL_EVENT_IMPORT_SOURCES follows when import_sources has the answer.
  // The JAAL_IMPORT_ROOTS environment variable, when set, names a folder
  // laid out like the user's AppData (`Local` and `Roaming` under it, and
  // an optional `UserChoice.txt` holding the default browser's ProgId);
  // the engine then reads only there and not the registry. jaal's checks
  // always set it.
  jaal_status (*import_scan)(void);
  // What the last import_scan found, as JSON (UTF-8, not NUL-terminated).
  // Sizes work as in extensions_list. Answers JAAL_ERR_CANCELLED before a
  // scan has finished.
  //   {"default_browser": "chrome", "last_used_browser": "arc",
  //    "browsers": [{"id": "chrome", "name": "Chrome",
  //      "data_dir": "C:\\...\\User Data", "default": true,
  //      "last_active": 1733300000,
  //      "items": ["bookmarks", "history", "search_engine"],
  //      "profiles": [{"dir": "Default", "name": "Work",
  //        "email": "a@b.c", "avatar_file": "C:\\...png" or "",
  //        "avatar_index": 26, "last_used": true,
  //        "last_active": 1733300000, "bookmarks": 12, "history": 340,
  //        "passwords": "locked", "problem": ""}]}]}
  // `id` is one of chrome, chrome_beta, chrome_dev, chrome_canary,
  // chromium, edge, brave, vivaldi, opera, opera_gx, helium, arc, dia,
  // firefox or zen. Times are seconds since 1970; `last_active` is the
  // latest of the profile's own last-active time and its history file's.
  // `avatar_index` is Chrome's built-in avatar number, or -1. Counts are -1
  // when unknown. `passwords` is "none" (nothing saved), "readable" (the
  // older DPAPI encryption a program running as the user can open),
  // "locked" (Chrome's app-bound encryption: only a CSV export from that
  // browser brings them over), "primary_password" (Firefox or Zen with a
  // Primary Password: a CSV too) or "unknown". Since 1.14 a Firefox or Zen
  // profile is "readable" once Firefox's own NSS library (nss3.dll, from
  // "nss_dir": the install folder the profile's compatibility.ini names,
  // else the browser's App Paths entry; "" when not found) opened its
  // key4.db without a Primary Password. The scan asks this in Chrome's
  // profile import utility process; it decrypts nothing. Firefox and Zen
  // profiles also report "password_count", the logins in logins.json.
  // Chromium profiles also report "password_count" and
  // "app_bound_password_count" (the number of v20 rows), or -1 on read
  // failure. These are scan counts for the CSV step.
  // `problem` is "locked" when the browser holds its files shut, as Firefox
  // does while it runs: the import would fail until the user closes it.
  // `items` lists what import_start can bring from that browser:
  // "bookmarks", "history", "search_engine" and "sidebar", and since 1.14
  // "passwords" for Firefox or Zen when one of its profiles is "readable";
  // only such a profile can request it. Since 1.14,
  // Zen profiles can carry "has_sidebar" and a "spaces" count.
  // Chromium profiles can carry "webstore_extensions", a list of
  // {"id": "...", "name": "..."} entries. A nonempty list supports
  // the "extensions" item for that profile.
  jaal_status (*import_sources)(char* json,
                                uint32_t json_size,
                                uint32_t* out_size);
  // Imports from one source profile into the profile of `window`, or of
  // the profile new windows open in when `window` is the zero handle.
  // `request` is JSON naming a browser and profile from import_sources and
  // what to bring:
  //   {"browser": "chrome", "profile": "Default",
  //    "items": ["bookmarks", "history", "search_engine"]}
  // Bookmarks go into Chrome's bookmarks under a folder named "Imported
  // from <name>", history into Chrome's history, and the search engine
  // becomes the default. "sidebar" reads Arc or Zen's spaces and saved
  // pages and hands them to the app in import_status. "passwords" brings
  // Firefox or Zen's saved logins into the profile's password store
  // through Chromium's own Firefox importer (NSSDecryptor). Requesting
  // "extensions" means the app has obtained consent to install the
  // scanned list. Files are read off the UI thread, and the import
  // goes on after the window closes. Progress arrives as
  // JAAL_EVENT_IMPORT_PROGRESS. Answers JAAL_ERR_CANCELLED before a scan
  // has finished, JAAL_ERR_INVALID for a browser, profile or item the scan
  // didn't list, and JAAL_ERR_DENIED while another import runs.
  jaal_status (*import_start)(jaal_handle window, const char* request);
  // Imports a password CSV the user exported from another browser (UTF-8
  // path), through Chrome's own password CSV importer, into the profile
  // of `window` (or new windows' profile, as above). A password saved for
  // the same site and username with another password keeps the saved one.
  // Deleting the file afterwards is the app's job. Results come through
  // import_status. Answers JAAL_ERR_DENIED while another import runs.
  jaal_status (*import_passwords_csv)(jaal_handle window, const char* path);
  // The last import, running or done, as JSON (UTF-8, not NUL-terminated).
  // Sizes work as in extensions_list. Before any:
  //   {"state": "idle"}
  // An import from a browser:
  //   {"state": "running" or "done", "browser": "chrome",
  //    "profile": "Default", "items": [{"item": "bookmarks",
  //      "state": "waiting", "running", "done" or "failed",
  //      "done": 3, "total": 12, "skipped": 0, "error": ""}],
  //    "search_engine": "Kagi", "sidebar": {...}}
  // `total` is -1 while unknown; `done` moves in steps of at most a few
  // hundred, each with its own JAAL_EVENT_IMPORT_PROGRESS. Importing the
  // same profile again adds nothing twice: `skipped` counts what an earlier
  // import already brought (bookmarks already in the folder, pages whose
  // last visit history already has, an engine already the default). A
  // failed item's `error` is "missing" (the browser has no such file),
  // "locked" (the browser holds it shut while it runs: close it and try
  // again), "unreadable" (the file is damaged or of an unknown version),
  // "managed" (a policy or an extension sets the search engine),
  // "not_added" (Chrome refused the engine) or "profile_closed" (the profile
  // being imported into closed). `search_engine` is the name of the engine
  // made default, once it is. The "extensions" list gives the scanned id
  // and name and a state of "installed", "already_installed" or "failed";
  // a failed one also has Chrome's "error" message.
  // A partially failed install has error "extension_install_failed".
  // `sidebar`, after an import with
  // "sidebar", holds:
  //   {"favorites": [{"title": "...", "url": "...", "profile": "Default"}],
  //    "spaces": [{"id": "...", "title": "Work", "emoji": "...",
  //      "profile": "Default", "colors": ["#ff8800"], "intensity": 0.5,
  //      "noise": 0.2, "overlay": "grain", "items": [
  //        {"kind": "tab", "title": "...", "url": "...", "renamed": false},
  //        {"kind": "folder", "title": "...", "items": [...]}]}]}
  // with `intensity`, `noise` and `overlay` null when Arc has none. Zen
  // spaces also have a "today" list of {title, url} for open tabs. Only
  // http, https, file and ftp tabs are listed. A password CSV import:
  //   {"state": "running" or "done", "passwords_csv": "C:\\...csv",
  //    "passwords": {"added": 3, "kept": 1, "errors": [
  //      {"url": "...", "username": "...", "reason": "missing_password"}]},
  //    "error": ""}
  // `added` counts rows Chrome now has, including ones it already had with
  // the same password, as Chrome's importer counts them. `kept` counts
  // rows whose site and username were saved with another password. A
  // `reason` is one of missing_password, missing_url, invalid_url,
  // long_url, long_password, long_username, long_note or unknown. `error`
  // is set when the whole file failed: io_error, bad_format,
  // too_big, too_many or unknown.
  jaal_status (*import_status)(char* json,
                               uint32_t json_size,
                               uint32_t* out_size);

  // ABI 1.13. Selects a built-in search engine for the window's profile.
  // IDs: google, bing, ddg (or duckduckgo), brave, ecosia, kagi, startpage.
  jaal_status (*set_default_search)(jaal_handle window, const char* engine_id);
  // Opens an address-bar URL in a tab and records it as a typed visit.
  jaal_status (*tab_open_typed)(jaal_handle window,
                               const char* url,
                               uint8_t foreground,
                               jaal_handle* out_tab);
  // Expands a query with the profile's default engine. Returns a JSON string
  // using the same size/copy convention as extensions_list.
  jaal_status (*search_url)(jaal_handle window,
                            const char* query,
                            char* json,
                            uint32_t json_size,
                            uint32_t* out_size);

  // ABI 1.14. Adds a background tab for an imported HTTP(S) page with
  // one history entry. Chrome loads the page when the tab is selected.
  jaal_status (*tab_open_restored)(jaal_handle window,
                                   const char* url,
                                   const char* title,
                                   jaal_handle* out_tab);

  // ABI 1.15. Attach a full-client HWND whose WM_NCHITTEST identifies
  // interactive regions. The regular view detach call also detaches it.
  jaal_status (*window_attach_overlay)(jaal_handle window, void* native_view);
  // Replace all overlay blur bodies with one completed layout. The pixel
  // size and scale let the compositor discard geometry after a resize.
  jaal_status (*window_set_overlay_blurs)(jaal_handle window,
                                          uint32_t pixel_width,
                                          uint32_t pixel_height,
                                          float scale,
                                          const jaal_overlay_blur* blurs,
                                          uint32_t count);
  // Place a GPUI popup in screen space, owned by the browser window.
  jaal_status (*window_attach_overlay_popup)(jaal_handle window,
                                             void* native_view,
                                             const jaal_view_options* options,
                                             uint8_t passive);

  // ABI 1.16. Lease a live HTTP(S) document in a regular tab. The browser
  // grants its committed origin. Epochs and refs may not be reused, even on
  // the same tab. A paused lease can be ended with its original epoch.
  jaal_status (*browser_lease_start)(jaal_handle tab, uint64_t* out_epoch);
  jaal_status (*browser_lease_end)(jaal_handle tab, uint64_t epoch);

  // Snapshot the primary document as {nodes: [{ref, role, name, children,
  // ...}]}, in tree order. Only one snapshot or batch can run per lease.
  jaal_status (*browser_snapshot)(jaal_handle tab,
                                  uint64_t epoch,
                                  jaal_browser_reply reply,
                                  void* user_data);

  // `request` is a JSON array of {type, ref, ...}. Types are click, fill
  // (text), press (key), select (label), and scroll (delta_x, delta_y).
  // Each completed action adds {upsert: [node], removed: [ref]} to `diffs`.
  // A stopped batch includes `stopped` with an error, such as `stale_ref`,
  // alongside the completed diffs. A raw CDP {method: ...} request is denied.
  jaal_status (*browser_act)(jaal_handle tab,
                             uint64_t epoch,
                             const char* request,
                             jaal_browser_reply reply,
                             void* user_data);

  // 1.17. Copies the current tab favicon at 32 px. Use the image ID from
  // a tab state event to avoid reading the icon of a later navigation.
  // Pass a null buffer to get the byte count. A stale tab or image ID
  // returns JAAL_ERR_GONE and a short buffer returns JAAL_ERR_INVALID.
  jaal_status (*tab_favicon_copy)(jaal_handle tab,
                                  uint32_t id,
                                  uint8_t* png,
                                  uint32_t png_size,
                                  uint32_t* out_size);
  // Looks up the page in the window's local profile. Every successful call
  // posts one JAAL_EVENT_PAGE_FAVICON with the original URL. No network
  // request is made. Only HTTP and HTTPS page URLs are supported.
  jaal_status (*request_page_favicon)(jaal_handle window, const char* url);

  // ABI 1.18. Allow-listed settings for the window's profile. Uses the
  // extensions_list size/copy convention. get_pref returns
  // {"value": <JSON value>, "editable": <bool>}.
  // Names: default_search (display name on read, set_default_search ID on
  // write), startup (Chrome's integer mode), download_directory (absolute
  // path), block_autoplay, https_first, save_passwords (booleans), and
  // cookie_controls (Chrome's integer mode). Unknown names and invalid
  // values are rejected. Policy-controlled and private profiles are read-only.
  jaal_status (*get_pref)(jaal_handle window,
                          const char* name,
                          char* json,
                          uint32_t json_size,
                          uint32_t* out_size);
  jaal_status (*set_pref)(jaal_handle window,
                          const char* name,
                          const char* json);

  // 1.19. Reads local history, bookmarks and site search templates. The
  // catalog arrives asynchronously as JAAL_EVENT_COMPOSER_CATALOG.
  jaal_status (*window_refresh_composer)(jaal_handle window);

  // ABI 1.20. Autoplay exception for the HTTP(S) origin of url.
  // False removes the exception. Changes take effect on the next load.
  jaal_status (*get_site_autoplay)(jaal_handle window,
                                  const char* url,
                                  uint8_t* out_allowed);
  jaal_status (*set_site_autoplay)(jaal_handle window,
                                  const char* url,
                                  uint8_t allowed);

  // 1.21. Capture the viewport of a live leased tab. The callback receives
  // {"png": "<base64>"} on success.
  jaal_status (*browser_screenshot)(jaal_handle tab, uint64_t epoch,
                                    jaal_browser_reply reply, void* user_data);
  // 1.21. Starts a lease with request interception. Only GPUI may resolve
  // the browser-issued request ID using the matching tab and epoch.
  jaal_status (*browser_lease_start_guarded)(jaal_handle tab, uint64_t* out_epoch);
  jaal_status (*browser_approval_resolve)(jaal_handle tab, uint64_t epoch,
                                         const char* request_id, uint8_t approve);
  // 1.21. Open a background tab and arm its lease before loading the target.
  jaal_status (*browser_open_leased)(jaal_handle window, const char* url,
                                     jaal_handle* out_tab, uint64_t* out_epoch);
  // 1.21. Pause agent input while preserving an existing approval request.
  jaal_status (*browser_lease_pause)(jaal_handle tab, uint64_t epoch);

  // 1.22. Read a privacy-cleared document matching the committed URL.
  // Width is zero for text only, or 480 or 640 for an optional WebP.
  jaal_status (*rewind_read_page)(jaal_handle tab, const char* expected_url,
                                 uint32_t width, jaal_rewind_reply reply,
                                 void* user_data);

  // 1.24. The vault: agent sign-in. JSON shapes and statuses are in
  // docs/engine.md "The vault". The engine fills secrets into the page
  // itself; no call, reply or event carries a password, one-time code,
  // passkey or cookie. Private profiles answer JAAL_ERR_DENIED. Sizes work
  // as in extensions_list. list_accounts answers JAAL_ERR_CANCELLED while
  // the page's logins load, and list_logins until the profile's first load.
  jaal_status (*vault_list_accounts)(jaal_handle tab, uint64_t epoch,
                                     char* json, uint32_t json_size,
                                     uint32_t* out_size);
  jaal_status (*vault_list_logins)(jaal_handle window, char* json,
                                   uint32_t json_size, uint32_t* out_size);
  // Fills `account_id` and submits when `submit` is 1, after checking the
  // origin again. Replies {"status": "..."} and seals the tab.
  jaal_status (*vault_fill)(jaal_handle tab, uint64_t epoch,
                            const char* account_id, uint8_t submit,
                            jaal_browser_reply reply, void* user_data);
  jaal_status (*vault_clear)(jaal_handle tab, uint64_t epoch);
  jaal_status (*vault_seal_state)(jaal_handle tab, uint8_t* out_sealed);
  // Windows Hello with `reason` (UTF-8). Replies {"ok": bool}; answers
  // JAAL_ERR_UNSUPPORTED when the system can't confirm the user.
  jaal_status (*vault_authenticate)(jaal_handle window, const char* reason,
                                    jaal_browser_reply reply, void* user_data);
  jaal_status (*vault_lock)(jaal_handle window);
} jaal_engine_api;

// Returns the call table, or null when `abi_major` isn't the engine's or
// `struct_size` is smaller than the first version's table.
typedef const jaal_engine_api* (*jaal_engine_get_api_fn)(uint32_t abi_major,
                                                         uint32_t struct_size);

// Exported by the UI library. The engine reads it before any profile opens and
// refuses to start on a mismatch.
typedef uint32_t (*jaal_ui_abi_major_fn)(void);

// Exported by the UI library. Called once on the UI thread after the browser
// has started.
typedef void (*jaal_ui_main_fn)(jaal_engine_get_api_fn get_api);

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // JAAL_ENGINE_H_
