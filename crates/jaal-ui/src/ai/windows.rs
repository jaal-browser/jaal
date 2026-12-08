use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::{io::FromRawHandle, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

use futures::channel::{mpsc as async_mpsc, oneshot};
use serde_json::{Value, json};
use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, ERROR_PIPE_LISTENING, LocalFree};
use windows_sys::Win32::Security::{
    Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
    SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_NOWAIT,
    PIPE_REJECT_REMOTE_CLIENTS, PeekNamedPipe, SetNamedPipeHandleState,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

type BrowserEvents = async_mpsc::UnboundedSender<Value>;
type Job = (
    Value,
    oneshot::Sender<Result<Value, String>>,
    Option<BrowserEvents>,
);
struct WorkerQueue {
    jobs: mpsc::Sender<Job>,
    stopped: Arc<AtomicBool>,
}

static WORKERS: OnceLock<Mutex<HashMap<PathBuf, WorkerQueue>>> = OnceLock::new();
const TIMEOUT: Duration = Duration::from_secs(36);
const TICK: Duration = Duration::from_millis(20);

pub(super) fn send(
    profile: &Path,
    request: Value,
    events: Option<BrowserEvents>,
) -> oneshot::Receiver<Result<Value, String>> {
    let mut workers = WORKERS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let tx = workers.entry(profile.to_owned()).or_insert_with(|| {
        let (tx, rx) = mpsc::channel();
        let profile = profile.to_owned();
        let stopped = Arc::new(AtomicBool::new(false));
        let worker_stop = stopped.clone();
        std::thread::spawn(move || supervise(&profile, rx, &worker_stop));
        WorkerQueue { jobs: tx, stopped }
    });
    let (reply, rx) = oneshot::channel();
    let _ = tx.jobs.send((request, reply, events));
    rx
}

/// Cancels requests already queued or waiting for a sidecar reply.
pub(super) fn stop(profile: &Path) {
    if let Some(workers) = WORKERS.get()
        && let Some(queue) = workers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(profile)
    {
        queue.stopped.store(true, Ordering::Release);
    }
}

fn supervise(profile: &Path, jobs: mpsc::Receiver<Job>, stopped: &AtomicBool) {
    let mut worker: Option<Worker> = None;
    while !stopped.load(Ordering::Acquire) {
        if let Some(child) = worker.as_mut()
            && !matches!(child.process.try_wait(), Ok(None))
        {
            worker.take();
            recover_runs(profile);
        }
        let delay = if worker
            .as_ref()
            .is_some_and(|child| !child.browser_events.is_empty())
        {
            TICK
        } else {
            Duration::from_secs(1)
        };
        match jobs.recv_timeout(delay) {
            Ok((request, reply, events)) => {
                let response = (|| -> io::Result<Result<Value, String>> {
                    check_stopped(stopped)?;
                    if worker.is_none() {
                        worker = Some(Worker::start(profile, stopped)?);
                    }
                    worker
                        .as_mut()
                        .expect("started above")
                        .submit(request, events, stopped)
                })();
                let response = response.unwrap_or_else(|error| {
                    worker.take();
                    if !stopped.load(Ordering::Acquire) {
                        recover_runs(profile);
                    }
                    Err(error.to_string())
                });
                let _ = reply.send(response);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(child) = worker.as_mut()
                    && !child.browser_events.is_empty()
                    && child.drain_browser_events().is_err()
                {
                    worker.take();
                    recover_runs(profile);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn check_stopped(stopped: &AtomicBool) -> io::Result<()> {
    if stopped.load(Ordering::Acquire) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "AI is off"));
    }
    Ok(())
}

fn recover_runs(profile: &Path) {
    if let Ok(db) = rusqlite::Connection::open_with_flags(
        profile.join("jaal-ai").join("jaal-ai.sqlite"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    ) {
        let _ = db.execute_batch(
            "BEGIN;
             UPDATE runs SET status='failed',error='jaal AI stopped during this reply' WHERE status='running';
             DELETE FROM approvals;
             COMMIT;",
        );
    }
}

struct Worker {
    pipe: File,
    process: Child,
    pending: Vec<u8>,
    browser_events: HashMap<String, BrowserEvents>,
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn create_pipe(pipe: &str) -> io::Result<File> {
    let mut descriptor = std::ptr::null_mut();
    // OW is Windows' Owner Rights SID. The default owner is inherited from
    // the browser token. A protected DACL and the remote-client flag admit
    // only the owner on this computer.
    let acl = wide("D:P(A;;GA;;;OW)");
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let handle = unsafe {
        CreateNamedPipeW(
            wide(pipe).as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            65_536,
            65_536,
            0,
            &attributes,
        )
    };
    let error = io::Error::last_os_error();
    unsafe { LocalFree(descriptor) };
    if handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return Err(error);
    }
    Ok(unsafe { File::from_raw_handle(handle) })
}

impl Worker {
    fn start(profile: &Path, stopped: &AtomicBool) -> io::Result<Self> {
        let name = format!(r"\\.\pipe\jaal-ai-v1-{}", super::id());
        let pipe = create_pipe(&name)?;
        let process = Command::new(super::providers::executable())
            .arg(name)
            .arg(profile)
            .arg(std::env::var("JAAL_AI_PROVIDER").unwrap_or_else(|_| "codex".into()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|error| {
                io::Error::new(error.kind(), format!("Could not start jaal AI: {error}"))
            })?;
        crate::log(&format!("ui: AI worker started (PID {})", process.id()));
        let mut worker = Self {
            pipe,
            process,
            pending: Vec::new(),
            browser_events: HashMap::new(),
        };
        use std::os::windows::io::AsRawHandle;
        let handle = worker.pipe.as_raw_handle();
        let until = Instant::now() + TIMEOUT;
        loop {
            check_stopped(stopped)?;
            if unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) } != 0 {
                break;
            }
            match io::Error::last_os_error()
                .raw_os_error()
                .map(|code| code as u32)
            {
                Some(ERROR_PIPE_CONNECTED) => break,
                Some(ERROR_PIPE_LISTENING)
                    if Instant::now() < until && worker.process.try_wait()?.is_none() =>
                {
                    std::thread::sleep(TICK);
                }
                _ => return Err(io::Error::other("jaal AI did not connect to the browser")),
            }
        }
        // Reads use PeekNamedPipe before consuming available bytes. Wait mode
        // gives writes reliable backpressure instead of silently short writes.
        let mode = 0;
        if unsafe { SetNamedPipeHandleState(handle, &mode, std::ptr::null(), std::ptr::null()) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        if worker.receive(until, stopped)?["kind"] != "ready" {
            return Err(io::Error::other(
                "jaal AI did not complete the pipe handshake",
            ));
        }
        Ok(worker)
    }

    fn submit(
        &mut self,
        mut request: Value,
        events: Option<BrowserEvents>,
        stopped: &AtomicBool,
    ) -> io::Result<Result<Value, String>> {
        check_stopped(stopped)?;
        if request["kind"] == "browser-result" {
            self.write(request)?;
            return Ok(Ok(Value::Null));
        }
        let run = request["runId"].as_str().map(str::to_owned);
        let registering_events = events.is_some();
        if let (Some(run), Some(events)) = (&run, events) {
            self.browser_events.insert(run.clone(), events);
        }
        let id = super::id();
        request["id"] = json!(id);
        self.write(request)?;
        let until = Instant::now() + TIMEOUT;
        loop {
            let response = self.receive(until, stopped)?;
            if response["kind"] == "result" && response["id"] == id {
                return Ok(match response["error"].as_str() {
                    Some(error) => {
                        if registering_events && let Some(run) = run {
                            self.browser_events.remove(&run);
                        }
                        Err(error.to_owned())
                    }
                    None => Ok(response["value"].clone()),
                });
            }
            self.route_browser_event(response);
        }
    }

    fn write(&mut self, mut value: Value) -> io::Result<()> {
        value["version"] = json!(1);
        let mut bytes = serde_json::to_vec(&value)?;
        bytes.push(b'\n');
        self.pipe.write_all(&bytes)
    }

    fn route_browser_event(&mut self, frame: Value) {
        let Some(run) = frame["runId"].as_str().map(str::to_owned) else {
            return;
        };
        match frame["kind"].as_str() {
            Some("browser-end") => {
                self.browser_events.remove(&run);
            }
            Some("browser-request" | "outside-result") => {
                if let Some(sender) = self.browser_events.get(&run) {
                    let _ = sender.unbounded_send(frame);
                }
            }
            _ => {}
        }
    }

    fn drain_browser_events(&mut self) -> io::Result<()> {
        while let Some(frame) = self.receive_available()? {
            self.route_browser_event(frame);
        }
        Ok(())
    }

    fn receive(&mut self, until: Instant, stopped: &AtomicBool) -> io::Result<Value> {
        loop {
            check_stopped(stopped)?;
            if let Some(frame) = self.receive_available()? {
                return Ok(frame);
            }
            if Instant::now() >= until {
                return Err(io::Error::other("jaal AI did not answer"));
            }
            std::thread::sleep(TICK);
        }
    }

    fn receive_available(&mut self) -> io::Result<Option<Value>> {
        use std::os::windows::io::AsRawHandle;
        loop {
            if let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
                let value: Value =
                    serde_json::from_slice(&self.pending.drain(..=end).collect::<Vec<_>>())?;
                if value["version"] != 1 {
                    return Err(io::Error::other("jaal AI protocol version mismatch"));
                }
                return Ok(Some(value));
            }
            if self.pending.len() > 1024 * 1024 {
                return Err(io::Error::other("jaal AI frame exceeds its size limit"));
            }
            let mut available = 0;
            if unsafe {
                PeekNamedPipe(
                    self.pipe.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    &mut available,
                    std::ptr::null_mut(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if available == 0 {
                return Ok(None);
            }
            let mut chunk = [0; 4096];
            let len = (available as usize).min(chunk.len());
            let read = self.pipe.read(&mut chunk[..len])?;
            self.pending.extend_from_slice(&chunk[..read]);
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        use std::os::windows::io::AsRawHandle;
        unsafe { DisconnectNamedPipe(self.pipe.as_raw_handle()) };
        for _ in 0..10 {
            if matches!(self.process.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(TICK);
        }
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
