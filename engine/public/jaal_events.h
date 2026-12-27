#ifndef JAAL_EVENTS_H_
#define JAAL_EVENTS_H_

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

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

typedef enum jaal_window_state {
  JAAL_WINDOW_NORMAL = 0,
  JAAL_WINDOW_MINIMIZED = 1,
  JAAL_WINDOW_MAXIMIZED = 2,
  JAAL_WINDOW_FULLSCREEN = 3,
} jaal_window_state;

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
  // From 1.31 `kind` says what waits: "request" for a write, "download" for a
  // file the agent's page would save, with `file` {name, size?, type, host},
  // and "upload" for files it asks for, with `upload` {multiple, accept}.
  // An `outcome` means nothing waits: "timed_out" for the ID of an earlier
  // event, "page_gone" when the page behind it reloaded or left its site
  // first, or "refused" for files that were never held, with `reason`
  // "program" or "unavailable".
  JAAL_EVENT_BROWSER_APPROVAL = 27,
  // 1.24. `active` is 1
  // from a vault fill until the tab leaves the filled document, then 0.
  JAAL_EVENT_VAULT_SEAL = 28,
  // 1.24. `window`'s profile locked its vault: the user locked Windows or
  // the app called vault_lock. Fills answer "locked" until
  // vault_authenticate succeeds.
  JAAL_EVENT_VAULT_LOCKED = 29,
  JAAL_EVENT_BROWSER_ACTION = 30,
  JAAL_EVENT_BROWSER_USER_EDIT = 31,
} jaal_event_kind;

typedef enum jaal_browser_action_kind {
  JAAL_BROWSER_ACTION_NONE = 0,
  JAAL_BROWSER_ACTION_CLICK = 1,
  JAAL_BROWSER_ACTION_FILL = 2,
  JAAL_BROWSER_ACTION_SELECT = 3,
  JAAL_BROWSER_ACTION_PRESS = 4,
  JAAL_BROWSER_ACTION_SCROLL = 5,
  JAAL_BROWSER_ACTION_NAVIGATE = 6,
} jaal_browser_action_kind;

typedef enum jaal_browser_action_phase {
  JAAL_BROWSER_ACTION_DISPATCHED = 1,
  JAAL_BROWSER_ACTION_SETTLED = 2,
} jaal_browser_action_phase;

typedef struct jaal_agent_overlay {
  uint32_t struct_size;
  uint32_t accent;
  uint32_t on_accent;
  uint32_t wait;
  uint32_t wait_fill;
  const char* label;  // Borrowed UTF-8, up to 24 bytes.
  uint8_t dark;
} jaal_agent_overlay;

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
  // ABI 1.30: on JAAL_EVENT_TAB_INSERTED, the lease of the tab whose page
  // opened this one (a link with a target, window.open), or 0.
  uint64_t lease_epoch;
  // Added in 1.17. JAAL_EVENT_PAGE_FAVICON: PNG bytes borrowed until the
  // callback returns, or null and size 0 when the profile has no icon.
  const uint8_t* favicon_png;
  uint32_t favicon_png_size;
  uint32_t reserved_1_27;
  // ABI 1.27. action_rect is relative to the page viewport in DIPs.
  jaal_browser_action_kind action_kind;
  jaal_browser_action_phase action_phase;
  jaal_rect action_rect;
  uint32_t edit_count;
  uint8_t action_ok;
} jaal_event;

typedef void (*jaal_event_sink)(void* user_data, const jaal_event* event);

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // JAAL_EVENTS_H_
