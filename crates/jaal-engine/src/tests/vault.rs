use super::*;
use crate::vault::{FILL_VALUE_ABI_MINOR, FILL_VALUE_OFFSET};

const VALUE: &str = "correct horse 9";

thread_local! {
    static FILLED: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

unsafe extern "C" fn fill(
    _tab: sys::jaal_handle,
    epoch: u64,
    reference: *const c_char,
    value: *const c_char,
    reply: sys::jaal_browser_reply,
    context: *mut c_void,
) -> sys::jaal_status {
    if epoch != 7 {
        return sys::jaal_status::JAAL_ERR_GONE;
    }
    // SAFETY: the wrapper passes two C strings and its live callback.
    unsafe {
        let text = |text| CStr::from_ptr(text).to_str().unwrap().to_owned();
        FILLED.set(Some((text(reference), text(value))));
        reply.unwrap()(
            context,
            sys::jaal_status::JAAL_OK,
            c"{\"status\":\"filled\"}".as_ptr(),
        );
    }
    sys::jaal_status::JAAL_OK
}

/// A table as ABI 1.30 lays it out, which the bindings may not reach yet.
fn table(abi_minor: u32) -> *const sys::jaal_engine_api {
    let word = size_of::<usize>();
    let end = FILL_VALUE_OFFSET + word;
    let mut table = vec![0_usize; (end / word).max(size_of::<sys::jaal_engine_api>() / word)];
    let struct_size = (table.len() * word) as u32;
    let start = table.as_mut_ptr();
    // SAFETY: the buffer is aligned and holds the whole bindings table, then
    // the appended field.
    unsafe {
        start
            .cast::<sys::jaal_engine_api>()
            .write(sys::jaal_engine_api {
                struct_size,
                abi_minor,
                ..*fake_table(ABI_MAJOR)
            });
        start
            .add(FILL_VALUE_OFFSET / word)
            .write(fill as *const () as usize);
    }
    table.leak().as_ptr().cast()
}

fn lease(epoch: u64) -> BrowserLease {
    let tab = Tab(sys::jaal_handle {
        slot: 5,
        generation: 9,
    });
    BrowserLease { tab, epoch }
}

#[test]
fn a_value_reaches_the_field_and_only_its_status_comes_back() {
    let _guard = reset();
    let engine = engine_with(table(FILL_VALUE_ABI_MINOR)).unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    let sent = engine.vault_fill_value(lease(7), "e5", VALUE, move |status| {
        send.send(status).unwrap();
    });
    assert_eq!(sent, Ok(()));
    assert_eq!(receive.try_recv(), Ok(Ok("filled".into())));
    assert_eq!(FILLED.take(), Some(("e5".into(), VALUE.into())));

    let stale = engine.vault_fill_value(lease(6), "e5", VALUE, |_| panic!("stale callback"));
    assert_eq!(stale, Err(Error::Gone));
    let split = format!("{VALUE}\0");
    let refused = engine.vault_fill_value(lease(7), "e5", &split, |_| panic!("a NUL byte"));
    assert_eq!(refused, Err(Error::Invalid));
    assert_eq!(FILLED.take(), None);
}

#[test]
fn an_engine_before_1_30_cant_fill_a_value() {
    let _guard = reset();
    let never = |_| panic!("unsupported callback");
    let newer_minor = fake_table(ABI_MAJOR);
    let short = older_table(
        sys::jaal_engine_api { ..*newer_minor },
        size_of::<sys::jaal_engine_api>().min(FILL_VALUE_OFFSET),
        FILL_VALUE_ABI_MINOR,
    );
    for table in [table(FILL_VALUE_ABI_MINOR - 1), short] {
        let engine = engine_with(table).unwrap();
        assert_eq!(
            engine.vault_fill_value(lease(7), "e5", VALUE, never),
            Err(Error::Unsupported)
        );
    }
    assert_eq!(FILLED.take(), None);
}
