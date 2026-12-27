use super::*;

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
fn browser_live_view_events_require_the_full_abi_payload() {
    let tab = Tab(sys::jaal_handle {
        slot: 8,
        generation: 2,
    });
    let lease = BrowserLease { tab, epoch: 71 };
    let mut event = sys::jaal_event {
        struct_size: std::mem::size_of::<sys::jaal_event>() as u32,
        kind: sys::jaal_event_kind::JAAL_EVENT_BROWSER_ACTION,
        tab: tab.raw(),
        lease_epoch: lease.epoch,
        action_kind: sys::jaal_browser_action_kind::JAAL_BROWSER_ACTION_CLICK,
        action_phase: sys::jaal_browser_action_phase::JAAL_BROWSER_ACTION_SETTLED,
        action_rect: sys::jaal_rect {
            x: 21,
            y: 31,
            width: 42,
            height: 25,
        },
        action_ok: 1,
        ..Default::default()
    };
    // SAFETY: the test owns the complete event and supplies no borrowed pointers.
    unsafe {
        assert_eq!(
            event_from_raw_for_abi(&event, 27),
            Event::BrowserAction(BrowserAction {
                lease,
                kind: BrowserActionKind::Click,
                phase: BrowserActionPhase::Settled,
                rect: Rect {
                    x: 21,
                    y: 31,
                    width: 42,
                    height: 25
                },
                ok: true,
            }),
        );
        assert_eq!(
            event_from_raw_for_abi(&event, 26),
            Event::Unknown(event.kind.0)
        );
        event.kind = sys::jaal_event_kind::JAAL_EVENT_BROWSER_USER_EDIT;
        event.edit_count = 2;
        assert_eq!(
            event_from_raw_for_abi(&event, 27),
            Event::BrowserUserEdit { lease, count: 2 }
        );
        event.struct_size = std::mem::offset_of!(sys::jaal_event, action_kind) as u32;
        assert_eq!(
            event_from_raw_for_abi(&event, 27),
            Event::Unknown(event.kind.0)
        );
    }
}

#[test]
fn browser_live_view_resume_returns_the_engine_epoch() {
    unsafe extern "C" fn resume(
        tab: sys::jaal_handle,
        epoch: u64,
        result: *mut u64,
    ) -> sys::jaal_status {
        if tab.slot != 8 || epoch != 71 {
            return sys::jaal_status::JAAL_ERR_GONE;
        }
        // SAFETY: the function table caller supplies a writable epoch.
        unsafe { result.write(103) };
        sys::jaal_status::JAAL_OK
    }

    let tab = Tab(sys::jaal_handle {
        slot: 8,
        generation: 2,
    });
    let _guard = reset();
    let table = sys::jaal_engine_api {
        abi_minor: 27,
        browser_lease_resume: Some(resume),
        ..*fake_table(ABI_MAJOR)
    };
    let lease = BrowserLease { tab, epoch: 71 };
    let old = engine_with(Box::leak(Box::new(sys::jaal_engine_api {
        abi_minor: 26,
        struct_size: std::mem::offset_of!(sys::jaal_engine_api, browser_lease_set_overlay) as u32,
        ..table
    })))
    .unwrap();
    assert_eq!(old.browser_lease_resume(lease), Err(Error::Unsupported));
    let engine = engine_with(Box::leak(Box::new(table))).unwrap();
    let resumed = engine.browser_lease_resume(lease).unwrap();
    assert_eq!(resumed, BrowserLease { tab, epoch: 103 });
    assert_eq!(engine.browser_lease_resume(resumed), Err(Error::Gone));
}

#[cfg(feature = "mock")]
#[test]
fn live_view_requires_chromium() {
    let (mock, _) = mock::MockEngine::new();
    let engine = mock.engine();
    let lease = BrowserLease {
        tab: Tab(sys::jaal_handle {
            slot: 1,
            generation: 1,
        }),
        epoch: 1,
    };
    assert_eq!(engine.browser_lease_resume(lease), Err(Error::NotInMock));
    assert_eq!(
        engine.browser_lease_set_overlay(lease, None),
        Err(Error::NotInMock)
    );
    assert_eq!(
        engine.browser_lease_changes(lease, |_| {}),
        Err(Error::NotInMock)
    );
}

#[test]
fn live_view_follows_the_agent_window_and_history_slots() {
    use std::mem::{offset_of, size_of};
    let slot = size_of::<usize>();
    let vault = offset_of!(sys::jaal_engine_api, vault_lock);
    assert_eq!(
        offset_of!(sys::jaal_engine_api, open_agent_window),
        vault + slot
    );
    assert_eq!(
        offset_of!(sys::jaal_engine_api, history_delete_url),
        vault + 2 * slot
    );
    assert_eq!(
        offset_of!(sys::jaal_engine_api, browser_lease_set_overlay),
        vault + 3 * slot
    );
}
