use super::*;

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
fn browser_upload_supply_passes_the_chosen_paths_and_reads_the_outcome() {
    unsafe extern "C" fn supply(
        _tab: sys::jaal_handle,
        epoch: u64,
        request_id: *const c_char,
        paths: *const c_char,
        reply: sys::jaal_browser_reply,
        context: *mut c_void,
    ) -> sys::jaal_status {
        // SAFETY: the caller lends both strings for this call.
        let (request_id, paths) = unsafe { (CStr::from_ptr(request_id), CStr::from_ptr(paths)) };
        if epoch != 3 || request_id != c"ask" {
            return sys::jaal_status::JAAL_ERR_GONE;
        }
        let answer = if paths == c"[\"C:\\\\cv \\\"1\\\".pdf\"]" {
            c"{\"status\":\"supplied\"}"
        } else {
            c"{\"status\":\"missing_file\"}"
        };
        // SAFETY: the caller supplied its live callback context.
        unsafe { reply.unwrap()(context, sys::jaal_status::JAAL_OK, answer.as_ptr()) };
        sys::jaal_status::JAAL_OK
    }

    let _guard = reset();
    let table = sys::jaal_engine_api {
        abi_minor: 31,
        browser_upload_supply: Some(supply),
        ..*fake_table(ABI_MAJOR)
    };
    let tab = Tab(sys::jaal_handle {
        slot: 4,
        generation: 2,
    });
    let lease = BrowserLease { tab, epoch: 3 };
    let older = engine_with(Box::leak(Box::new(sys::jaal_engine_api {
        abi_minor: 30,
        struct_size: std::mem::offset_of!(sys::jaal_engine_api, browser_upload_supply) as u32,
        ..table
    })))
    .unwrap();
    let chosen = [r#"C:\cv "1".pdf"#.to_owned()];
    assert_eq!(
        older.browser_upload_supply(lease, "ask", &chosen, |_| panic!("unsupported callback")),
        Err(Error::Unsupported),
    );
    let engine = engine_with(Box::leak(Box::new(table))).unwrap();
    let outcome = |files: &[String]| {
        let (send, receive) = std::sync::mpsc::channel();
        engine
            .browser_upload_supply(lease, "ask", files, move |result| {
                send.send(result).unwrap()
            })
            .unwrap();
        receive.try_recv().unwrap()
    };
    assert_eq!(outcome(&chosen), Ok(UploadOutcome::Supplied));
    assert_eq!(
        outcome(&[r"C:\gone.pdf".to_owned()]),
        Ok(UploadOutcome::MissingFile)
    );
    assert_eq!(
        engine.browser_upload_supply(lease, "old", &chosen, |_| panic!("stale callback")),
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

#[test]
fn tab_inserted_carries_its_opener_lease_from_abi_1_30() {
    let tab = Tab(sys::jaal_handle {
        slot: 4,
        generation: 1,
    });
    let event = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_TAB_INSERTED,
        tab: tab.raw(),
        lease_epoch: 71,
        ..Default::default()
    };
    // SAFETY: the raw test event is fully allocated and has no string pointers.
    let opener = |abi| match unsafe { event_from_raw_for_abi(&event, abi) } {
        Event::TabInserted(state) => state.opener_lease,
        other => panic!("expected TabInserted, got {other:?}"),
    };
    assert_eq!(opener(30), Some(71));
    assert_eq!(opener(29), None);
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
