use std::{
    ffi::{CStr, CString, c_char},
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use rquickjs::{Context, Promise, Runtime, Value, function::Func};
use serde_json::json;

const TIME: Duration = Duration::from_secs(60);
const CPU: Duration = Duration::from_millis(250);
const HEAP: usize = 16 * 1024 * 1024;
const SOURCE: usize = 64 * 1024; // The host adds serialized thread state to the 32 KiB script.
const WIRE: usize = 64 * 1024;
const OUTPUT: usize = 16 * 1024;
const BOOTSTRAP: &str = include_str!("browser.js");

struct Execution {
    result: String,
    state: Option<String>,
}

struct Script {
    replies: Sender<String>,
    events: Receiver<CString>,
    current: Option<CString>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Script {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn emit(events: &Sender<CString>, value: serde_json::Value) -> bool {
    CString::new(value.to_string()).is_ok_and(|value| events.send(value).is_ok())
}

fn execute(
    source: &str,
    time: Duration,
    events: &Sender<CString>,
    replies: Receiver<String>,
    cancelled: Arc<AtomicBool>,
) -> Result<Execution, &'static str> {
    let end = Instant::now() + time;
    let slice = Arc::new(std::sync::Mutex::new(Instant::now() + CPU));
    let runtime = Runtime::new().map_err(|_| "Could not start QuickJS")?;
    runtime.set_memory_limit(HEAP);
    runtime.set_max_stack_size(256 * 1024);
    let budget = Arc::clone(&slice);
    runtime.set_interrupt_handler(Some(Box::new(move || {
        cancelled.load(Ordering::Relaxed)
            || Instant::now() >= end
            || budget.lock().is_ok_and(|limit| Instant::now() >= *limit)
    })));
    let context = Context::full(&runtime).map_err(|_| "Could not start QuickJS context")?;
    let events = events.clone();
    context.with(|ctx| {
        let host = Func::from(
            move |name: String, args: String| -> rquickjs::Result<String> {
                if name.len() > 32
                    || args.len() > WIRE
                    || !emit(&events, json!({"call": name, "args": args}))
                {
                    return Err(rquickjs::Error::Unknown);
                }
                let reply = replies
                    .recv_timeout(end.saturating_duration_since(Instant::now()))
                    .map_err(|_| rquickjs::Error::Unknown)?;
                if let Ok(mut limit) = slice.lock() {
                    *limit = Instant::now() + CPU;
                }
                Ok(reply)
            },
        );
        let globals = ctx.globals();
        globals
            .set("__host", host)
            .map_err(|_| "Could not install browser tools")?;
        ctx.eval::<(), _>(BOOTSTRAP)
            .map_err(|_| "Could not install browser tools")?;
        let program = format!("(async () => {{\n{source}\n}})()");
        let script_error =
            |_| "QuickJS script failed or exceeded its CPU, time, stack or memory limit";
        let promise: Promise = ctx.eval(program).map_err(script_error)?;
        let value: Value = promise.finish().map_err(script_error)?;
        let result = ctx
            .json_stringify(value)
            .map_err(script_error)?
            .map(|value| value.to_string())
            .transpose()
            .map_err(script_error)?
            .unwrap_or_else(|| "null".into());
        if result.len() > OUTPUT {
            return Err("QuickJS output exceeds 16 KiB");
        }
        let state: Value = globals.get("state").map_err(script_error)?;
        let state = ctx
            .json_stringify(state)
            .map_err(script_error)?
            .map(|value| value.to_string())
            .transpose()
            .map_err(script_error)?;
        if state.as_ref().is_some_and(|json| json.len() > 8192) {
            return Err("QuickJS thread state exceeds 8 KiB");
        }
        Ok(Execution { result, state })
    })
}

/// # Safety
/// `source` must be a non-null pointer to a readable, NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jaal_quickjs_start(source: *const c_char) -> *mut std::ffi::c_void {
    let Ok(source) = unsafe { CStr::from_ptr(source) }.to_str() else {
        return ptr::null_mut();
    };
    if source.len() > SOURCE {
        return ptr::null_mut();
    }
    let source = source.to_owned();
    let (send, events) = mpsc::channel();
    let (replies, receive) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    if std::thread::Builder::new()
        .name("jaal-quickjs".into())
        .spawn(move || {
            let result = execute(&source, TIME, &send, receive, flag);
            emit(
                &send,
                match result {
                    Ok(Execution { result, state }) => json!({"result": result, "state": state}),
                    Err(error) => json!({"error": error}),
                },
            );
        })
        .is_err()
    {
        return ptr::null_mut();
    }
    Box::into_raw(Box::new(Script {
        replies,
        events,
        current: None,
        cancelled,
    }))
    .cast()
}

/// # Safety
/// `script` must be the live, exclusively accessed handle returned by start.
/// The returned string remains valid until the next poll or close.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jaal_quickjs_poll(script: *mut std::ffi::c_void) -> *const c_char {
    let script = unsafe { &mut *script.cast::<Script>() };
    script.current = match script.events.try_recv() {
        Ok(value) => Some(value),
        Err(mpsc::TryRecvError::Empty) => None,
        Err(mpsc::TryRecvError::Disconnected) => {
            CString::new(r#"{"error":"QuickJS stopped"}"#).ok()
        }
    };
    script
        .current
        .as_ref()
        .map_or(ptr::null(), |event| event.as_ptr())
}

/// # Safety
/// `script` must be a live handle, and `reply` a readable NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jaal_quickjs_reply(
    script: *mut std::ffi::c_void,
    reply: *const c_char,
) -> bool {
    let script = unsafe { &mut *script.cast::<Script>() };
    let Ok(reply) = unsafe { CStr::from_ptr(reply) }.to_str() else {
        return false;
    };
    reply.len() <= WIRE && script.replies.send(reply.to_owned()).is_ok()
}

/// # Safety
/// `script` must be a live handle. It must never be used again after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jaal_quickjs_close(script: *mut std::ffi::c_void) {
    drop(unsafe { Box::from_raw(script.cast::<Script>()) });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(source: &str) -> Result<String, &'static str> {
        let (events, _reader) = mpsc::channel();
        let (_writer, replies) = mpsc::channel();
        execute(
            source,
            TIME,
            &events,
            replies,
            Arc::new(AtomicBool::new(false)),
        )
        .map(|execution| execution.result)
    }

    #[test]
    fn ordinary_javascript_can_return_a_value() {
        assert_eq!(run("return 6 * 7"), Ok("42".to_owned()));
    }

    #[test]
    fn sandbox_has_no_host_apis() {
        for script in [
            "return require('node:fs').readFileSync('Cargo.toml')",
            "return fetch('https://example.test')",
            "return import('std')",
            "return import('os')",
            "return eval('process.env')",
            "return Function('return Bun.file(\"Cargo.toml\")')()",
            "return __host('open', '{}')",
            "return setTimeout(() => {}, 0)",
        ] {
            assert!(run(script).is_err(), "{script}");
        }
    }

    #[test]
    fn the_runtime_limits_cpu_allocation_and_output() {
        assert!(run("while (true) {}").is_err());
        assert!(run("return new ArrayBuffer(64 * 1024 * 1024)").is_err());
        assert_eq!(
            run("return 'x'.repeat(17 * 1024)"),
            Err("QuickJS output exceeds 16 KiB")
        );
        assert_eq!(
            run("return 'still running'"),
            Ok(r#""still running""#.into())
        );
    }
}
