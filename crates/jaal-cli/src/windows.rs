use std::{
    fs::{File, OpenOptions},
    io::{self, BufReader, Read},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use windows_sys::Win32::{
    Foundation::{
        ERROR_NO_DATA, ERROR_NOT_FOUND, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE,
        LocalFree,
    },
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        Credentials::{
            CRED_PERSIST_LOCAL_MACHINE, CRED_PERSIST_SESSION, CRED_TYPE_GENERIC, CREDENTIALW,
            CredFree, CredReadW, CredWriteW,
        },
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_GROUPS, TOKEN_QUERY, TOKEN_STATISTICS,
        TOKEN_USER, TokenLogonSid, TokenStatistics, TokenUser,
    },
    Storage::FileSystem::{
        CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_FIRST_PIPE_INSTANCE,
        FILE_GENERIC_WRITE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION,
    },
    System::{
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId,
            GetNamedPipeServerProcessId, PIPE_REJECT_REMOTE_CLIENTS, PeekNamedPipe,
        },
        Threading::{
            GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    },
};

use crate::{Envelope, NO_ANSWER, REPLY_LIMIT, REQUEST_LIMIT, Reply, read_request, write_frame};

/// How long jaal may hold one reply: a script's 120 seconds, and some to say
/// how it ended.
const REPLY_WAIT: Duration = Duration::from_secs(130);

pub struct Incoming {
    pub executable: String,
    pub envelope: Envelope,
    pub reply: mpsc::SyncSender<Reply>,
}

pub fn fixture_suffix() -> io::Result<String> {
    match std::env::var("JAAL_A5_FIXTURE") {
        Err(std::env::VarError::NotPresent) => Ok(String::new()),
        Ok(value)
            if !value.is_empty()
                && value.len() <= 32
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
        {
            Ok(format!("-fixture-{value}"))
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid A5 fixture name",
        )),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Logon {
    high: u32,
    low: u32,
}

impl Logon {
    fn of_process(process: HANDLE) -> io::Result<Self> {
        let token = process_token(process)?;
        let mut stats = TOKEN_STATISTICS::default();
        let mut length = 0;
        if unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenStatistics,
                (&mut stats as *mut TOKEN_STATISTICS).cast(),
                std::mem::size_of_val(&stats) as u32,
                &mut length,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            high: stats.AuthenticationId.HighPart as u32,
            low: stats.AuthenticationId.LowPart,
        })
    }

    fn current() -> io::Result<Self> {
        Self::of_process(unsafe { GetCurrentProcess() })
    }

    fn endpoint(self, suffix: &str) -> String {
        format!(r"\\.\pipe\jaal-agent-v1-{}-{}{suffix}", self.high, self.low)
    }
}

fn process_token(process: HANDLE) -> io::Result<OwnedHandle> {
    let mut token = ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

pub(crate) fn create_user_file(path: &std::path::Path) -> io::Result<File> {
    use std::os::windows::ffi::OsStrExt;
    let token = process_token(unsafe { GetCurrentProcess() })?;
    let mut length = 0;
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            ptr::null_mut(),
            0,
            &mut length,
        )
    };
    if length < std::mem::size_of::<TOKEN_USER>() as u32 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (length as usize).div_ceil(std::mem::size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    let mut sid = ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut sid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let sid_text = take_sid_string(sid);
    let sddl = wide(&format!("O:{sid_text}D:P(A;;FA;;;{sid_text})"));
    let mut descriptor = ptr::null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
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
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let handle = unsafe {
        CreateFileW(
            path.as_ptr(),
            FILE_GENERIC_WRITE,
            0,
            &attributes,
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        )
    };
    let error = io::Error::last_os_error();
    unsafe { LocalFree(descriptor) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(error);
    }
    Ok(unsafe { File::from_raw_handle(handle) })
}

fn logon_sid() -> io::Result<String> {
    let token = process_token(unsafe { GetCurrentProcess() })?;
    let mut length = 0;
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenLogonSid,
            ptr::null_mut(),
            0,
            &mut length,
        )
    };
    if length < std::mem::size_of::<TOKEN_GROUPS>() as u32 {
        return Err(io::Error::last_os_error());
    }
    let mut buffer = vec![0usize; (length as usize).div_ceil(std::mem::size_of::<usize>())];
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenLogonSid,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let groups = unsafe { &*buffer.as_ptr().cast::<TOKEN_GROUPS>() };
    let mut sid = ptr::null_mut();
    if groups.GroupCount != 1
        || unsafe { ConvertSidToStringSidW(groups.Groups[0].Sid, &mut sid) } == 0
    {
        return Err(io::Error::other(
            "Could not read the current Windows logon SID",
        ));
    }
    Ok(take_sid_string(sid))
}

fn take_sid_string(sid: *mut u16) -> String {
    let size = (0..)
        .take_while(|&offset| unsafe { *sid.add(offset) } != 0)
        .count();
    let result = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(sid, size) });
    unsafe { LocalFree(sid.cast()) };
    result
}

fn peer(pipe: &File, server: bool, logon: Logon) -> io::Result<OwnedHandle> {
    let mut pid = 0;
    let get_pid = if server {
        GetNamedPipeServerProcessId
    } else {
        GetNamedPipeClientProcessId
    };
    if unsafe { get_pid(pipe.as_raw_handle(), &mut pid) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    if Logon::of_process(process.as_raw_handle())? != logon {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Pipe peer uses another logon",
        ));
    }
    Ok(process)
}

pub(crate) fn connect(suffix: &str) -> io::Result<File> {
    let logon = Logon::current()?;
    let pipe = OpenOptions::new()
        .read(true)
        .write(true)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(logon.endpoint(suffix))?;
    peer(&pipe, true, logon)?;
    Ok(pipe)
}

pub struct PipeListener {
    logon: Logon,
    name: String,
    sid: String,
    next: File,
}

impl PipeListener {
    pub fn bind(suffix: &str) -> io::Result<Self> {
        let logon = Logon::current()?;
        let name = logon.endpoint(suffix);
        let sid = logon_sid()?;
        let next = create(&name, &sid, FILE_FLAG_FIRST_PIPE_INSTANCE)?;
        Ok(Self {
            logon,
            name,
            sid,
            next,
        })
    }

    pub fn accept(&mut self) -> io::Result<(File, String)> {
        loop {
            let connected = unsafe { ConnectNamedPipe(self.next.as_raw_handle(), ptr::null_mut()) };
            let mut disconnected = false;
            if connected == 0 {
                let error = io::Error::last_os_error();
                match error.raw_os_error().map(|code| code as u32) {
                    Some(ERROR_PIPE_CONNECTED) => {}
                    Some(ERROR_NO_DATA) => disconnected = true,
                    _ => return Err(error),
                }
            }
            let next = create(&self.name, &self.sid, 0)?;
            let connected = std::mem::replace(&mut self.next, next);
            if disconnected {
                continue;
            }
            // The process may exit between connecting and resolving its image.
            // That invalidates this connection, not the next listening instance.
            if let Ok(path) = client_executable(&connected, self.logon) {
                return Ok((connected, path));
            }
        }
    }

    pub fn serve(mut self, send: impl Fn(Incoming) -> bool + Send + Sync + 'static) {
        let send = Arc::new(send);
        let active = Arc::new(AtomicUsize::new(0));
        while let Ok((pipe, executable)) = self.accept() {
            if active.load(Ordering::Relaxed) >= 8 {
                continue;
            }
            active.fetch_add(1, Ordering::Relaxed);
            let active = active.clone();
            let send = send.clone();
            std::thread::spawn(move || {
                let _ = exchange(pipe, executable, &*send);
                active.fetch_sub(1, Ordering::Relaxed);
            });
        }
    }
}

fn client_executable(pipe: &File, logon: Logon) -> io::Result<String> {
    let process = peer(pipe, false, logon)?;
    let mut path = vec![0; 32_768];
    let mut len = path.len() as u32;
    if unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut len)
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(String::from_utf16_lossy(&path[..len as usize]))
}

fn exchange(
    mut pipe: File,
    executable: String,
    send: &impl Fn(Incoming) -> bool,
) -> io::Result<()> {
    let mut bytes = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mut available = 0;
        if unsafe {
            PeekNamedPipe(
                pipe.as_raw_handle(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                &mut available,
                ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if available == 0 {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Incomplete agent request",
                ));
            }
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let mut chunk = [0; 4096];
        let limit = (available as usize).min(chunk.len());
        let len = pipe.read(&mut chunk[..limit])?;
        bytes.extend_from_slice(&chunk[..len]);
        if bytes.len() > REQUEST_LIMIT || bytes.contains(&b'\n') {
            break;
        }
    }
    let envelope = read_request(&mut BufReader::new(bytes.as_slice()))?;
    let (reply, response) = mpsc::sync_channel(1);
    if !send(Incoming {
        executable,
        envelope,
        reply,
    }) {
        return Err(io::Error::new(io::ErrorKind::BrokenPipe, "jaal is closing"));
    }
    let response = response
        .recv_timeout(REPLY_WAIT)
        .unwrap_or_else(|_| Reply::Error {
            message: NO_ANSWER.into(),
        });
    write_frame(&mut pipe, &response, REPLY_LIMIT)
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn credential_target() -> io::Result<Vec<u16>> {
    let path = std::env::current_exe()?;
    Ok(wide(&format!(
        "jaal.agent.v1{}:{}",
        fixture_suffix()?,
        path.display()
    )))
}

pub(crate) fn credential() -> io::Result<Option<String>> {
    let target = credential_target()?;
    let mut credential = ptr::null_mut();
    if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_NOT_FOUND as i32) {
            return Ok(None);
        }
        return Err(error);
    }
    let data = unsafe { &*credential };
    let result = if data.CredentialBlobSize == 36 && !data.CredentialBlob.is_null() {
        let bytes = unsafe { std::slice::from_raw_parts(data.CredentialBlob, 36) };
        std::str::from_utf8(bytes).ok().map(str::to_owned)
    } else {
        None
    };
    unsafe { CredFree(credential.cast()) };
    Ok(result)
}

pub(crate) fn save_credential(value: &str) -> io::Result<()> {
    if value.len() != 36 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid pairing credential",
        ));
    }
    let mut target = credential_target()?;
    let mut blob = value.as_bytes().to_vec();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: if fixture_suffix()?.is_empty() {
            CRED_PERSIST_LOCAL_MACHINE
        } else {
            CRED_PERSIST_SESSION
        },
        ..CREDENTIALW::default()
    };
    if unsafe { CredWriteW(&credential, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn create(name: &str, sid: &str, flags: u32) -> io::Result<File> {
    // The logon SID identifies one Windows sign-in, including another sign-in
    // by the same username. First-instance creation reserves the pipe name.
    let acl = wide(&format!("D:P(A;;GA;;;{sid})"));
    let mut descriptor = ptr::null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            ptr::null_mut(),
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
            wide(name).as_ptr(),
            PIPE_ACCESS_DUPLEX | flags,
            PIPE_REJECT_REMOTE_CLIENTS,
            16,
            65_536,
            65_536,
            0,
            &attributes,
        )
    };
    let error = io::Error::last_os_error();
    unsafe { LocalFree(descriptor) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(error);
    }
    Ok(unsafe { File::from_raw_handle(handle) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Request, VERSION, read_frame};
    use serde_json::json;
    use std::{io::BufReader, sync::mpsc, thread, time::Duration};

    #[test]
    fn the_listener_accepts_another_client_after_an_early_disconnect() {
        let suffix = format!("-test-early-disconnect-{}", std::process::id());
        let mut listener = PipeListener::bind(&suffix).unwrap();
        drop(connect(&suffix).unwrap());

        let server = thread::spawn(move || listener.accept());
        let deadline = Instant::now() + Duration::from_secs(5);
        let pipe = loop {
            match connect(&suffix) {
                Ok(pipe) => break pipe,
                Err(error) if Instant::now() >= deadline => panic!("Could not reconnect: {error}"),
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        };
        let (_server_pipe, executable) = server.join().unwrap().unwrap();
        assert_eq!(
            std::path::Path::new(&executable),
            std::env::current_exe().unwrap()
        );
        drop(pipe);
    }

    #[test]
    fn logon_pipe_transports_versioned_requests_and_replies() {
        let suffix = format!("-test-{}", std::process::id());
        let mut listener = PipeListener::bind(&suffix).unwrap();
        assert!(PipeListener::bind(&suffix).is_err());
        let (release, wait) = mpsc::channel();
        let server = thread::spawn(move || {
            let (pipe, path) = listener.accept().unwrap();
            assert_eq!(
                std::path::Path::new(&path),
                std::env::current_exe().unwrap()
            );
            let mut pipe = BufReader::new(pipe);
            assert_eq!(read_request(&mut pipe).unwrap().request, Request::Status {});
            write_frame(
                pipe.get_mut(),
                &Reply::Ok {
                    value: json!("fixture"),
                },
                REPLY_LIMIT,
            )
            .unwrap();
            wait.recv_timeout(Duration::from_secs(5)).unwrap();
        });
        let mut pipe = connect(&suffix).unwrap();
        write_frame(
            &mut pipe,
            &Envelope {
                version: VERSION,
                id: "fixture".into(),
                credential: None,
                client: None,
                conversation: None,
                session_title: None,
                request: Request::Status {},
            },
            REQUEST_LIMIT,
        )
        .unwrap();
        let reply: Reply = read_frame(&mut BufReader::new(pipe), REPLY_LIMIT).unwrap();
        assert!(matches!(reply, Reply::Ok { value } if value == "fixture"));
        release.send(()).unwrap();
        server.join().unwrap();
    }
}
