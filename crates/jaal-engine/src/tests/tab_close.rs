use super::*;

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
