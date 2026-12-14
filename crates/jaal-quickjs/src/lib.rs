use std::{
    ffi::{CStr, CString, c_char},
    ptr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use rquickjs::{
    CatchResultExt, CaughtError, Context, Ctx, Function, Object, Persistent, Promise, Runtime,
    Value, context::EvalOptions, function::Func,
};
use serde_json::json;

const TIME: Duration = Duration::from_secs(60);
const REPL_TIME: Duration = Duration::from_secs(120);
const CPU: Duration = Duration::from_millis(250);
const HEAP: usize = 16 * 1024 * 1024;
const SOURCE: usize = 64 * 1024; // The host adds serialized thread state to the 32 KiB script.
const WIRE: usize = 64 * 1024;
/// A `fetch` answer holds up to 256 KiB of text, which JSON escapes.
const REPLY: usize = 1024 * 1024;
const OUTPUT: usize = 16 * 1024;
const BOOTSTRAP: &str = include_str!("browser.js");

const ERROR: usize = 4 * 1024;

struct Execution {
    result: String,
    state: Option<String>,
}

struct Script {
    /// Where a `repl` context takes its next script from.
    sources: Option<Sender<String>>,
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

/// When the running script has to stop.
struct Limits {
    end: Instant,
    /// The end of this stretch of execution between browser replies.
    slice: Instant,
}

impl Limits {
    fn new(time: Duration) -> Self {
        let now = Instant::now();
        Self {
            end: now + time,
            slice: now + CPU,
        }
    }

    fn passed(&self) -> bool {
        let now = Instant::now();
        now >= self.end || now >= self.slice
    }
}

/// One QuickJS context with the browser calls in it.
struct Sandbox {
    /// Formats what a `repl` call prints. It comes first because QuickJS
    /// needs it freed before the context.
    print: Option<Persistent<Function<'static>>>,
    context: Context,
    limits: Arc<Mutex<Limits>>,
}

impl Sandbox {
    fn new(
        time: Duration,
        repl: bool,
        events: &Sender<CString>,
        replies: Receiver<String>,
        cancelled: Arc<AtomicBool>,
    ) -> Result<Self, &'static str> {
        let limits = Arc::new(Mutex::new(Limits::new(time)));
        let runtime = Runtime::new().map_err(|_| "Could not start QuickJS")?;
        runtime.set_memory_limit(HEAP);
        runtime.set_max_stack_size(256 * 1024);
        let watched = Arc::clone(&limits);
        runtime.set_interrupt_handler(Some(Box::new(move || {
            cancelled.load(Ordering::Relaxed) || watched.lock().is_ok_and(|limits| limits.passed())
        })));
        let context = Context::full(&runtime).map_err(|_| "Could not start QuickJS context")?;
        let events = events.clone();
        let host_limits = Arc::clone(&limits);
        let host = move |name: String, args: String| -> rquickjs::Result<String> {
            if name.len() > 32
                || args.len() > WIRE
                || !emit(&events, json!({"call": name, "args": args}))
            {
                return Err(rquickjs::Error::Unknown);
            }
            let end = host_limits
                .lock()
                .map_or_else(|_| Instant::now(), |l| l.end);
            let reply = replies
                .recv_timeout(end.saturating_duration_since(Instant::now()))
                .map_err(|_| rquickjs::Error::Unknown)?;
            if let Ok(mut limits) = host_limits.lock() {
                limits.slice = Instant::now() + CPU;
            }
            Ok(reply)
        };
        let print = context
            .with(|ctx| -> rquickjs::Result<_> {
                ctx.globals().set("__host", Func::from(host))?;
                let install: Function = ctx.eval(BOOTSTRAP)?;
                let print: Option<Function> = install.call((repl,))?;
                Ok(print.map(|print| Persistent::save(&ctx, print)))
            })
            .map_err(|_| "Could not install browser tools")?;
        Ok(Self {
            context,
            limits,
            print,
        })
    }

    /// Runs `source` in the global scope, so its bindings stay for the next
    /// call, and returns what it printed.
    fn evaluate(&self, source: &str, time: Duration) -> Result<String, String> {
        if let Ok(mut limits) = self.limits.lock() {
            *limits = Limits::new(time);
        }
        let text = self.context.with(|ctx| {
            let mut options = EvalOptions::default();
            options.strict = false;
            options.promise = true;
            let value = ctx
                .eval_with_options::<Promise, _>(source, options)
                .and_then(|promise| promise.finish::<Object>())
                .and_then(|done| done.get::<_, Value>("value"))
                // `(async () => ...)()` as the last line prints its result,
                // and its failure isn't lost.
                .and_then(|value| match value.as_promise() {
                    Some(promise) => promise.clone().finish(),
                    None => Ok(value),
                });
            let ended = value.catch(&ctx).map_err(|error| self.explain(&error));
            let (value, error) = match ended {
                Ok(value) => (value, None),
                Err(error) => (Value::new_undefined(ctx.clone()), Some(error)),
            };
            match (self.printed(&ctx, value), error) {
                (Ok(text), None) => Ok(text),
                (Ok(text), Some(error)) if text.is_empty() => Err(error),
                (Ok(text), Some(error)) => Err(format!("{text}\n{error}")),
                (Err(error), None) | (Err(_), Some(error)) => Err(error),
            }
        })?;
        if text.len() > OUTPUT {
            return Err("The output exceeds 16 KiB. Print less".into());
        }
        Ok(text)
    }

    fn printed<'js>(&self, ctx: &Ctx<'js>, value: Value<'js>) -> Result<String, String> {
        // Printing gets its own stretch: a script that ran out still shows
        // what it logged.
        if let Ok(mut limits) = self.limits.lock() {
            limits.slice = Instant::now() + CPU;
        }
        let print = self.print.clone().ok_or("The sandbox can't print")?;
        print
            .restore(ctx)
            .and_then(|print| print.call::<_, String>((value,)))
            .catch(ctx)
            .map_err(|error| self.explain(&error))
    }

    fn explain(&self, error: &CaughtError) -> String {
        let limits = self.limits.lock();
        let ran_out = limits.map(|limits| (Instant::now() >= limits.end, limits.passed()));
        match ran_out {
            Ok((true, _)) => return "The script ran longer than 120 seconds".into(),
            Ok((false, true)) => {
                return "The script computed for more than 250 ms between browser calls".into();
            }
            _ => {}
        }
        let mut text = match error {
            CaughtError::Exception(exception) => {
                let message = exception.message().unwrap_or_default();
                let stack = exception.stack().unwrap_or_default();
                format!("{message}\n{stack}").trim_end().to_owned()
            }
            CaughtError::Value(value) => value
                .as_string()
                .and_then(|text| text.to_string().ok())
                .unwrap_or_else(|| "The script threw a value that isn't an error".into()),
            CaughtError::Error(_) => "The script failed".into(),
        };
        text.truncate(text.floor_char_boundary(ERROR));
        text
    }
}

fn execute(
    source: &str,
    time: Duration,
    events: &Sender<CString>,
    replies: Receiver<String>,
    cancelled: Arc<AtomicBool>,
) -> Result<Execution, &'static str> {
    let sandbox = Sandbox::new(time, false, events, replies, cancelled)?;
    sandbox.context.with(|ctx| {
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
        let state: Value = ctx.globals().get("state").map_err(script_error)?;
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

/// Runs `jaal repl` scripts one after another in one context until the
/// handle closes.
fn serve(
    sources: &Receiver<String>,
    events: &Sender<CString>,
    replies: Receiver<String>,
    cancelled: Arc<AtomicBool>,
) {
    let sandbox = Sandbox::new(REPL_TIME, true, events, replies, cancelled);
    while let Ok(source) = sources.recv() {
        let result = match &sandbox {
            Ok(sandbox) => sandbox.evaluate(&source, REPL_TIME),
            Err(error) => Err((*error).to_owned()),
        };
        let event = match result {
            Ok(text) => json!({ "result": text }),
            Err(error) => json!({ "error": error }),
        };
        if !emit(events, event) {
            return;
        }
    }
}

/// Starts `work` on its own thread, with the channels a handle speaks over.
fn start(
    sources: Option<Sender<String>>,
    work: impl FnOnce(Sender<CString>, Receiver<String>, Arc<AtomicBool>) + Send + 'static,
) -> *mut std::ffi::c_void {
    let (send, events) = mpsc::channel();
    let (replies, receive) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    let thread = std::thread::Builder::new().name("jaal-quickjs".into());
    if thread.spawn(move || work(send, receive, flag)).is_err() {
        return ptr::null_mut();
    }
    Box::into_raw(Box::new(Script {
        sources,
        replies,
        events,
        current: None,
        cancelled,
    }))
    .cast()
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
    start(None, move |events, replies, cancelled| {
        let event = match execute(&source, TIME, &events, replies, cancelled) {
            Ok(Execution { result, state }) => json!({"result": result, "state": state}),
            Err(error) => json!({"error": error}),
        };
        emit(&events, event);
    })
}

/// Opens a context that keeps its bindings from one `jaal_quickjs_run` to
/// the next.
#[unsafe(no_mangle)]
pub extern "C" fn jaal_quickjs_open() -> *mut std::ffi::c_void {
    let (send, sources) = mpsc::channel();
    start(Some(send), move |events, replies, cancelled| {
        serve(&sources, &events, replies, cancelled);
    })
}

/// Runs one script in an open context. Its calls and its result come from
/// poll, and the next one may start after that result.
///
/// # Safety
/// `script` must be a live handle from `jaal_quickjs_open`, and `source` a
/// readable NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn jaal_quickjs_run(
    script: *mut std::ffi::c_void,
    source: *const c_char,
) -> bool {
    let script = unsafe { &mut *script.cast::<Script>() };
    let Ok(source) = unsafe { CStr::from_ptr(source) }.to_str() else {
        return false;
    };
    let sources = script.sources.as_ref();
    source.len() <= SOURCE && sources.is_some_and(|sources| sources.send(source.to_owned()).is_ok())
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
    reply.len() <= REPLY && script.replies.send(reply.to_owned()).is_ok()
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

    /// Runs each script in one `repl` context. Every browser call gets
    /// `reply`.
    fn repl(reply: &str, scripts: &[&str]) -> Vec<Result<String, String>> {
        let (events, calls) = mpsc::channel();
        let (send, replies) = mpsc::channel();
        for _ in 0..8 {
            send.send(reply.to_owned()).unwrap();
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let sandbox = Sandbox::new(REPL_TIME, true, &events, replies, cancelled).unwrap();
        let mut results: Vec<_> = scripts
            .iter()
            .map(|script| sandbox.evaluate(script, REPL_TIME))
            .collect();
        drop((sandbox, events));
        results.extend(
            calls
                .iter()
                .map(|call| Ok(call.to_str().unwrap().to_owned())),
        );
        results
    }

    #[test]
    fn a_repl_keeps_its_bindings_and_prints_the_last_value() {
        let results = repl(
            "{}",
            &[
                "let total = 40; const add = n => { total += n };",
                "add(2); await null; total",
                "console.log('sum', total, {ok: true}); 'done'",
                "throw new Error('no luck')",
                "missing",
                "total",
            ],
        );
        assert_eq!(results[0], Ok(String::new()));
        assert_eq!(results[1], Ok("42".into()));
        assert_eq!(results[2], Ok("sum 42 {\"ok\":true}\ndone".into()));
        assert!(results[3].as_ref().unwrap_err().starts_with("no luck"));
        assert!(results[4].as_ref().unwrap_err().contains("missing"));
        assert_eq!(results[5], Ok("42".into()), "an error keeps the bindings");
    }

    #[test]
    fn a_repl_outlives_a_script_that_runs_out() {
        let results = repl(
            "{}",
            &[
                "var kept = 'kept'; console.log('before'); while (true) {}",
                "kept",
                "'x'.repeat(17 * 1024)",
                "kept",
            ],
        );
        let error = results[0].as_ref().unwrap_err();
        assert!(
            error.starts_with("before\n") && error.contains("250 ms"),
            "{error}"
        );
        assert_eq!(results[1], Ok("kept".into()));
        assert!(results[2].is_err());
        assert_eq!(results[3], Ok("kept".into()));
    }

    #[test]
    fn a_secret_handle_goes_into_a_fill_and_nowhere_else() {
        let results = repl(
            r#"{"text":"ok"}"#,
            &[
                "const key = secret('KEY'); const page = tab('t1');",
                "page.fill({e5: key}); page.type('e6', key); page.act([{type: 'fill', ref: 'e7', text: key}])",
            ],
        );
        let calls: Vec<_> = results[2..].iter().flatten().collect();
        assert_eq!(calls.len(), 3);
        assert!(
            calls
                .iter()
                .all(|call| call.contains(r#"\"text\":{\"secret\":\"KEY\"}"#))
        );

        for script in [
            "secret('KEY')",
            "`${secret('KEY')}`",
            "secret('KEY') + 'x'",
            "JSON.stringify({key: secret('KEY')})",
            "console.log(secret('KEY'))",
            "open(secret('KEY'))",
            "fetch(secret('KEY'))",
            "fetch('https://a.example/', {method: 'POST', body: secret('KEY')})",
            "fetch('https://a.example/', {headers: {A: `Bearer ${secret('KEY')}`}})",
            "fetch('https://a.example/', {credentials: secret('KEY')})",
            "tab('t1').find(secret('KEY'))",
            "tab('t1').act([{type: 'press', ref: 'e5', key: secret('KEY')}])",
            "secret('not a name')",
            "secret({toString: () => 'KEY'})",
        ] {
            let results = repl(r#"{"text":"ok"}"#, &[script]);
            assert!(results[0].is_err(), "{script}");
            assert_eq!(results.len(), 1, "{script} reached the browser");
        }
    }

    #[test]
    fn a_fetch_names_its_secret_and_reads_the_answer() {
        let reply = json!({
            "text": json!({"status":201, "headers":{"x-id":"7"}, "body":"{\"ok\":true}"}).to_string()
        });
        let results = repl(
            &reply.to_string(),
            &[
                "const r = await fetch('https://api.example.com/', {method: 'post', body: 'x', \
                 headers: {Authorization: ['Bearer ', secret('KEY')], Accept: 'text/plain'}}); \
               [r.status, r.ok, r.headers['x-id'], r.json().ok]",
            ],
        );
        assert_eq!(results[0], Ok(r#"[201,true,"7",true]"#.into()));
        let call: serde_json::Value = serde_json::from_str(results[1].as_ref().unwrap()).unwrap();
        let args: serde_json::Value = serde_json::from_str(call["args"].as_str().unwrap()).unwrap();
        assert_eq!(
            args,
            json!({
                "url":"https://api.example.com/", "verb":"POST", "body":"x",
                "headers":[["Authorization", ["Bearer ", {"secret":"KEY"}]], ["Accept", ["text/plain"]]],
            })
        );
    }

    #[test]
    fn a_repl_has_no_host_apis() {
        for script in [
            "require('node:fs')",
            "import('std')",
            "Function('return Bun')()",
            "__host('open', '{}')",
            "setTimeout(() => {}, 0)",
            "new Date()",
        ] {
            assert!(repl("{}", &[script])[0].is_err(), "{script}");
        }
    }

    #[test]
    fn a_promise_on_the_last_line_is_awaited() {
        let results = repl(
            "{}",
            &[
                "(async () => { await null; return 7; })()",
                "(async () => { throw new Error('lost'); })()",
            ],
        );
        assert_eq!(results[0], Ok("7".into()));
        assert!(
            results[1]
                .as_ref()
                .is_err_and(|error| error.contains("lost"))
        );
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
