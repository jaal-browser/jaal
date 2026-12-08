//! Drives the safe API the way a UI library does, against a fake engine
//! table, and checks exactly what crosses the C boundary.

use super::*;
use std::cell::RefCell;
use std::sync::Mutex;

// The fake engine's memory of the last calls. Tests run on many threads, so
// each test serialises on LOCK and resets the record first.
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Default)]
struct Record {
    opened_url: Option<String>,
    opened_foreground: Option<u8>,
    open_calls: u32,
    close_status: i32,
    sink: sys::jaal_event_sink,
    sink_user_data: usize,
    page_placement: Option<sys::jaal_placement>,
    attached_view: Option<(usize, sys::jaal_view_options)>,
    filter: sys::jaal_shortcut_filter,
    filter_user_data: usize,
    window_state: Option<sys::jaal_window_state>,
    window_options: Option<sys::jaal_window_options>,
    window_style: Option<sys::jaal_window_style>,
    nav_action: Option<sys::jaal_nav_action>,
    nav_status: i32,
    pinned: Option<(String, u8)>,
    ran: Option<(String, sys::jaal_rect)>,
    restored_closed: Option<sys::jaal_handle>,
    closed_tabs: u32,
    restored_session: Option<sys::jaal_handle>,
    moved: Option<(sys::jaal_handle, i32)>,
    found: Option<(sys::jaal_handle, String, u8, u8)>,
    find_stopped: Option<sys::jaal_handle>,
    prompt_anchor: Option<(sys::jaal_handle, sys::jaal_rect)>,
    download_act: Option<(sys::jaal_handle, u32, sys::jaal_download_action)>,
    tab_command: Option<(sys::jaal_handle, sys::jaal_tab_command)>,
    tab_command_status: i32,
    confirmed_close: Option<(sys::jaal_handle, u8)>,
    suggested: Option<(sys::jaal_handle, String, u32, u8)>,
    suggest_stopped: Option<sys::jaal_handle>,
    import_scans: u32,
    import_started: Option<(sys::jaal_handle, String)>,
    import_csv: Option<(sys::jaal_handle, String)>,
    // What the fake import_sources answers: JAAL_ERR_CANCELLED until set.
    import_sources_ready: bool,
    search_choice: Option<(sys::jaal_handle, String)>,
    search_query: Option<(sys::jaal_handle, String)>,
    typed_tab_window: Option<sys::jaal_handle>,
}

thread_local! {
    static RECORD: RefCell<Record> = RefCell::new(Record::default());
}

unsafe extern "C" fn fake_set_event_sink(
    sink: sys::jaal_event_sink,
    user_data: *mut c_void,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| {
        r.sink = sink;
        r.sink_user_data = user_data as usize;
    });
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_window_create(out: *mut sys::jaal_handle) -> sys::jaal_status {
    // SAFETY: the wrapper passes a valid pointer.
    unsafe {
        *out = sys::jaal_handle {
            slot: 3,
            generation: 7,
        }
    };
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_window_close(_window: sys::jaal_handle) -> sys::jaal_status {
    sys::jaal_status(RECORD.with_borrow(|r| r.close_status))
}

unsafe extern "C" fn fake_tab_open(
    _window: sys::jaal_handle,
    url: *const c_char,
    foreground: u8,
    out: *mut sys::jaal_handle,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a NUL-terminated string.
    let url = unsafe { CStr::from_ptr(url) }.to_str().unwrap().to_owned();
    RECORD.with_borrow_mut(|r| {
        r.opened_url = Some(url);
        r.opened_foreground = Some(foreground);
        r.open_calls += 1;
    });
    // SAFETY: the wrapper passes a valid pointer.
    unsafe {
        *out = sys::jaal_handle {
            slot: 9,
            generation: 1,
        }
    };
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_set_page_placement(
    _window: sys::jaal_handle,
    placement: sys::jaal_placement,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.page_placement = Some(placement));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_attach_view(
    _window: sys::jaal_handle,
    native_view: *mut c_void,
    options: *const sys::jaal_view_options,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a valid pointer.
    let options = unsafe { *options };
    RECORD.with_borrow_mut(|r| r.attached_view = Some((native_view as usize, options)));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_set_shortcut_filter(
    filter: sys::jaal_shortcut_filter,
    user_data: *mut c_void,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| {
        r.filter = filter;
        r.filter_user_data = user_data as usize;
    });
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_set_state(
    _window: sys::jaal_handle,
    state: sys::jaal_window_state,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.window_state = Some(state));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_window_create_with(
    options: *const sys::jaal_window_options,
    out: *mut sys::jaal_handle,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes valid pointers.
    unsafe {
        RECORD.with_borrow_mut(|r| r.window_options = Some(*options));
        *out = sys::jaal_handle {
            slot: 4,
            generation: 2,
        };
    }
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_set_style(
    _window: sys::jaal_handle,
    style: *const sys::jaal_window_style,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a valid pointer.
    RECORD.with_borrow_mut(|r| r.window_style = Some(unsafe { *style }));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_tab_navigate(
    _tab: sys::jaal_handle,
    action: sys::jaal_nav_action,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.nav_action = Some(action));
    sys::jaal_status(RECORD.with_borrow(|r| r.nav_status))
}

unsafe extern "C" fn fake_tab_command(
    tab: sys::jaal_handle,
    command: sys::jaal_tab_command,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.tab_command = Some((tab, command)));
    sys::jaal_status(RECORD.with_borrow(|r| r.tab_command_status))
}

unsafe extern "C" fn fake_window_confirm_close(
    window: sys::jaal_handle,
    close: u8,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.confirmed_close = Some((window, close)));
    sys::jaal_status::JAAL_OK
}

// The fake engine holds one image, ID 5: two pixels, opaque red then
// half-transparent blue, in BGRA. Any other ID is gone.
const FAKE_IMAGE: [u8; 8] = [0, 0, 255, 255, 255, 0, 0, 128];

unsafe extern "C" fn fake_image_copy(
    id: u32,
    out_width: *mut i32,
    out_height: *mut i32,
    pixels: *mut u8,
    pixels_size: u32,
) -> sys::jaal_status {
    if id != 5 {
        return sys::jaal_status::JAAL_ERR_GONE;
    }
    // SAFETY: the wrapper passes valid out pointers.
    unsafe {
        *out_width = 2;
        *out_height = 1;
    }
    if pixels.is_null() {
        return sys::jaal_status::JAAL_OK;
    }
    if (pixels_size as usize) < FAKE_IMAGE.len() {
        return sys::jaal_status::JAAL_ERR_INVALID;
    }
    // SAFETY: the wrapper passes a buffer of pixels_size bytes.
    unsafe { std::ptr::copy_nonoverlapping(FAKE_IMAGE.as_ptr(), pixels, FAKE_IMAGE.len()) };
    sys::jaal_status::JAAL_OK
}

// Two extensions, the way the engine writes them: one pinned with a badge and
// an icon, one without either.
const FAKE_EXTENSIONS: &str = r##"[{"id":"cjpalhdlnbpafiamejdnhcphjbkeiagm","name":"uBlock Origin","title":"uBlock Origin","badge":"12","badge_color":"#d93025","pinned":true,"enabled":true,"icon":7},{"id":"eimadpbcbfnmbkopoojfekhnkhdbieeh","name":"Dark Reader","title":"Dark Reader","badge":"","badge_color":"#000000","pinned":false,"enabled":false,"icon":0}]"##;

unsafe extern "C" fn fake_extensions_list(
    _tab: sys::jaal_handle,
    json: *mut c_char,
    json_size: u32,
    out_size: *mut u32,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a valid out pointer.
    unsafe { *out_size = FAKE_EXTENSIONS.len() as u32 };
    if json.is_null() {
        return sys::jaal_status::JAAL_OK;
    }
    if (json_size as usize) < FAKE_EXTENSIONS.len() {
        return sys::jaal_status::JAAL_ERR_INVALID;
    }
    // SAFETY: the wrapper passes a buffer of json_size bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(
            FAKE_EXTENSIONS.as_ptr(),
            json as *mut u8,
            FAKE_EXTENSIONS.len(),
        )
    };
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_extension_set_pinned(
    _window: sys::jaal_handle,
    id: *const c_char,
    pinned: u8,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a NUL-terminated string.
    let id = unsafe { CStr::from_ptr(id) }.to_str().unwrap().to_owned();
    RECORD.with_borrow_mut(|r| r.pinned = Some((id, pinned)));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_extension_run_action(
    _tab: sys::jaal_handle,
    id: *const c_char,
    anchor: sys::jaal_rect,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a NUL-terminated string.
    let id = unsafe { CStr::from_ptr(id) }.to_str().unwrap().to_owned();
    RECORD.with_borrow_mut(|r| r.ran = Some((id, anchor)));
    sys::jaal_status::JAAL_OK
}

// Reopens one closed tab per call, like the engine, until none are left.
unsafe extern "C" fn fake_tab_restore_closed(window: sys::jaal_handle) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| {
        r.restored_closed = Some(window);
        if r.closed_tabs == 0 {
            return sys::jaal_status::JAAL_ERR_CANCELLED;
        }
        r.closed_tabs -= 1;
        sys::jaal_status::JAAL_OK
    })
}

unsafe extern "C" fn fake_window_restore_session(window: sys::jaal_handle) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| {
        if r.restored_session.is_some() {
            return sys::jaal_status::JAAL_ERR_CANCELLED;
        }
        r.restored_session = Some(window);
        sys::jaal_status::JAAL_OK
    })
}

unsafe extern "C" fn fake_tab_move(tab: sys::jaal_handle, index: i32) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.moved = Some((tab, index)));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_tab_find(
    tab: sys::jaal_handle,
    text: *const c_char,
    forward: u8,
    match_case: u8,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a NUL-terminated string.
    let text = unsafe { CStr::from_ptr(text) }.to_str().unwrap().to_owned();
    RECORD.with_borrow_mut(|r| r.found = Some((tab, text, forward, match_case)));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_set_prompt_anchor(
    window: sys::jaal_handle,
    anchor: sys::jaal_rect,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.prompt_anchor = Some((window, anchor)));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_tab_find_stop(tab: sys::jaal_handle) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.find_stopped = Some(tab));
    sys::jaal_status::JAAL_OK
}

const FAKE_DOWNLOADS: &str = r#"[{"id":7,"name":"report.pdf","host":"example.com","state":"in_progress","paused":false,"received":1048576.0,"total":4194304.0,"seconds_left":12,"dangerous":false,"can_resume":true,"file_exists":true},{"id":3,"name":"setup.exe","host":"files.example","state":"in_progress","paused":false,"received":0.0,"total":0.0,"seconds_left":-1,"dangerous":true,"can_resume":false,"file_exists":true}]"#;

unsafe extern "C" fn fake_downloads_list(
    _window: sys::jaal_handle,
    json: *mut c_char,
    json_size: u32,
    out_size: *mut u32,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a valid out pointer.
    unsafe { *out_size = FAKE_DOWNLOADS.len() as u32 };
    if json.is_null() {
        return sys::jaal_status::JAAL_OK;
    }
    if (json_size as usize) < FAKE_DOWNLOADS.len() {
        return sys::jaal_status::JAAL_ERR_INVALID;
    }
    // SAFETY: the wrapper passes a buffer of json_size bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(
            FAKE_DOWNLOADS.as_ptr(),
            json as *mut u8,
            FAKE_DOWNLOADS.len(),
        )
    };
    sys::jaal_status::JAAL_OK
}

const FAKE_SUGGESTIONS: &str = r#"{"text":"gith","done":false,"matches":[
  {"kind":"history","type":"history-url","contents":"github.com/zen-browser",
   "description":"Zen Browser","url":"https://github.com/zen-browser",
   "fill":"github.com/zen-browser","inline":"ub.com/zen-browser","default":true,
   "relevance":1410,"open_tab":true},
  {"kind":"search","type":"search-suggest","contents":"github copilot",
   "description":"","url":"https://duckduckgo.com/?q=github+copilot",
   "fill":"github copilot","inline":"","default":false,"relevance":600,
   "open_tab":false}]}"#;

unsafe extern "C" fn fake_suggest_start(
    window: sys::jaal_handle,
    text: *const c_char,
    cursor: u32,
    prevent_inline: u8,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a NUL-terminated string.
    let text = unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned();
    RECORD.with_borrow_mut(|r| r.suggested = Some((window, text, cursor, prevent_inline)));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_suggest_stop(window: sys::jaal_handle) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.suggest_stopped = Some(window));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_suggestions_list(
    _window: sys::jaal_handle,
    json: *mut c_char,
    json_size: u32,
    out_size: *mut u32,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a valid out pointer.
    unsafe { *out_size = FAKE_SUGGESTIONS.len() as u32 };
    if json.is_null() {
        return sys::jaal_status::JAAL_OK;
    }
    if (json_size as usize) < FAKE_SUGGESTIONS.len() {
        return sys::jaal_status::JAAL_ERR_INVALID;
    }
    // SAFETY: the wrapper passes a buffer of json_size bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(
            FAKE_SUGGESTIONS.as_ptr(),
            json as *mut u8,
            FAKE_SUGGESTIONS.len(),
        )
    };
    sys::jaal_status::JAAL_OK
}

const FAKE_IMPORT_SOURCES: &str = r#"{"default_browser":"chrome","last_used_browser":"arc",
 "browsers":[{"id":"chrome","name":"Chrome","data_dir":"C:\\fake\\User Data","default":true,
   "last_active":1733300000.0,"items":["bookmarks","history","search_engine"],
   "profiles":[{"dir":"Profile 1","path":"C:\\fake\\User Data\\Profile 1","name":"Work",
     "email":"work@example.com","avatar_file":"","avatar_index":26,"last_used":true,
     "last_active":1733300000.0,"bookmarks":12,"history":340,"passwords":"locked",
     "password_count":3,"app_bound_password_count":2,"problem":"locked"}]}]}"#;

const FAKE_IMPORT_STATUS: &str = r##"{"state":"done","error":"","browser":"arc","profile":"Default",
 "items":[{"item":"bookmarks","state":"done","done":2,"total":2,"skipped":1,"error":""},
          {"item":"sidebar","state":"failed","done":0,"total":-1,"error":"unreadable"}],
 "search_engine":"Kagi",
 "sidebar":{"favorites":[{"title":"Mail","url":"https://mail.example/","profile":"Default"}],
   "spaces":[{"id":"s1","title":"Work","emoji":"🌿","profile":"Default","colors":["#ff8800"],
     "intensity":0.5,"noise":null,"overlay":"grain","items":[
       {"kind":"tab","title":"Docs","url":"https://docs.example/","renamed":true},
       {"kind":"folder","title":"Reading","items":[
         {"kind":"tab","title":"Paper","url":"https://paper.example/","renamed":false}]}]}]}}"##;

fn copy_out(text: &str, json: *mut c_char, json_size: u32, out_size: *mut u32) -> sys::jaal_status {
    // SAFETY: the wrapper passes a valid out pointer.
    unsafe { *out_size = text.len() as u32 };
    if json.is_null() {
        return sys::jaal_status::JAAL_OK;
    }
    if (json_size as usize) < text.len() {
        return sys::jaal_status::JAAL_ERR_INVALID;
    }
    // SAFETY: the wrapper passes a buffer of json_size bytes.
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), json as *mut u8, text.len()) };
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_import_scan() -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.import_scans += 1);
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_import_sources(
    json: *mut c_char,
    json_size: u32,
    out_size: *mut u32,
) -> sys::jaal_status {
    if !RECORD.with_borrow(|r| r.import_sources_ready) {
        return sys::jaal_status::JAAL_ERR_CANCELLED;
    }
    copy_out(FAKE_IMPORT_SOURCES, json, json_size, out_size)
}

unsafe extern "C" fn fake_import_start(
    window: sys::jaal_handle,
    request: *const c_char,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a NUL-terminated string.
    let request = unsafe { CStr::from_ptr(request) }
        .to_string_lossy()
        .into_owned();
    RECORD.with_borrow_mut(|r| r.import_started = Some((window, request)));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_import_passwords_csv(
    window: sys::jaal_handle,
    path: *const c_char,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a NUL-terminated string.
    let path = unsafe { CStr::from_ptr(path) }
        .to_string_lossy()
        .into_owned();
    RECORD.with_borrow_mut(|r| r.import_csv = Some((window, path)));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_import_status(
    json: *mut c_char,
    json_size: u32,
    out_size: *mut u32,
) -> sys::jaal_status {
    copy_out(FAKE_IMPORT_STATUS, json, json_size, out_size)
}

unsafe extern "C" fn fake_set_default_search(
    window: sys::jaal_handle,
    engine_id: *const c_char,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a NUL-terminated engine ID.
    let engine_id = unsafe { CStr::from_ptr(engine_id) }.to_str().unwrap();
    RECORD.with_borrow_mut(|r| r.search_choice = Some((window, engine_id.into())));
    sys::jaal_status::JAAL_OK
}

unsafe extern "C" fn fake_tab_open_typed(
    window: sys::jaal_handle,
    url: *const c_char,
    foreground: u8,
    out: *mut sys::jaal_handle,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.typed_tab_window = Some(window));
    // SAFETY: the wrapper passes the same arguments as fake_tab_open.
    unsafe { fake_tab_open(window, url, foreground, out) }
}

unsafe extern "C" fn fake_search_url(
    window: sys::jaal_handle,
    query: *const c_char,
    json: *mut c_char,
    size: u32,
    written: *mut u32,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a NUL-terminated query.
    let query = unsafe { CStr::from_ptr(query) }.to_str().unwrap();
    RECORD.with_borrow_mut(|r| r.search_query = Some((window, query.into())));
    copy_out(
        r#""https://duckduckgo.com/?q=space+jam""#,
        json,
        size,
        written,
    )
}

unsafe extern "C" fn fake_download_act(
    window: sys::jaal_handle,
    id: u32,
    action: sys::jaal_download_action,
) -> sys::jaal_status {
    RECORD.with_borrow_mut(|r| r.download_act = Some((window, id, action)));
    sys::jaal_status::JAAL_OK
}

const FAKE_PROFILE: &str = r"C:\Users\someone\jaal\Default";

unsafe extern "C" fn fake_window_profile_dir(
    _window: sys::jaal_handle,
    path: *mut c_char,
    path_size: u32,
    out_size: *mut u32,
) -> sys::jaal_status {
    // SAFETY: the wrapper passes a valid out pointer.
    unsafe { *out_size = FAKE_PROFILE.len() as u32 };
    if path.is_null() {
        return sys::jaal_status::JAAL_OK;
    }
    if (path_size as usize) < FAKE_PROFILE.len() {
        return sys::jaal_status::JAAL_ERR_INVALID;
    }
    // SAFETY: the wrapper passes a buffer of path_size bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(FAKE_PROFILE.as_ptr(), path as *mut u8, FAKE_PROFILE.len())
    };
    sys::jaal_status::JAAL_OK
}

fn fake_table(abi_major: u32) -> &'static sys::jaal_engine_api {
    Box::leak(Box::new(sys::jaal_engine_api {
        struct_size: std::mem::size_of::<sys::jaal_engine_api>() as u32,
        abi_major,
        abi_minor: sys::JAAL_ENGINE_ABI_MINOR,
        set_event_sink: Some(fake_set_event_sink),
        window_create: Some(fake_window_create),
        window_close: Some(fake_window_close),
        tab_open: Some(fake_tab_open),
        set_shortcut_filter: Some(fake_set_shortcut_filter),
        window_set_page_placement: Some(fake_set_page_placement),
        window_attach_view: Some(fake_attach_view),
        window_set_state: Some(fake_set_state),
        window_create_with: Some(fake_window_create_with),
        window_set_style: Some(fake_set_style),
        tab_navigate: Some(fake_tab_navigate),
        image_copy: Some(fake_image_copy),
        extensions_list: Some(fake_extensions_list),
        extension_set_pinned: Some(fake_extension_set_pinned),
        extension_run_action: Some(fake_extension_run_action),
        tab_restore_closed: Some(fake_tab_restore_closed),
        window_restore_session: Some(fake_window_restore_session),
        tab_move: Some(fake_tab_move),
        window_profile_dir: Some(fake_window_profile_dir),
        tab_find: Some(fake_tab_find),
        tab_find_stop: Some(fake_tab_find_stop),
        window_set_prompt_anchor: Some(fake_set_prompt_anchor),
        downloads_list: Some(fake_downloads_list),
        download_act: Some(fake_download_act),
        tab_command: Some(fake_tab_command),
        window_confirm_close: Some(fake_window_confirm_close),
        suggest_start: Some(fake_suggest_start),
        suggest_stop: Some(fake_suggest_stop),
        suggestions_list: Some(fake_suggestions_list),
        import_scan: Some(fake_import_scan),
        import_sources: Some(fake_import_sources),
        import_start: Some(fake_import_start),
        import_passwords_csv: Some(fake_import_passwords_csv),
        import_status: Some(fake_import_status),
        set_default_search: Some(fake_set_default_search),
        tab_open_typed: Some(fake_tab_open_typed),
        search_url: Some(fake_search_url),
        ..Default::default()
    }))
}

static mut TABLE: *const sys::jaal_engine_api = std::ptr::null();

unsafe extern "C" fn fake_get_api(abi_major: u32, struct_size: u32) -> *const sys::jaal_engine_api {
    assert_eq!(abi_major, ABI_MAJOR);
    assert_eq!(
        struct_size as usize,
        std::mem::size_of::<sys::jaal_engine_api>()
    );
    // SAFETY: set under LOCK before each call.
    unsafe { TABLE }
}

fn engine_with(table: *const sys::jaal_engine_api) -> Result<Engine, Error> {
    // SAFETY: tests hold LOCK while TABLE is written and read.
    unsafe {
        TABLE = table;
        Engine::from_get_api(Some(fake_get_api))
    }
}

fn reset() -> std::sync::MutexGuard<'static, ()> {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    RECORD.with_borrow_mut(|r| *r = Record::default());
    guard
}

#[test]
fn engine_that_refuses_the_abi_is_unsupported() {
    let _guard = reset();
    assert_eq!(
        engine_with(std::ptr::null()).err(),
        Some(Error::Unsupported)
    );
}

#[test]
fn engine_with_another_major_is_unsupported() {
    let _guard = reset();
    assert_eq!(
        engine_with(fake_table(ABI_MAJOR + 1)).err(),
        Some(Error::Unsupported)
    );
}

#[test]
fn setup_selects_a_search_engine_and_the_address_bar_uses_it() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();
    engine.set_default_search(window, "ddg").unwrap();
    assert_eq!(
        engine.search_url(window, "space jam").unwrap(),
        "https://duckduckgo.com/?q=space+jam"
    );
    let url = "https://example.test/typed";
    let tab = engine.open_typed_tab(window, url, true).unwrap();
    assert_eq!(tab.0.slot, 9);
    RECORD.with_borrow(|r| {
        assert_eq!(r.search_choice, Some((window.0, "ddg".into())));
        assert_eq!(r.search_query, Some((window.0, "space jam".into())));
        assert_eq!(r.typed_tab_window, Some(window.0));
        assert_eq!(r.opened_url.as_deref(), Some(url));
        assert_eq!(r.opened_foreground, Some(1));
    });
}

#[test]
fn abi_1_14_keeps_restored_tabs_and_requires_1_15_for_overlays() {
    unsafe extern "C" fn restore(
        _window: sys::jaal_handle,
        _url: *const c_char,
        _title: *const c_char,
        out: *mut sys::jaal_handle,
    ) -> sys::jaal_status {
        // SAFETY: open_restored_tab supplies writable handle storage.
        unsafe {
            out.write(sys::jaal_handle {
                slot: 41,
                generation: 2,
            })
        };
        sys::jaal_status::JAAL_OK
    }

    unsafe extern "C" fn attach(_window: sys::jaal_handle, _view: *mut c_void) -> sys::jaal_status {
        sys::jaal_status::JAAL_OK
    }

    let _guard = reset();
    let prefix = std::mem::offset_of!(sys::jaal_engine_api, window_attach_overlay);
    let mut table = *fake_table(ABI_MAJOR);
    table.abi_minor = 14;
    table.struct_size = prefix as u32;
    table.tab_open_restored = Some(restore);
    table.window_attach_overlay = Some(attach);

    let mut old_table = vec![0_usize; prefix / std::mem::size_of::<usize>()];
    // SAFETY: the destination holds the complete pointer-aligned 1.14 table.
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&raw const table).cast::<u8>(),
            old_table.as_mut_ptr().cast::<u8>(),
            prefix,
        );
    }
    let older = engine_with(old_table.as_ptr().cast()).unwrap();
    let browser = older.create_window().unwrap();
    let view = NativeView::from_raw(std::ptr::null_mut());
    assert_eq!(
        older.open_restored_tab(browser, "https://example.test/", "Example"),
        Ok(Tab(sys::jaal_handle {
            slot: 41,
            generation: 2
        }))
    );
    assert!(!older.supports_overlay());
    assert_eq!(older.attach_overlay(browser, view), Err(Error::Unsupported));

    // A table long enough to hold the overlay callback must also advertise 1.15.
    table.struct_size = std::mem::size_of_val(&table) as u32;
    let padded = engine_with(Box::leak(Box::new(table))).unwrap();
    assert_eq!(
        padded.attach_overlay(browser, view),
        Err(Error::Unsupported)
    );
    table.abi_minor = 15;
    let current = engine_with(Box::leak(Box::new(table))).unwrap();
    assert_eq!(current.attach_overlay(browser, view), Ok(()));
}

#[test]
fn browser_service_is_gated_and_delivers_a_json_reply() {
    type Pending = (sys::jaal_browser_reply, *mut c_void);
    thread_local! {
        static PENDING: std::cell::Cell<Option<Pending>> = const { std::cell::Cell::new(None) };
    }
    unsafe extern "C" fn start(_tab: sys::jaal_handle, out: *mut u64) -> sys::jaal_status {
        // SAFETY: browser_lease_start supplies writable epoch storage.
        unsafe { out.write(41) };
        sys::jaal_status::JAAL_OK
    }
    unsafe extern "C" fn snapshot(
        _tab: sys::jaal_handle,
        epoch: u64,
        reply: sys::jaal_browser_reply,
        context: *mut c_void,
    ) -> sys::jaal_status {
        if epoch != 41 {
            return sys::jaal_status::JAAL_ERR_GONE;
        }
        PENDING.set(Some((reply, context)));
        sys::jaal_status::JAAL_OK
    }

    let _guard = reset();
    let mut table = *fake_table(ABI_MAJOR);
    table.abi_minor = 15;
    table.browser_lease_start = Some(start);
    table.browser_snapshot = Some(snapshot);
    let tab = Tab(sys::jaal_handle {
        slot: 5,
        generation: 9,
    });
    let older = engine_with(Box::leak(Box::new(table))).unwrap();
    assert_eq!(older.browser_lease_start(tab), Err(Error::Unsupported));

    table.abi_minor = 16;
    let engine = engine_with(Box::leak(Box::new(table))).unwrap();
    let lease = engine.browser_lease_start(tab).unwrap();
    assert_eq!(lease, BrowserLease { tab, epoch: 41 });
    let observed = std::rc::Rc::new(std::cell::RefCell::new(None));
    let browser_reply = observed.clone();
    engine
        .browser_snapshot(lease, move |result| {
            *browser_reply.borrow_mut() = Some(result)
        })
        .unwrap();
    assert!(observed.borrow().is_none());
    let (reply, context) = PENDING.take().unwrap();
    // SAFETY: this is the pending callback and a live C string for its reply.
    unsafe {
        reply.unwrap()(
            context,
            sys::jaal_status::JAAL_OK,
            c"{\"nodes\":[]}".as_ptr(),
        );
    }
    assert_eq!(
        *observed.borrow(),
        Some(Ok(serde_json::json!({"nodes": []})))
    );
    assert_eq!(
        engine.browser_snapshot(BrowserLease { tab, epoch: 40 }, |_| panic!(
            "stale callback"
        )),
        Err(Error::Gone),
    );
    assert!(PENDING.take().is_none());
}

#[test]
fn browser_screenshot_preserves_old_tables_and_decodes_png() {
    unsafe extern "C" fn screenshot(
        _tab: sys::jaal_handle,
        epoch: u64,
        reply: sys::jaal_browser_reply,
        context: *mut c_void,
    ) -> sys::jaal_status {
        if epoch != 3 {
            return sys::jaal_status::JAAL_ERR_GONE;
        }
        // SAFETY: the caller supplied its live callback context.
        unsafe {
            reply.unwrap()(
                context,
                sys::jaal_status::JAAL_OK,
                c"{\"png\":\"iVBORw0KGgo=\"}".as_ptr(),
            );
        }
        sys::jaal_status::JAAL_OK
    }

    let _guard = reset();
    let table = sys::jaal_engine_api {
        abi_minor: 21,
        browser_screenshot: Some(screenshot),
        ..*fake_table(ABI_MAJOR)
    };
    let tab = Tab(sys::jaal_handle {
        slot: 4,
        generation: 2,
    });
    let old = engine_with(Box::leak(Box::new(sys::jaal_engine_api {
        abi_minor: 20,
        struct_size: std::mem::offset_of!(sys::jaal_engine_api, browser_screenshot) as u32,
        ..table
    })))
    .unwrap();
    let lease = BrowserLease { tab, epoch: 3 };
    assert_eq!(
        old.browser_screenshot(lease, |_| panic!("unsupported callback")),
        Err(Error::Unsupported),
    );
    let engine = engine_with(Box::leak(Box::new(table))).unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    assert_eq!(
        engine.browser_screenshot(lease, move |result| send.send(result).unwrap()),
        Ok(()),
    );
    assert_eq!(receive.try_recv(), Ok(Ok("iVBORw0KGgo=".into())));
    assert_eq!(
        engine.browser_screenshot(BrowserLease { tab, epoch: 2 }, |_| panic!("stale callback")),
        Err(Error::Gone),
    );
}

#[test]
fn browser_lease_event_requires_the_abi_and_full_field() {
    let tab = Tab(sys::jaal_handle {
        slot: 8,
        generation: 2,
    });
    let mut event = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_BROWSER_LEASE_PAUSED,
        tab: tab.raw(),
        lease_epoch: 71,
        ..Default::default()
    };
    // SAFETY: the raw test event is fully allocated and has no string pointers.
    unsafe {
        assert_eq!(
            event_from_raw_for_abi(&event, 16),
            Event::BrowserLeasePaused(BrowserLease { tab, epoch: 71 })
        );
        assert_eq!(
            event_from_raw_for_abi(&event, 15),
            Event::Unknown(event.kind.0)
        );
        event.struct_size = std::mem::offset_of!(sys::jaal_event, lease_epoch) as u32;
        assert_eq!(
            event_from_raw_for_abi(&event, 16),
            Event::Unknown(event.kind.0)
        );
    }
}

#[cfg(feature = "mock")]
#[test]
fn browser_service_requires_chromium() {
    let (mock, _) = mock::MockEngine::new();
    let tab = Tab(sys::jaal_handle {
        slot: 1,
        generation: 1,
    });
    let lease = BrowserLease { tab, epoch: 1 };
    let engine = mock.engine();
    assert_eq!(engine.browser_lease_start(tab), Err(Error::NotInMock));
    assert_eq!(engine.browser_lease_end(lease), Err(Error::NotInMock));
    assert_eq!(
        engine.browser_snapshot(lease, |_| {}),
        Err(Error::NotInMock)
    );
    assert_eq!(
        engine.browser_act(lease, &serde_json::json!([]), |_| {}),
        Err(Error::NotInMock)
    );
}

#[test]
fn abi_1_19_keeps_composer_and_requires_1_20_for_site_autoplay() {
    unsafe extern "C" fn refresh(_window: sys::jaal_handle) -> sys::jaal_status {
        sys::jaal_status::JAAL_OK
    }

    unsafe extern "C" fn site_autoplay(
        _window: sys::jaal_handle,
        url: *const c_char,
        out: *mut u8,
    ) -> sys::jaal_status {
        // SAFETY: the getter supplies a C string and writable output storage.
        unsafe {
            out.write(u8::from(
                CStr::from_ptr(url).to_bytes() == b"https://example.test/",
            ));
        }
        sys::jaal_status::JAAL_OK
    }

    let _guard = reset();
    let mut table = *fake_table(ABI_MAJOR);
    table.window_refresh_composer = Some(refresh);
    table.get_site_autoplay = Some(site_autoplay);
    table.abi_minor = 19;
    table.struct_size = std::mem::offset_of!(sys::jaal_engine_api, get_site_autoplay) as u32;
    let old = engine_with(&raw const table).unwrap();
    let window = old.create_window().unwrap();
    let url = "https://example.test/";
    assert_eq!(old.refresh_composer(window), Ok(()));
    assert_eq!(old.site_autoplay(window, url), Err(Error::Unsupported));

    table.struct_size = std::mem::size_of_val(&table) as u32;
    let padded = engine_with(Box::leak(Box::new(table))).unwrap();
    assert_eq!(padded.site_autoplay(window, url), Err(Error::Unsupported));

    table.abi_minor = 20;
    let engine = engine_with(Box::leak(Box::new(table))).unwrap();
    assert_eq!(engine.site_autoplay(window, url), Ok(true));
}

#[test]
fn abi_1_13_keeps_address_bar_calls_without_the_restored_tab_call() {
    let _guard = reset();
    let prefix = std::mem::offset_of!(sys::jaal_engine_api, tab_open_restored);
    let mut table = *fake_table(ABI_MAJOR);
    table.struct_size = prefix as u32;
    table.abi_minor = 13;
    let mut old_table = vec![0_usize; prefix / std::mem::size_of::<usize>()];
    // SAFETY: the allocation has room for the full, pointer-aligned 1.13 table.
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&raw const table).cast::<u8>(),
            old_table.as_mut_ptr().cast::<u8>(),
            prefix,
        );
    }
    let engine = engine_with(old_table.as_ptr().cast()).unwrap();
    let window = engine.create_window().unwrap();
    engine.set_default_search(window, "ddg").unwrap();
    assert_eq!(
        engine.search_url(window, "space jam").unwrap(),
        "https://duckduckgo.com/?q=space+jam"
    );
    assert_eq!(
        engine.open_restored_tab(window, "https://example.test/", "Example"),
        Err(Error::Unsupported)
    );
}

#[test]
fn abi_1_12_keeps_import_and_reports_the_new_address_calls_unavailable() {
    let _guard = reset();
    let prefix = std::mem::offset_of!(sys::jaal_engine_api, set_default_search);
    let mut table = *fake_table(ABI_MAJOR);
    table.struct_size = prefix as u32;
    table.abi_minor = 12;
    let mut old_table = vec![0_usize; prefix / std::mem::size_of::<usize>()];
    // SAFETY: the old table holds the entire pointer-aligned 1.12 prefix.
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&raw const table).cast::<u8>(),
            old_table.as_mut_ptr().cast::<u8>(),
            prefix,
        );
    }
    let engine = engine_with(old_table.as_ptr().cast()).unwrap();
    let window = engine.create_window().unwrap();
    assert!(engine.supports_import());
    engine.scan_imports().unwrap();
    assert_eq!(
        engine.set_default_search(window, "ddg"),
        Err(Error::Unsupported)
    );
    assert_eq!(
        engine.open_typed_tab(window, "https://example.test/", true),
        Err(Error::Unsupported)
    );
    assert_eq!(
        engine.search_url(window, "space jam"),
        Err(Error::Unsupported)
    );
}

#[test]
fn abi_1_11_can_open_a_window_and_reports_import_unavailable() {
    let _guard = reset();
    let prefix = std::mem::offset_of!(sys::jaal_engine_api, import_scan);
    let mut table = *fake_table(ABI_MAJOR);
    table.struct_size = prefix as u32;
    table.abi_minor = 11;
    let mut old_table = vec![0_usize; prefix / std::mem::size_of::<usize>()];
    // SAFETY: the old table has room for the full, pointer-aligned 1.11 prefix.
    unsafe {
        std::ptr::copy_nonoverlapping(
            (&raw const table).cast::<u8>(),
            old_table.as_mut_ptr().cast::<u8>(),
            prefix,
        );
    }
    let engine = engine_with(old_table.as_ptr().cast()).unwrap();
    assert!(engine.create_window().is_ok());
    assert!(!engine.supports_import());
    assert_eq!(engine.scan_imports(), Err(Error::Unsupported));
}

#[test]
fn open_tab_passes_url_and_foreground_and_returns_the_engines_handle() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();
    assert_eq!(
        window,
        Window(sys::jaal_handle {
            slot: 3,
            generation: 7
        })
    );

    let tab = engine
        .open_tab(window, "https://example.com/a?b=c", true)
        .unwrap();

    assert_eq!(
        tab,
        Tab(sys::jaal_handle {
            slot: 9,
            generation: 1
        })
    );
    RECORD.with_borrow(|r| {
        assert_eq!(r.opened_url.as_deref(), Some("https://example.com/a?b=c"));
        assert_eq!(r.opened_foreground, Some(1));
    });
}

#[test]
fn url_with_a_nul_is_invalid_and_never_reaches_the_engine() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();

    assert_eq!(
        engine.open_tab(window, "https://a\0b", false),
        Err(Error::Invalid)
    );
    RECORD.with_borrow(|r| assert_eq!(r.open_calls, 0));
}

#[test]
fn engine_status_codes_become_errors() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();

    RECORD.with_borrow_mut(|r| r.close_status = sys::jaal_status::JAAL_ERR_GONE.0);
    assert_eq!(engine.close_window(window), Err(Error::Gone));

    RECORD.with_borrow_mut(|r| r.close_status = 42);
    assert_eq!(engine.close_window(window), Err(Error::Unknown(42)));

    RECORD.with_borrow_mut(|r| r.close_status = sys::jaal_status::JAAL_OK.0);
    assert_eq!(engine.close_window(window), Ok(()));
}

#[test]
fn calls_missing_from_the_table_are_unsupported() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    assert_eq!(engine.quit(), Err(Error::Unsupported));
}

#[test]
fn events_reach_the_handler_with_their_strings_copied() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let sink_seen = seen.clone();
    engine
        .on_event(move |event| sink_seen.borrow_mut().push(event))
        .unwrap();

    let (sink, user_data) =
        RECORD.with_borrow(|r| (r.sink.unwrap(), r.sink_user_data as *mut c_void));
    let url = CString::new("https://example.com/").unwrap();
    let title = CString::new("Example Domain").unwrap();
    let state = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_STATE,
        window: sys::jaal_handle {
            slot: 3,
            generation: 7,
        },
        tab: sys::jaal_handle {
            slot: 9,
            generation: 1,
        },
        url: url.as_ptr(),
        title: title.as_ptr(),
        loading: 1,
        active: 1,
        can_go_back: 1,
        audible: 1,
        ..Default::default()
    };
    let removed = sys::jaal_event {
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_REMOVED,
        tab: sys::jaal_handle {
            slot: 9,
            generation: 1,
        },
        ..Default::default()
    };
    let future = sys::jaal_event {
        kind: sys::jaal_event_kind(77),
        ..Default::default()
    };
    // SAFETY: the events and their strings are valid for each call, as the
    // engine guarantees.
    unsafe {
        sink(user_data, &state);
        sink(user_data, &removed);
        sink(user_data, &future);
    }
    drop((url, title));

    assert_eq!(
        *seen.borrow(),
        vec![
            Event::TabState(TabState {
                window: Some(Window(sys::jaal_handle {
                    slot: 3,
                    generation: 7
                })),
                tab: Tab(sys::jaal_handle {
                    slot: 9,
                    generation: 1
                }),
                url: "https://example.com/".into(),
                title: "Example Domain".into(),
                loading: true,
                active: true,
                can_go_back: true,
                can_go_forward: false,
                favicon: None,
                index: None,
                audible: true,
                muted: false,
                zoom_percent: 100,
                crash: Crash::None,
            }),
            Event::TabRemoved {
                tab: Tab(sys::jaal_handle {
                    slot: 9,
                    generation: 1
                }),
                window_closing: false,
                closed_before_commit: false,
            },
            Event::Unknown(77),
        ]
    );
}

#[test]
fn audio_flags_require_abi_1_9_even_when_the_old_event_is_the_same_size() {
    let _guard = reset();
    let old_size = std::mem::offset_of!(sys::jaal_event, audible)
        .next_multiple_of(std::mem::align_of::<sys::jaal_event>());
    // The padded 1.8 event is as long as the 1.9 event, which ends where
    // 1.10's fields start.
    assert_eq!(
        old_size,
        std::mem::offset_of!(sys::jaal_event, zoom_percent)
    );
    let state = sys::jaal_event {
        struct_size: old_size as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_STATE,
        // Nonzero bytes where the older engine has padding.
        audible: 1,
        muted: 1,
        ..Default::default()
    };
    let short = sys::jaal_event {
        struct_size: std::mem::offset_of!(sys::jaal_event, audible) as u32,
        ..state
    };
    for (abi_minor, raw, expected) in [(8, state, false), (9, state, true), (9, short, false)] {
        let table = Box::leak(Box::new(sys::jaal_engine_api {
            abi_minor,
            ..*fake_table(ABI_MAJOR)
        }));
        let engine = engine_with(table).unwrap();
        let seen = std::rc::Rc::new(RefCell::new(None));
        let output = seen.clone();
        engine
            .on_event(move |event| *output.borrow_mut() = Some(event))
            .unwrap();
        let (sink, user_data) =
            RECORD.with_borrow(|r| (r.sink.unwrap(), r.sink_user_data as *mut c_void));
        // SAFETY: the event stays valid until the callback returns.
        unsafe { sink(user_data, &raw) };
        let Some(Event::TabState(state)) = seen.take() else {
            panic!("expected a tab state");
        };
        assert_eq!((state.audible, state.muted), (expected, expected));
    }
}

#[test]
fn a_sidebar_placement_reaches_the_engine_with_unset_fields_as_jaal_auto() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();

    // The page beside a 236 DIP sidebar, inside an 8 DIP frame.
    engine
        .set_page_placement(window, Placement::inset(236, 8, 8, 8))
        .unwrap();

    // JAAL_AUTO is INT32_MIN in jaal_engine.h.
    assert_eq!(
        RECORD.with_borrow(|r| r.page_placement),
        Some(sys::jaal_placement {
            left: 236,
            top: 8,
            right: 8,
            bottom: 8,
            width: i32::MIN,
            height: i32::MIN,
        })
    );
}

#[test]
fn attach_view_passes_the_view_and_every_option() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();
    let options = ViewOptions {
        placement: Placement {
            left: Some(236),
            right: Some(8),
            top: Some(40),
            width: Some(668),
            height: Some(400),
            bottom: None,
        },
        visible: true,
        backdrop_blur: 28.,
        backdrop_inset: 64,
        backdrop_corner_radius: 12.,
    };

    engine
        .attach_view(window, NativeView::from_raw(0x1234 as *mut c_void), options)
        .unwrap();

    assert_eq!(
        RECORD.with_borrow(|r| r.attached_view),
        Some((
            0x1234,
            sys::jaal_view_options {
                struct_size: std::mem::size_of::<sys::jaal_view_options>() as u32,
                placement: sys::jaal_placement {
                    left: 236,
                    top: 40,
                    right: 8,
                    bottom: i32::MIN,
                    width: 668,
                    height: 400,
                },
                visible: 1,
                backdrop_blur: 28.,
                backdrop_inset: 64,
                backdrop_corner_radius: 12.,
            }
        ))
    );
}

#[test]
fn the_shortcut_filter_answers_the_engine_for_each_key() {
    fn ctrl_t_only(key: Key) -> bool {
        key == Key {
            code: 0x54,
            shift: false,
            ctrl: true,
            alt: false,
            meta: false,
        }
    }
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();

    engine.set_shortcut_filter(ctrl_t_only).unwrap();

    let (filter, user_data) =
        RECORD.with_borrow(|r| (r.filter.unwrap(), r.filter_user_data as *mut c_void));
    // SAFETY: the engine calls the filter with the user data it was given.
    unsafe {
        assert_eq!(filter(user_data, 0x54, sys::JAAL_MOD_CTRL), 1);
        assert_eq!(filter(user_data, 0x54, 0), 0);
        assert_eq!(
            filter(user_data, 0x54, sys::JAAL_MOD_CTRL | sys::JAAL_MOD_SHIFT),
            0
        );
        assert_eq!(filter(user_data, 0x4b, sys::JAAL_MOD_CTRL), 0);
    }
}

#[test]
fn set_window_state_passes_the_state() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();

    engine
        .set_window_state(window, WindowState::Fullscreen)
        .unwrap();

    assert_eq!(
        RECORD.with_borrow(|r| r.window_state),
        Some(sys::jaal_window_state::JAAL_WINDOW_FULLSCREEN)
    );
}

#[test]
fn key_and_window_state_events_are_decoded() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let sink_seen = seen.clone();
    engine
        .on_event(move |event| sink_seen.borrow_mut().push(event))
        .unwrap();
    let (sink, user_data) =
        RECORD.with_borrow(|r| (r.sink.unwrap(), r.sink_user_data as *mut c_void));
    let window = sys::jaal_handle {
        slot: 3,
        generation: 7,
    };
    let size = std::mem::size_of::<sys::jaal_event>() as u32;
    let key = sys::jaal_event {
        struct_size: size,
        kind: sys::jaal_event_kind::JAAL_EVENT_KEY,
        window,
        key_code: 0x4b,
        modifiers: sys::JAAL_MOD_CTRL | sys::JAAL_MOD_SHIFT,
        key_reserved: 1,
        ..Default::default()
    };
    let state = sys::jaal_event {
        struct_size: size,
        kind: sys::jaal_event_kind::JAAL_EVENT_WINDOW_STATE,
        window,
        window_active: 1,
        window_state: sys::jaal_window_state::JAAL_WINDOW_MAXIMIZED,
        client_width: 1440,
        client_height: 860,
        scale: 2.,
        ..Default::default()
    };
    // What a 1.0 engine would send: too short to hold the 1.1 fields.
    let short = sys::jaal_event {
        struct_size: std::mem::offset_of!(sys::jaal_event, key_code) as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_KEY,
        ..Default::default()
    };
    // SAFETY: the events are valid for each call.
    unsafe {
        sink(user_data, &key);
        sink(user_data, &state);
        sink(user_data, &short);
    }

    assert_eq!(
        *seen.borrow(),
        vec![
            Event::Key {
                window: Some(Window(window)),
                key: Key {
                    code: 0x4b,
                    shift: true,
                    ctrl: true,
                    alt: false,
                    meta: false,
                },
                reserved: true,
            },
            Event::WindowState(WindowInfo {
                window: Window(window),
                state: WindowState::Maximized,
                active: true,
                client_width: 1440,
                client_height: 860,
                scale: 2.,
            }),
            Event::Unknown(sys::jaal_event_kind::JAAL_EVENT_KEY.0),
        ]
    );
}

#[test]
fn a_frameless_window_is_asked_for_and_its_handle_returned() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();

    let window = engine
        .create_window_with(WindowOptions { frameless: true })
        .unwrap();

    assert_eq!(
        window,
        Window(sys::jaal_handle {
            slot: 4,
            generation: 2
        })
    );
    assert_eq!(
        RECORD.with_borrow(|r| r.window_options),
        Some(sys::jaal_window_options {
            struct_size: std::mem::size_of::<sys::jaal_window_options>() as u32,
            frameless: 1,
        })
    );
}

#[test]
fn set_window_style_passes_every_color_and_size() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();

    engine
        .set_window_style(
            window,
            WindowStyle {
                background_top: 0xffed_e9e2,
                background_bottom: 0xffe4_dfd5,
                page_corner_radius: 10.,
                page_shadow_color: 0x1f3d_3526,
                page_shadow_blur: 10.,
                page_shadow_offset_y: 2.,
                page_outline_color: 0x293d_3526,
            },
        )
        .unwrap();

    assert_eq!(
        RECORD.with_borrow(|r| r.window_style),
        Some(sys::jaal_window_style {
            struct_size: std::mem::size_of::<sys::jaal_window_style>() as u32,
            background_top: 0xffed_e9e2,
            background_bottom: 0xffe4_dfd5,
            page_corner_radius: 10.,
            page_shadow_color: 0x1f3d_3526,
            page_shadow_blur: 10.,
            page_shadow_offset_y: 2.,
            page_outline_color: 0x293d_3526,
        })
    );
}

#[test]
fn navigate_passes_the_action_and_reports_a_tab_with_nowhere_to_go() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();
    let tab = engine
        .open_tab(window, "https://example.com/", true)
        .unwrap();

    assert_eq!(engine.navigate(tab, NavAction::Reload), Ok(()));
    assert_eq!(
        RECORD.with_borrow(|r| r.nav_action),
        Some(sys::jaal_nav_action::JAAL_NAV_RELOAD)
    );

    // What the engine answers for Back on a tab with no history.
    RECORD.with_borrow_mut(|r| r.nav_status = sys::jaal_status::JAAL_ERR_INVALID.0);
    assert_eq!(engine.navigate(tab, NavAction::Back), Err(Error::Invalid));
    assert_eq!(
        RECORD.with_borrow(|r| r.nav_action),
        Some(sys::jaal_nav_action::JAAL_NAV_BACK)
    );
}

#[test]
fn a_tab_event_carries_its_favicon_id_and_an_older_engine_none() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let sink_seen = seen.clone();
    engine
        .on_event(move |event| sink_seen.borrow_mut().push(event))
        .unwrap();
    let (sink, user_data) =
        RECORD.with_borrow(|r| (r.sink.unwrap(), r.sink_user_data as *mut c_void));
    let tab = sys::jaal_handle {
        slot: 9,
        generation: 1,
    };
    let with_icon = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_STATE,
        tab,
        favicon: 5,
        ..Default::default()
    };
    let without_icon = sys::jaal_event {
        favicon: 0,
        ..with_icon
    };
    // What a 1.1 engine sends: its struct ended where `favicon` starts, so
    // whatever sits there isn't an image ID.
    let from_1_1 = sys::jaal_event {
        struct_size: std::mem::offset_of!(sys::jaal_event, favicon) as u32,
        can_go_back: 1,
        ..with_icon
    };
    // SAFETY: the events are valid for each call.
    unsafe {
        sink(user_data, &with_icon);
        sink(user_data, &without_icon);
        sink(user_data, &from_1_1);
    }

    let favicons: Vec<_> = seen
        .borrow()
        .iter()
        .map(|event| match event {
            Event::TabState(state) => (state.favicon, state.can_go_back),
            other => panic!("expected a tab state, got {other:?}"),
        })
        .collect();
    assert_eq!(
        favicons,
        vec![(Some(ImageId(5)), false), (None, false), (None, true)]
    );
}

#[test]
fn copy_image_returns_the_engines_pixels_and_gone_for_a_replaced_id() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();

    assert_eq!(
        engine.copy_image(ImageId(5)),
        Ok(Image {
            width: 2,
            height: 1,
            bgra: FAKE_IMAGE.to_vec(),
        })
    );
    assert_eq!(engine.copy_image(ImageId(6)), Err(Error::Gone));
}

#[test]
fn extensions_come_back_decoded_with_a_zero_icon_as_none() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let tab = Tab(sys::jaal_handle {
        slot: 9,
        generation: 1,
    });

    assert_eq!(
        engine.extensions(tab),
        Ok(vec![
            Extension {
                id: "cjpalhdlnbpafiamejdnhcphjbkeiagm".into(),
                name: "uBlock Origin".into(),
                title: "uBlock Origin".into(),
                badge: "12".into(),
                badge_color: "#d93025".into(),
                pinned: true,
                enabled: true,
                icon: Some(ImageId(7)),
            },
            Extension {
                id: "eimadpbcbfnmbkopoojfekhnkhdbieeh".into(),
                name: "Dark Reader".into(),
                title: "Dark Reader".into(),
                badge: String::new(),
                badge_color: "#000000".into(),
                pinned: false,
                enabled: false,
                icon: None,
            },
        ])
    );
}

#[test]
fn pinning_and_running_an_extension_pass_its_id_and_the_buttons_rectangle() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();
    let tab = Tab(sys::jaal_handle {
        slot: 9,
        generation: 1,
    });

    engine
        .set_extension_pinned(window, "eimadpbcbfnmbkopoojfekhnkhdbieeh", true)
        .unwrap();
    engine
        .run_extension_action(
            tab,
            "cjpalhdlnbpafiamejdnhcphjbkeiagm",
            Rect {
                x: 190,
                y: 50,
                width: 22,
                height: 22,
            },
        )
        .unwrap();

    RECORD.with_borrow(|r| {
        assert_eq!(
            r.pinned,
            Some(("eimadpbcbfnmbkopoojfekhnkhdbieeh".into(), 1))
        );
        assert_eq!(
            r.ran,
            Some((
                "cjpalhdlnbpafiamejdnhcphjbkeiagm".into(),
                sys::jaal_rect {
                    x: 190,
                    y: 50,
                    width: 22,
                    height: 22,
                }
            ))
        );
    });
}

#[test]
fn an_extensions_changed_event_is_decoded() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let sink_seen = seen.clone();
    engine
        .on_event(move |event| sink_seen.borrow_mut().push(event))
        .unwrap();
    let (sink, user_data) =
        RECORD.with_borrow(|r| (r.sink.unwrap(), r.sink_user_data as *mut c_void));
    let changed = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_EXTENSIONS_CHANGED,
        ..Default::default()
    };
    // SAFETY: the event is valid for the call.
    unsafe { sink(user_data, &changed) };

    assert_eq!(*seen.borrow(), vec![Event::ExtensionsChanged]);
}

#[test]
fn reopening_closed_tabs_passes_the_window_until_none_are_left() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();
    RECORD.with_borrow_mut(|r| r.closed_tabs = 1);

    assert_eq!(engine.restore_closed_tab(window), Ok(()));
    assert_eq!(engine.restore_closed_tab(window), Err(Error::Cancelled));
    RECORD.with_borrow(|r| assert_eq!(r.restored_closed, Some(window.0)));
}

#[test]
fn a_session_restores_into_the_window_once() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();

    assert_eq!(engine.restore_session(window), Ok(()));
    assert_eq!(engine.restore_session(window), Err(Error::Cancelled));
    RECORD.with_borrow(|r| assert_eq!(r.restored_session, Some(window.0)));
}

#[test]
fn a_session_restored_event_names_its_window() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let sink_seen = seen.clone();
    engine
        .on_event(move |event| sink_seen.borrow_mut().push(event))
        .unwrap();
    let (sink, user_data) =
        RECORD.with_borrow(|r| (r.sink.unwrap(), r.sink_user_data as *mut c_void));
    let window = sys::jaal_handle {
        slot: 1,
        generation: 4,
    };
    let restored = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_SESSION_RESTORED,
        window,
        ..Default::default()
    };
    // SAFETY: the event is valid for the call.
    unsafe { sink(user_data, &restored) };

    assert_eq!(*seen.borrow(), vec![Event::SessionRestored(Window(window))]);
}

#[test]
fn move_tab_passes_the_index_and_profile_dir_returns_the_engines_path() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();
    let tab = Tab(sys::jaal_handle {
        slot: 3,
        generation: 2,
    });

    engine.move_tab(tab, 4).unwrap();

    RECORD.with_borrow(|r| assert_eq!(r.moved, Some((tab.0, 4))));
    assert_eq!(
        engine.profile_dir(window).unwrap(),
        std::path::PathBuf::from(FAKE_PROFILE)
    );
}

#[test]
fn find_passes_its_text_and_direction_and_stop_names_the_tab() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let tab = Tab(sys::jaal_handle {
        slot: 3,
        generation: 2,
    });

    engine.find(tab, "eigenvalues", false, true).unwrap();
    engine.stop_finding(tab).unwrap();

    RECORD.with_borrow(|r| {
        assert_eq!(r.found, Some((tab.0, "eigenvalues".to_string(), 0, 1)));
        assert_eq!(r.find_stopped, Some(tab.0));
    });
    assert_eq!(engine.find(tab, "a b", true, false), Err(Error::Invalid));
}

#[test]
fn downloads_are_listed_with_unknowns_as_none_and_actions_reach_the_engine() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = Window(sys::jaal_handle {
        slot: 1,
        generation: 1,
    });

    let downloads = engine.downloads(window).unwrap();
    engine
        .act_on_download(window, 3, DownloadAction::Discard)
        .unwrap();

    assert_eq!(downloads.len(), 2);
    assert_eq!(downloads[0].name, "report.pdf");
    assert_eq!(downloads[0].state, DownloadState::InProgress);
    assert_eq!(downloads[0].seconds_left, Some(12));
    assert_eq!(downloads[0].received, 1048576.0);
    assert_eq!(downloads[1].seconds_left, None);
    assert!(downloads[1].dangerous);
    RECORD.with_borrow(|r| {
        assert_eq!(
            r.download_act,
            Some((
                window.0,
                3,
                sys::jaal_download_action::JAAL_DOWNLOAD_DISCARD
            ))
        )
    });
}

#[test]
fn the_prompt_anchor_reaches_the_engine_as_given() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = Window(sys::jaal_handle {
        slot: 1,
        generation: 1,
    });

    engine
        .set_prompt_anchor(
            window,
            Rect {
                x: 10,
                y: 42,
                width: 216,
                height: 32,
            },
        )
        .unwrap();

    RECORD.with_borrow(|r| {
        let (to, anchor) = r.prompt_anchor.unwrap();
        assert_eq!(to, window.0);
        assert_eq!(
            (anchor.x, anchor.y, anchor.width, anchor.height),
            (10, 42, 216, 32)
        );
    });
}

#[test]
fn find_results_are_decoded_and_an_older_engine_sends_none() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let sink_seen = seen.clone();
    engine
        .on_event(move |event| sink_seen.borrow_mut().push(event))
        .unwrap();
    let (sink, user_data) =
        RECORD.with_borrow(|r| (r.sink.unwrap(), r.sink_user_data as *mut c_void));
    let tab = sys::jaal_handle {
        slot: 7,
        generation: 1,
    };
    let result = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_FIND_RESULT,
        tab,
        find_matches: 12,
        find_active: 3,
        find_final: 1,
        ..Default::default()
    };
    // A 1.5 engine's event ends before the find fields.
    let older = sys::jaal_event {
        struct_size: std::mem::offset_of!(sys::jaal_event, find_matches) as u32,
        ..result
    };
    // SAFETY: the events are valid for the calls.
    unsafe {
        sink(user_data, &result);
        sink(user_data, &older);
    }

    let seen = seen.borrow();
    assert_eq!(
        seen[0],
        Event::FindResult {
            tab: Tab(tab),
            matches: 12,
            active: 3,
            last: true
        }
    );
    assert!(matches!(seen[1], Event::Unknown(_)));
}

#[test]
fn inserted_and_moved_tabs_carry_their_index_and_an_older_engine_none() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let sink_seen = seen.clone();
    engine
        .on_event(move |event| sink_seen.borrow_mut().push(event))
        .unwrap();
    let (sink, user_data) =
        RECORD.with_borrow(|r| (r.sink.unwrap(), r.sink_user_data as *mut c_void));
    let tab = sys::jaal_handle {
        slot: 5,
        generation: 1,
    };
    let inserted = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_INSERTED,
        tab,
        index: 2,
        ..Default::default()
    };
    let moved = sys::jaal_event {
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_MOVED,
        index: 0,
        ..inserted
    };
    // A 1.4 engine's event ends before `index`.
    let older = sys::jaal_event {
        struct_size: std::mem::offset_of!(sys::jaal_event, index) as u32,
        ..inserted
    };
    // SAFETY: the events are valid for the calls.
    unsafe {
        sink(user_data, &inserted);
        sink(user_data, &moved);
        sink(user_data, &older);
    }

    let seen = seen.borrow();
    assert!(matches!(&seen[0], Event::TabInserted(state) if state.index == Some(2)));
    assert_eq!(
        seen[1],
        Event::TabMoved {
            tab: Tab(tab),
            index: 0
        }
    );
    assert!(matches!(&seen[2], Event::TabInserted(state) if state.index.is_none()));
}

#[test]
fn a_tab_removed_with_its_window_says_so_and_an_older_engine_never_does() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let seen = std::rc::Rc::new(RefCell::new(Vec::new()));
    let sink_seen = seen.clone();
    engine
        .on_event(move |event| sink_seen.borrow_mut().push(event))
        .unwrap();
    let (sink, user_data) =
        RECORD.with_borrow(|r| (r.sink.unwrap(), r.sink_user_data as *mut c_void));
    let tab = sys::jaal_handle {
        slot: 4,
        generation: 2,
    };
    let removed = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_REMOVED,
        tab,
        window_closing: 1,
        ..Default::default()
    };
    let older = sys::jaal_event {
        struct_size: std::mem::offset_of!(sys::jaal_event, index) as u32,
        ..removed
    };
    // SAFETY: the events are valid for the calls.
    unsafe {
        sink(user_data, &removed);
        sink(user_data, &older);
    }

    assert_eq!(
        *seen.borrow(),
        vec![
            Event::TabRemoved {
                tab: Tab(tab),
                window_closing: true,
                closed_before_commit: false,
            },
            Event::TabRemoved {
                tab: Tab(tab),
                window_closing: false,
                closed_before_commit: false,
            },
        ]
    );
}

#[test]
fn tab_command_passes_chromes_command_and_reports_one_turned_off() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();
    let tab = engine
        .open_tab(window, "https://example.com/", true)
        .unwrap();

    assert_eq!(engine.tab_command(tab, TabCommand::DevTools), Ok(()));
    assert_eq!(
        RECORD.with_borrow(|r| r.tab_command),
        Some((tab.0, sys::jaal_tab_command::JAAL_TAB_DEVTOOLS))
    );

    // What the engine answers for zoom in at 500%.
    RECORD.with_borrow_mut(|r| r.tab_command_status = sys::jaal_status::JAAL_ERR_UNSUPPORTED.0);
    assert_eq!(
        engine.tab_command(tab, TabCommand::ZoomIn),
        Err(Error::Unsupported)
    );
    assert_eq!(
        RECORD.with_borrow(|r| r.tab_command),
        Some((tab.0, sys::jaal_tab_command::JAAL_TAB_ZOOM_IN))
    );
}

#[test]
fn confirm_close_passes_the_answer() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();

    assert_eq!(engine.confirm_close(window, false), Ok(()));
    assert_eq!(
        RECORD.with_borrow(|r| r.confirmed_close),
        Some((window.0, 0))
    );
    assert_eq!(engine.confirm_close(window, true), Ok(()));
    assert_eq!(
        RECORD.with_borrow(|r| r.confirmed_close),
        Some((window.0, 1))
    );
}

#[test]
fn a_tab_event_carries_its_zoom_and_crash() {
    let event = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_STATE,
        zoom_percent: 125,
        crash_status: sys::jaal_crash_status::JAAL_CRASH_OUT_OF_MEMORY.0,
        ..Default::default()
    };
    // SAFETY: the event is valid and has no strings.
    let Event::TabState(state) = (unsafe { event_from_raw(&event) }) else {
        panic!("not a tab state");
    };
    assert_eq!(state.zoom_percent, 125);
    assert_eq!(state.crash, Crash::OutOfMemory);
}

#[test]
fn a_1_15_table_keeps_overlays_when_favicon_calls_are_absent() {
    unsafe extern "C" fn attach(_window: sys::jaal_handle, _view: *mut c_void) -> sys::jaal_status {
        sys::jaal_status::JAAL_OK
    }

    let _guard = reset();
    let old = Box::leak(Box::new(sys::jaal_engine_api {
        abi_minor: 15,
        struct_size: std::mem::offset_of!(sys::jaal_engine_api, browser_lease_start) as u32,
        window_attach_overlay: Some(attach),
        ..*fake_table(ABI_MAJOR)
    }));
    let engine = engine_with(old).unwrap();
    let window = engine.create_window().unwrap();
    assert_eq!(
        engine.attach_overlay(window, NativeView::from_raw(std::ptr::null_mut())),
        Ok(())
    );
    assert_eq!(
        engine.request_page_favicon(window, "https://example.test/"),
        Err(Error::Unsupported)
    );
}

#[test]
fn a_1_16_table_keeps_existing_calls_before_the_favicon_suffix() {
    unsafe extern "C" fn end(_tab: sys::jaal_handle, _epoch: u64) -> sys::jaal_status {
        sys::jaal_status::JAAL_OK
    }

    let _guard = reset();
    let old = Box::leak(Box::new(sys::jaal_engine_api {
        abi_minor: 16,
        struct_size: std::mem::offset_of!(sys::jaal_engine_api, tab_favicon_copy) as u32,
        browser_lease_end: Some(end),
        ..*fake_table(ABI_MAJOR)
    }));
    let engine = engine_with(old).unwrap();
    let window = engine.create_window().unwrap();
    let tab = engine
        .open_tab(window, "https://example.test/", false)
        .unwrap();
    assert_eq!(
        engine.browser_lease_end(BrowserLease { tab, epoch: 1 }),
        Ok(())
    );
    assert_eq!(
        engine.copy_tab_favicon(tab, ImageId(1)),
        Err(Error::Unsupported)
    );
}

#[test]
fn the_favicon_event_copies_png_bytes_within_the_abi_boundary() {
    let mut png = [137, 80, 78, 71];
    let raw = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_PAGE_FAVICON,
        window: sys::jaal_handle {
            slot: 1,
            generation: 2,
        },
        url: c"https://example.test/".as_ptr(),
        favicon_png: png.as_ptr(),
        favicon_png_size: png.len() as u32,
        ..Default::default()
    };
    // SAFETY: raw borrows png and the static C string for the call.
    let event = unsafe { event_from_raw(&raw) };
    png.fill(0);
    assert_eq!(
        event,
        Event::PageFavicon {
            window: Window(raw.window),
            url: "https://example.test/".into(),
            png: vec![137, 80, 78, 71],
        }
    );

    let old = sys::jaal_event {
        struct_size: std::mem::offset_of!(sys::jaal_event, favicon_png) as u32,
        ..raw
    };
    // SAFETY: the short prefix still has valid base fields.
    assert_eq!(unsafe { event_from_raw(&old) }, Event::Unknown(raw.kind.0));
}

#[test]
fn an_older_engines_event_never_reads_the_newer_fields() {
    // A 1.9 engine's event ends where 1.10's padding starts; whatever sits
    // past it is not the engine's.
    let event = sys::jaal_event {
        struct_size: std::mem::offset_of!(sys::jaal_event, reserved_1_10) as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_STATE,
        audible: 1,
        zoom_percent: 300,
        crash_status: sys::jaal_crash_status::JAAL_CRASH_CRASHED.0,
        ..Default::default()
    };
    // SAFETY: the event is valid and has no strings.
    let Event::TabState(state) = (unsafe { event_from_raw(&event) }) else {
        panic!("not a tab state");
    };
    assert!(state.audible);
    assert_eq!(state.zoom_percent, 100);
    assert_eq!(state.crash, Crash::None);

    // And a 1.10 kind from an engine too old to carry its fields is unknown.
    let close = sys::jaal_event {
        struct_size: std::mem::offset_of!(sys::jaal_event, reserved_1_10) as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_CLOSE_WITH_DOWNLOADS,
        download_count: 2,
        ..Default::default()
    };
    // SAFETY: as above.
    assert_eq!(
        unsafe { event_from_raw(&close) },
        Event::Unknown(sys::jaal_event_kind::JAAL_EVENT_CLOSE_WITH_DOWNLOADS.0)
    );
}

#[test]
fn the_1_10_fields_start_past_the_1_9_struct_and_its_padding() {
    // The 1.9 struct ended with `muted` and rounded up to the struct's
    // alignment; 1.10's first field must start there, not inside it.
    let end_of_1_9 = std::mem::offset_of!(sys::jaal_event, muted) + 1;
    let align = std::mem::align_of::<sys::jaal_event>();
    let size_of_1_9 = end_of_1_9.div_ceil(align) * align;
    assert_eq!(
        std::mem::offset_of!(sys::jaal_event, zoom_percent),
        size_of_1_9
    );
}

#[test]
fn a_close_with_downloads_event_names_the_window_and_count() {
    let event = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_CLOSE_WITH_DOWNLOADS,
        window: sys::jaal_handle {
            slot: 3,
            generation: 7,
        },
        download_count: 2,
        ..Default::default()
    };
    // SAFETY: the event is valid and has no strings.
    assert_eq!(
        unsafe { event_from_raw(&event) },
        Event::CloseWithDownloads {
            window: Window(sys::jaal_handle {
                slot: 3,
                generation: 7
            }),
            downloads: 2,
        }
    );
}

#[test]
fn suggest_passes_the_text_and_cursor_and_the_list_comes_back_decoded() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();

    assert_eq!(engine.suggest(window, "gith", 4, false), Ok(()));
    assert_eq!(
        RECORD.with_borrow(|r| r.suggested.clone()),
        Some((window.0, "gith".to_string(), 4, 0))
    );
    // Text with a NUL can't reach the engine.
    assert_eq!(engine.suggest(window, "a b", 1, true), Err(Error::Invalid));

    let suggestions = engine.suggestions(window).unwrap();
    assert_eq!(suggestions.text, "gith");
    assert!(!suggestions.done);
    assert_eq!(suggestions.matches.len(), 2);
    let top = &suggestions.matches[0];
    assert_eq!(top.kind, "history");
    assert_eq!(top.match_type, "history-url");
    assert_eq!(top.inline, "ub.com/zen-browser");
    assert!(top.default && top.open_tab);
    assert_eq!(suggestions.matches[1].kind, "search");

    assert_eq!(engine.stop_suggesting(window), Ok(()));
    assert_eq!(RECORD.with_borrow(|r| r.suggest_stopped), Some(window.0));
}

#[test]
fn a_suggestions_event_names_its_window() {
    let event = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_SUGGESTIONS,
        window: sys::jaal_handle {
            slot: 3,
            generation: 7,
        },
        ..Default::default()
    };
    // SAFETY: the event is valid and has no strings.
    assert_eq!(
        unsafe { event_from_raw(&event) },
        Event::SuggestionsChanged(Window(sys::jaal_handle {
            slot: 3,
            generation: 7
        }))
    );
}

#[test]
fn import_sources_are_cancelled_until_a_scan_finishes_then_decoded() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();

    assert_eq!(engine.scan_imports(), Ok(()));
    assert_eq!(RECORD.with_borrow(|r| r.import_scans), 1);
    assert_eq!(engine.import_sources(), Err(Error::Cancelled));

    RECORD.with_borrow_mut(|r| r.import_sources_ready = true);
    let sources = engine.import_sources().unwrap();
    assert_eq!(sources.default_browser, "chrome");
    assert_eq!(sources.last_used_browser, "arc");
    assert_eq!(sources.browsers.len(), 1);
    let chrome = &sources.browsers[0];
    assert_eq!(chrome.id, "chrome");
    assert!(chrome.default);
    assert_eq!(
        chrome.items,
        vec![
            ImportWhat::Bookmarks,
            ImportWhat::History,
            ImportWhat::SearchEngine
        ]
    );
    let profile = &chrome.profiles[0];
    assert_eq!(profile.dir, "Profile 1");
    assert_eq!(profile.path, "C:\\fake\\User Data\\Profile 1");
    assert_eq!(profile.email, "work@example.com");
    assert_eq!(profile.avatar_index, 26);
    assert_eq!((profile.bookmarks, profile.history), (12, 340));
    assert_eq!(profile.passwords, "locked");
    assert_eq!(profile.password_count, Some(3));
    assert_eq!(profile.app_bound_password_count, Some(2));
    assert_eq!(profile.problem, "locked");
    assert_eq!(profile.last_active, 1_733_300_000.0);
}

#[test]
fn start_import_sends_the_request_as_json_for_the_window_or_new_windows() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let window = engine.create_window().unwrap();

    assert_eq!(
        engine.start_import(
            Some(window),
            "chrome",
            "Profile 1",
            &[ImportWhat::Bookmarks, ImportWhat::SearchEngine]
        ),
        Ok(())
    );
    let (handle, request) = RECORD.with_borrow(|r| r.import_started.clone()).unwrap();
    assert_eq!(handle, window.0);
    let request: serde_json::Value = serde_json::from_str(&request).unwrap();
    assert_eq!(
        request,
        serde_json::json!({"browser": "chrome", "profile": "Profile 1",
                           "items": ["bookmarks", "search_engine"]})
    );

    // No window: the profile new windows open in, the zero handle.
    engine
        .start_import(None, "arc", "Default", &[ImportWhat::Sidebar])
        .unwrap();
    let (handle, _) = RECORD.with_borrow(|r| r.import_started.clone()).unwrap();
    assert_eq!((handle.slot, handle.generation), (0, 0));
}

#[test]
fn import_passwords_csv_passes_the_path() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let path = std::path::Path::new("C:\\exports\\Chrome Passwords.csv");
    assert_eq!(engine.import_passwords_csv(None, path), Ok(()));
    let (handle, sent) = RECORD.with_borrow(|r| r.import_csv.clone()).unwrap();
    assert_eq!(handle.slot, 0);
    assert_eq!(sent, "C:\\exports\\Chrome Passwords.csv");
    // A path with a NUL can't reach the engine.
    assert_eq!(
        engine.import_passwords_csv(None, std::path::Path::new("a\u{0}b")),
        Err(Error::Invalid)
    );
}

#[test]
fn import_status_decodes_items_and_arcs_sidebar() {
    let _guard = reset();
    let engine = engine_with(fake_table(ABI_MAJOR)).unwrap();
    let status = engine.import_status().unwrap();
    assert!(!status.running());
    assert_eq!(status.browser, "arc");
    assert_eq!(status.search_engine, "Kagi");
    assert_eq!(status.items[0].item, ImportWhat::Bookmarks);
    assert_eq!((status.items[0].done, status.items[0].total), (2, 2));
    assert_eq!(status.items[0].skipped, 1);
    // An older engine's status has no `skipped`.
    assert_eq!(status.items[1].skipped, 0);
    assert_eq!(status.items[1].state, "failed");
    assert_eq!(status.items[1].total, -1);
    assert_eq!(status.items[1].error, "unreadable");
    assert!(status.passwords.is_none());

    let sidebar = status.sidebar.unwrap();
    assert_eq!(sidebar.favorites[0].url, "https://mail.example/");
    let space = &sidebar.spaces[0];
    assert_eq!((space.title.as_str(), space.emoji.as_str()), ("Work", "🌿"));
    assert_eq!(space.colors, vec!["#ff8800".to_string()]);
    assert_eq!(space.intensity, Some(0.5));
    assert_eq!(space.noise, None);
    assert_eq!(space.overlay.as_deref(), Some("grain"));
    assert_eq!(
        space.items,
        vec![
            ArcItem::Tab {
                title: "Docs".into(),
                url: "https://docs.example/".into(),
                renamed: true
            },
            ArcItem::Folder {
                title: "Reading".into(),
                items: vec![ArcItem::Tab {
                    title: "Paper".into(),
                    url: "https://paper.example/".into(),
                    renamed: false
                }]
            }
        ]
    );
}

#[test]
fn password_import_status_and_idle_status_decode() {
    let idle: ImportStatus = serde_json::from_str(r#"{"state":"idle"}"#).unwrap();
    assert_eq!(idle.state, "idle");
    assert!(idle.items.is_empty() && idle.passwords.is_none());

    let csv: ImportStatus = serde_json::from_str(
        r#"{"state":"done","error":"","passwords_csv":"C:\\p.csv",
            "passwords":{"added":3,"kept":1,"errors":[
              {"url":"https://a.example/","username":"x","reason":"missing_password"}]}}"#,
    )
    .unwrap();
    assert_eq!(csv.passwords_csv.as_deref(), Some("C:\\p.csv"));
    let passwords = csv.passwords.unwrap();
    assert_eq!((passwords.added, passwords.kept), (3, 1));
    assert_eq!(passwords.errors[0].reason, "missing_password");
}

#[test]
fn import_events_decode() {
    for (kind, expected) in [
        (
            sys::jaal_event_kind::JAAL_EVENT_IMPORT_SOURCES,
            Event::ImportSourcesReady,
        ),
        (
            sys::jaal_event_kind::JAAL_EVENT_IMPORT_PROGRESS,
            Event::ImportProgress,
        ),
    ] {
        let event = sys::jaal_event {
            struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
            kind,
            ..Default::default()
        };
        // SAFETY: the event is valid and has no strings.
        assert_eq!(unsafe { event_from_raw(&event) }, expected);
    }
}
#[test]
fn a_tab_closed_before_committing_is_distinguished_from_an_old_engine_close() {
    let mut event = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_REMOVED,
        url: c"".as_ptr(),
        ..Default::default()
    };
    assert!(matches!(
        unsafe { event_from_raw(&event) },
        Event::TabRemoved {
            closed_before_commit: true,
            ..
        }
    ));
    event.url = std::ptr::null();
    assert!(matches!(
        unsafe { event_from_raw(&event) },
        Event::TabRemoved {
            closed_before_commit: false,
            ..
        }
    ));
}
