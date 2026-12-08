//! The calls on what a profile keeps about sites: autoplay and history.

use super::*;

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
fn abi_1_25_keeps_site_autoplay_and_requires_1_26_to_delete_history() {
    thread_local! {
        static DELETED: RefCell<Vec<String>> = RefCell::default();
    }
    unsafe extern "C" fn delete(window: sys::jaal_handle, url: *const c_char) -> sys::jaal_status {
        // SAFETY: the wrapper passes a NUL-terminated URL.
        let url = unsafe { CStr::from_ptr(url) }
            .to_string_lossy()
            .into_owned();
        DELETED.with_borrow_mut(|deleted| deleted.push(format!("{}:{url}", window.slot)));
        sys::jaal_status::JAAL_OK
    }
    unsafe extern "C" fn allowed(
        _window: sys::jaal_handle,
        _url: *const c_char,
        out: *mut u8,
    ) -> sys::jaal_status {
        // SAFETY: the getter supplies writable output storage.
        unsafe { out.write(1) };
        sys::jaal_status::JAAL_OK
    }

    let _guard = reset();
    let mut table = *fake_table(ABI_MAJOR);
    table.get_site_autoplay = Some(allowed);
    table.history_delete_url = Some(delete);
    table.abi_minor = 25;
    table.struct_size = std::mem::offset_of!(sys::jaal_engine_api, history_delete_url) as u32;
    let old = engine_with(&raw const table).unwrap();
    let window = old.create_window().unwrap();
    let url = "https://example.test/page";
    assert_eq!(old.site_autoplay(window, "https://example.test/"), Ok(true));
    assert_eq!(old.delete_history_url(window, url), Err(Error::Unsupported));

    table.struct_size = std::mem::size_of_val(&table) as u32;
    let padded = engine_with(Box::leak(Box::new(table))).unwrap();
    assert_eq!(
        padded.delete_history_url(window, url),
        Err(Error::Unsupported)
    );

    table.abi_minor = 26;
    let engine = engine_with(Box::leak(Box::new(table))).unwrap();
    assert_eq!(engine.delete_history_url(window, url), Ok(()));
    assert_eq!(
        engine.delete_history_url(window, "bad\0url"),
        Err(Error::Invalid)
    );
    assert_eq!(DELETED.with_borrow(Clone::clone), [format!("3:{url}")]);
}

#[cfg(feature = "mock")]
#[test]
fn the_mock_forgets_a_deleted_page_and_sends_a_fresh_catalog() {
    let (mock, mut events) = mock::MockEngine::new();
    let engine = mock.engine();
    let window = engine.create_window().unwrap();

    engine
        .delete_history_url(window, "https://gpui.rs/")
        .unwrap();

    let json = std::iter::from_fn(|| events.try_recv().ok())
        .filter_map(|event| match event {
            Event::ComposerCatalog { json, .. } => Some(json),
            _ => None,
        })
        .last()
        .expect("a catalog follows the deletion");
    let catalog: serde_json::Value = serde_json::from_str(&json).unwrap();
    let urls: Vec<&str> = catalog["pages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|page| page["url"].as_str().unwrap())
        .collect();
    assert_eq!(
        urls,
        [
            "https://www.rust-lang.org/",
            "https://developer.mozilla.org/",
            "https://doc.rust-lang.org/book/",
            "https://example.org/",
        ]
    );
}
