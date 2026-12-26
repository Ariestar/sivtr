//! Native bridge between the sivtr desktop console and the local sivtr daemon.
//!
//! The TSX UI calls `Backend.request(JSON.stringify(request))` with the
//! externally-tagged `LocalRequest` shape used by `src/remote/protocol.rs`.
//! This crate never depends on the root `sivtr` binary crate: the daemon is
//! reached only over its local control listener and the `sivtr` executable is
//! invoked solely to start or restart it.

use std::env;
#[cfg(windows)]
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(not(windows))]
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use nsh_base as _;
use nsh_core::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

const PROTOCOL_VERSION: u32 = 10;
static RESTART_LOCK: Mutex<()> = Mutex::new(());
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const READ_TIMEOUT: Duration = Duration::from_secs(300);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
const RESPONSE_KEYS: [&str; 22] = [
    "Ok",
    "Status",
    "Json",
    "Share",
    "Shares",
    "Invitation",
    "Grants",
    "Grant",
    "Peers",
    "Peer",
    "Mount",
    "Mounts",
    "RemoteAdded",
    "RemoteTested",
    "Group",
    "Groups",
    "Members",
    "GroupShares",
    "GroupJoined",
    "GroupQuery",
    "Query",
    "Error",
];

/// Export surface imported by TSX as `import { Backend } from "sivtr-native"`.
#[native_module("sivtr-native")]
fn native(registry: &mut Registry) {
    registry.module::<Backend>();
}

/// Local daemon bridge for the sivtr console.
#[module]
pub struct Backend;

#[module]
impl Backend {
    /// Sends one externally-tagged local daemon request and returns the inner
    /// JSON response serialized as a string. Starts or restarts the daemon when
    /// its control file is missing, stale, or no longer accepting connections.
    pub async fn request(request_json: String) -> Result<String, String> {
        match blocking(move || request_blocking(&request_json)).await {
            Ok(result) => result,
            Err(error) => Err(format!("sivtr backend task failed: {error}")),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct DaemonInfo {
    #[serde(default)]
    port: u16,
    token: String,
    #[serde(default)]
    protocol_version: u32,
    #[serde(default = "default_transport")]
    transport: String,
    #[serde(default)]
    socket: Option<String>,
}

fn default_transport() -> String {
    "tcp".to_owned()
}

fn parse_daemon_info(text: &str) -> Option<DaemonInfo> {
    let info: DaemonInfo = serde_json::from_str(text).ok()?;
    if info.token.is_empty() {
        return None;
    }
    Some(info)
}

fn read_current_info(home: &Path) -> Option<DaemonInfo> {
    let text = std::fs::read_to_string(home.join("daemon.json")).ok()?;
    let info = parse_daemon_info(&text)?;
    (info.protocol_version == PROTOCOL_VERSION).then_some(info)
}

fn resolve_home(
    sivtr_home: Option<&str>,
    user_profile: Option<&str>,
    home: Option<&str>,
) -> PathBuf {
    if let Some(path) = sivtr_home.map(str::trim).filter(|value| !value.is_empty()) {
        return PathBuf::from(path);
    }
    let base = user_profile
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| home.map(str::trim).filter(|value| !value.is_empty()));
    match base {
        Some(base) => PathBuf::from(base).join(".sivtr"),
        None => PathBuf::from(".sivtr"),
    }
}

fn current_home() -> PathBuf {
    let sivtr_home = env::var("SIVTR_HOME").ok();
    let user_profile = env::var("USERPROFILE").ok();
    let home = env::var("HOME").ok();
    resolve_home(sivtr_home.as_deref(), user_profile.as_deref(), home.as_deref())
}

fn parse_request(request_json: &str) -> Result<Value, String> {
    let value: Value =
        serde_json::from_str(request_json).map_err(|_| "Invalid local request JSON".to_owned())?;
    match &value {
        Value::String(name) if !name.trim().is_empty() => Ok(value),
        Value::Object(map) if map.len() == 1 => Ok(value),
        _ => Err("Local request must be a request name or a single-key request object".to_owned()),
    }
}

fn envelope_value(info: &DaemonInfo, request: &Value) -> Value {
    json!({
        "token": info.token,
        "protocol_version": PROTOCOL_VERSION,
        "request": request,
    })
}

#[derive(Debug, PartialEq, Eq)]
enum ResponseError {
    Daemon(String),
    Protocol(String),
}

fn unwrap_response(response: Value) -> Result<Value, ResponseError> {
    let Some(object) = response.as_object() else {
        return Err(ResponseError::Protocol(
            "sivtr daemon returned an invalid response".to_owned(),
        ));
    };
    if let Some(error) = object.get("Error") {
        let message = match error {
            Value::String(message) if !message.is_empty() => message.clone(),
            Value::Object(details) => details
                .get("message")
                .and_then(Value::as_str)
                .filter(|message| !message.is_empty())
                .unwrap_or("sivtr daemon returned an error")
                .to_owned(),
            _ => "sivtr daemon returned an error".to_owned(),
        };
        return Err(ResponseError::Daemon(message));
    }
    for key in RESPONSE_KEYS {
        if let Some(value) = object.get(key) {
            return Ok(value.clone());
        }
    }
    Err(ResponseError::Protocol(
        "sivtr daemon returned an unrecognized response".to_owned(),
    ))
}

fn parse_response_line(line: &str) -> Result<Value, ResponseError> {
    let response: Value = serde_json::from_str(line).map_err(|_| {
        ResponseError::Protocol("Invalid response from sivtr daemon".to_owned())
    })?;
    unwrap_response(response)
}

#[derive(Debug)]
enum ExchangeError {
    Connection(String),
    Busy(String),
    Timeout(String),
    Daemon(String),
    Protocol(String),
}

impl ExchangeError {
    fn message(self) -> String {
        match self {
            Self::Connection(message)
            | Self::Busy(message)
            | Self::Timeout(message)
            | Self::Daemon(message)
            | Self::Protocol(message) => message,
        }
    }
}

trait ReadWrite: Read + Write + Send {}
impl<T: Read + Write + Send> ReadWrite for T {}

#[cfg(windows)]
fn open_pipe_file(info: &DaemonInfo) -> Result<std::fs::File, ExchangeError> {
    const ERROR_PIPE_BUSY: i32 = 231;
    let name = info.socket.as_deref().ok_or_else(|| {
        ExchangeError::Connection("sivtr daemon pipe name is missing".to_owned())
    })?;
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    loop {
        match OpenOptions::new().read(true).write(true).open(name) {
            Ok(stream) => return Ok(stream),
            Err(error)
                if error.raw_os_error() == Some(ERROR_PIPE_BUSY)
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY) => {
                return Err(ExchangeError::Busy(
                    "sivtr daemon is busy; retry shortly".to_owned(),
                ));
            }
            Err(_) => {
                return Err(ExchangeError::Connection(
                    "sivtr daemon is not responding; run `sivtr serve restart`".to_owned(),
                ));
            }
        }
    }
}

fn connect_stream(info: &DaemonInfo) -> Result<Box<dyn ReadWrite>, ExchangeError> {
    if info.transport == "pipe" {
        Err(ExchangeError::Connection(
            "named pipe daemon transport is not available on this platform".to_owned(),
        ))
    } else if info.transport == "unix" {
        #[cfg(unix)]
        {
            use std::os::unix::net::UnixStream;
            let path = info.socket.as_deref().ok_or_else(|| {
                ExchangeError::Connection("daemon socket path is missing".to_owned())
            })?;
            let path = path.to_owned();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(UnixStream::connect(path));
            });
            let stream = receiver
                .recv_timeout(CONNECT_TIMEOUT)
                .map_err(|_| {
                    ExchangeError::Connection(
                        "sivtr daemon is not responding; run `sivtr serve restart`".to_owned(),
                    )
                })?
                .map_err(|_| {
                    ExchangeError::Connection(
                        "sivtr daemon is not responding; run `sivtr serve restart`".to_owned(),
                    )
                })?;
            stream
                .set_read_timeout(Some(READ_TIMEOUT))
                .map_err(|error| ExchangeError::Connection(error.to_string()))?;
            stream
                .set_write_timeout(Some(WRITE_TIMEOUT))
                .map_err(|error| ExchangeError::Connection(error.to_string()))?;
            Ok(Box::new(stream))
        }
        #[cfg(not(unix))]
        {
            Err(ExchangeError::Connection(
                "unix daemon transport is not supported on this platform".to_owned(),
            ))
        }
    } else {
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), info.port);
        let stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|_| {
            ExchangeError::Connection(
                "sivtr daemon is not responding; run `sivtr serve restart`".to_owned(),
            )
        })?;
        stream
            .set_read_timeout(Some(READ_TIMEOUT))
            .map_err(|error| ExchangeError::Connection(error.to_string()))?;
        stream
            .set_write_timeout(Some(WRITE_TIMEOUT))
            .map_err(|error| ExchangeError::Connection(error.to_string()))?;
        Ok(Box::new(stream))
    }
}

fn encode_envelope(info: &DaemonInfo, request: &Value) -> Result<Vec<u8>, ExchangeError> {
    let envelope = envelope_value(info, request);
    let mut encoded = serde_json::to_vec(&envelope)
        .map_err(|_| ExchangeError::Protocol("Failed to encode local request".to_owned()))?;
    encoded.push(b'\n');
    Ok(encoded)
}

#[cfg(windows)]
fn exchange_value(info: &DaemonInfo, request: &Value) -> Result<Value, ExchangeError> {
    if info.transport == "pipe" {
        let file = open_pipe_file(info)?;
        return exchange_pipe_file(file, info, request);
    }
    exchange_stream(info, request)
}

#[cfg(not(windows))]
fn exchange_value(info: &DaemonInfo, request: &Value) -> Result<Value, ExchangeError> {
    exchange_stream(info, request)
}

#[cfg(windows)]
fn exchange_pipe_file(
    mut file: std::fs::File,
    info: &DaemonInfo,
    request: &Value,
) -> Result<Value, ExchangeError> {
    use windows_sys::Win32::Foundation::{
        CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE,
    };
    use windows_sys::Win32::System::IO::CancelSynchronousIo;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread};

    let encoded = encode_envelope(info, request)?;
    file.write_all(&encoded)
        .and_then(|_| file.flush())
        .map_err(|error| ExchangeError::Connection(error.to_string()))?;

    let (sender, receiver) = mpsc::channel();
    let (thread_sender, thread_receiver) = mpsc::channel::<Option<usize>>();
    let reader = std::thread::spawn(move || {
        let process = unsafe { GetCurrentProcess() };
        let mut duplicate: HANDLE = std::ptr::null_mut();
        let duplicated = unsafe {
            DuplicateHandle(
                process,
                GetCurrentThread(),
                process,
                &mut duplicate,
                0,
                0,
                DUPLICATE_SAME_ACCESS,
            )
        };
        let handle = (duplicated != 0).then_some(duplicate as usize);
        let _ = thread_sender.send(handle);
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        let result = reader.read_line(&mut line).map(|_| line).map_err(|error| {
            ExchangeError::Connection(error.to_string())
        });
        let _ = sender.send(result);
        if duplicated != 0 {
            unsafe {
                CloseHandle(duplicate);
            }
        }
    });
    let thread_handle = thread_receiver
        .recv_timeout(CONNECT_TIMEOUT)
        .map_err(|_| {
            ExchangeError::Connection(
                "sivtr daemon is not responding; run `sivtr serve restart`".to_owned(),
            )
        })?;
    let line_result = match receiver.recv_timeout(READ_TIMEOUT) {
        Ok(result) => {
            let _ = reader.join();
            result
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            if let Some(handle) = thread_handle {
                unsafe {
                    CancelSynchronousIo(handle as HANDLE);
                }
            }
            let _ = reader.join();
            return Err(ExchangeError::Timeout(
                "sivtr daemon request timed out".to_owned(),
            ));
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = reader.join();
            return Err(ExchangeError::Connection(
                "sivtr daemon closed the local connection".to_owned(),
            ));
        }
    };
    parse_response(line_result?)
}

fn exchange_stream(info: &DaemonInfo, request: &Value) -> Result<Value, ExchangeError> {
    let mut stream = connect_stream(info)?;
    let encoded = encode_envelope(info, request)?;
    stream
        .write_all(&encoded)
        .and_then(|_| stream.flush())
        .map_err(|error| ExchangeError::Connection(error.to_string()))?;

    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        let result = reader.read_line(&mut line).map(|_| line).map_err(|error| {
            ExchangeError::Connection(error.to_string())
        });
        let _ = sender.send(result);
    });
    let line = match receiver.recv_timeout(READ_TIMEOUT) {
        Ok(result) => result?,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            return Err(ExchangeError::Timeout(
                "sivtr daemon request timed out".to_owned(),
            ));
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            return Err(ExchangeError::Connection(
                "sivtr daemon closed the local connection".to_owned(),
            ));
        }
    };
    parse_response(line)
}

fn parse_response(line: String) -> Result<Value, ExchangeError> {
    if line.trim().is_empty() {
        return Err(ExchangeError::Connection(
            "sivtr daemon closed the local connection".to_owned(),
        ));
    }
    parse_response_line(&line).map_err(|error| match error {
        ResponseError::Daemon(message) => ExchangeError::Daemon(message),
        ResponseError::Protocol(message) => ExchangeError::Protocol(message),
    })
}

fn binary_name() -> &'static str {
    if cfg!(windows) { "sivtr.exe" } else { "sivtr" }
}

fn binary_cli_name() -> &'static str {
    if cfg!(windows) { "sivtr-cli.exe" } else { "sivtr-cli" }
}

fn same_path(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    #[cfg(windows)]
    {
        left.to_string_lossy().eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn binary_candidates(current_exe: Option<&Path>, cwd: Option<&Path>) -> Vec<PathBuf> {
    let name = binary_name();
    let cli_name = binary_cli_name();
    let mut candidates = Vec::new();
    let mut push = |path: PathBuf| {
        if current_exe.is_some_and(|current| same_path(current, &path)) {
            return;
        }
        if !candidates.contains(&path) {
            candidates.push(path);
        }
    };
    if let Some(current) = current_exe {
        if let Some(parent) = current.parent() {
            // The packaged app itself is named like the CLI on Windows, so check
            // distinct sidecar names before the generic sibling path.
            push(parent.join(cli_name));
            push(parent.join("bin").join(name));
            push(parent.join(name));
        }
        for ancestor in current.ancestors().skip(1) {
            push(ancestor.join("target").join("debug").join(name));
            push(ancestor.join("target").join("release").join(name));
        }
    }
    if let Some(cwd) = cwd {
        for ancestor in cwd.ancestors() {
            push(ancestor.join("target").join("debug").join(name));
            push(ancestor.join("target").join("release").join(name));
        }
    }
    candidates
}

fn locate_sivtr_binary() -> PathBuf {
    if let Some(configured) = env::var_os("SIVTR_BIN").filter(|value| !value.is_empty()) {
        return PathBuf::from(configured);
    }
    let current_exe = env::current_exe().ok();
    let cwd = env::current_dir().ok();
    for candidate in binary_candidates(current_exe.as_deref(), cwd.as_deref()) {
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from(binary_name())
}

#[cfg(windows)]
fn quote_windows_arg(arg: &str) -> String {
    if !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => {
                backslashes += 1;
                out.push('\\');
            }
            '"' => {
                for _ in 0..=backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push('"');
            }
            _ => {
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..backslashes {
        out.push('\\');
    }
    out.push('"');
    out
}

#[cfg(windows)]
fn windows_environment_block(home: &Path) -> Vec<u16> {
    let mut vars: Vec<(String, std::ffi::OsString)> = env::vars_os()
        .map(|(key, value)| (key.to_string_lossy().into_owned(), value))
        .collect();
    vars.retain(|(key, _)| !key.eq_ignore_ascii_case("SIVTR_HOME"));
    vars.push((
        "SIVTR_HOME".to_owned(),
        home.as_os_str().to_os_string(),
    ));
    vars.sort_by(|left, right| {
        left.0
            .to_ascii_lowercase()
            .cmp(&right.0.to_ascii_lowercase())
    });
    let mut block: Vec<u16> = Vec::new();
    for (key, value) in vars {
        block.extend(key.encode_utf16());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

#[cfg(windows)]
fn run_serve(home: &Path, action: &str) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{
        CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
        InitializeProcThreadAttributeList, UpdateProcThreadAttribute, WaitForSingleObject,
        CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT,
        INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
        PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    };

    let binary = locate_sivtr_binary();
    let command_line = format!(
        "{} serve {action}",
        quote_windows_arg(&binary.to_string_lossy())
    );
    let mut command_wide: Vec<u16> = command_line.encode_utf16().chain(std::iter::once(0)).collect();
    let mut environment = windows_environment_block(home);

    // Give the CLI valid NUL stdio handles and restrict inheritance to that
    // single handle. Otherwise Windows copies every inheritable handle from
    // the NSH host into `serve start`, and its detached daemon inherits them
    // too, keeping host pipes open after the app exits.
    let nul = OpenOptions::new()
        .read(true)
        .write(true)
        .open("NUL")
        .map_err(|error| format!("Failed to open NUL for `sivtr serve {action}`: {error}"))?;
    let nul_handle = nul.as_raw_handle() as HANDLE;
    // SAFETY: nul_handle is a valid handle owned by `nul`.
    if unsafe { SetHandleInformation(nul_handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
        return Err(format!(
            "Failed to prepare `sivtr serve {action}`: {}",
            std::io::Error::last_os_error()
        ));
    }

    let mut attribute_size: usize = 0;
    // SAFETY: a null list with a non-zero count query only writes the size.
    unsafe {
        InitializeProcThreadAttributeList(
            std::ptr::null_mut(),
            1,
            0,
            &mut attribute_size,
        );
    }
    if attribute_size == 0 {
        return Err("Failed to size the process attribute list".to_owned());
    }
    let mut attribute_buffer = vec![0u8; attribute_size];
    let attribute_list = attribute_buffer.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
    // SAFETY: attribute_list points to a buffer of the size the API asked for.
    if unsafe { InitializeProcThreadAttributeList(attribute_list, 1, 0, &mut attribute_size) } == 0
    {
        return Err(format!(
            "Failed to initialize the process attribute list: {}",
            std::io::Error::last_os_error()
        ));
    }
    let inherited_handles = [nul_handle];
    // SAFETY: the attribute list is initialized and handles stay alive until
    // CreateProcessW returns.
    let attribute_ok = unsafe {
        UpdateProcThreadAttribute(
            attribute_list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            inherited_handles.as_ptr() as *const core::ffi::c_void,
            std::mem::size_of_val(&inherited_handles),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if attribute_ok == 0 {
        let error = std::io::Error::last_os_error();
        // SAFETY: the attribute list was initialized above.
        unsafe { DeleteProcThreadAttributeList(attribute_list) };
        return Err(format!(
            "Failed to restrict inherited handles for `sivtr serve {action}`: {error}"
        ));
    }

    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = nul_handle;
    startup.StartupInfo.hStdOutput = nul_handle;
    startup.StartupInfo.hStdError = nul_handle;
    startup.lpAttributeList = attribute_list;
    let mut process_info = PROCESS_INFORMATION::default();
    // SAFETY: all pointers reference live buffers for the duration of the call.
    let created = unsafe {
        CreateProcessW(
            std::ptr::null(),
            command_wide.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
            environment.as_mut_ptr() as *const core::ffi::c_void,
            std::ptr::null(),
            &startup.StartupInfo,
            &mut process_info,
        )
    };
    // SAFETY: the attribute list was initialized above and is no longer needed.
    unsafe { DeleteProcThreadAttributeList(attribute_list) };
    if created == 0 {
        return Err(format!(
            "Failed to run `sivtr serve {action}`: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: process_info holds valid handles returned by CreateProcessW.
    unsafe {
        let waited = WaitForSingleObject(process_info.hProcess, INFINITE);
        let mut code: u32 = 0;
        let exit_code_ok = GetExitCodeProcess(process_info.hProcess, &mut code);
        CloseHandle(process_info.hThread);
        CloseHandle(process_info.hProcess);
        if waited != WAIT_OBJECT_0 || exit_code_ok == 0 {
            return Err(format!("Failed to wait for `sivtr serve {action}`"));
        }
        if code != 0 {
            return Err(format!("`sivtr serve {action}` exited with code {code}"));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn run_serve(home: &Path, action: &str) -> Result<(), String> {
    let binary = locate_sivtr_binary();
    let status = Command::new(&binary)
        .arg("serve")
        .arg(action)
        .env("SIVTR_HOME", home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("Failed to run `sivtr serve {action}`: {error}"))?;
    if !status.success() {
        return Err(format!("`sivtr serve {action}` exited with {status}"));
    }
    Ok(())
}

fn exchange_after_start(home: &Path, request: &Value) -> Result<Value, String> {
    let info = read_current_info(home)
        .ok_or_else(|| "sivtr daemon did not publish the current local protocol".to_owned())?;
    exchange_value(&info, request).map_err(ExchangeError::message)
}

fn request_blocking(request_json: &str) -> Result<String, String> {
    let request = parse_request(request_json)?;
    let home = current_home();

    if let Some(info) = read_current_info(&home) {
        return match exchange_value(&info, &request) {
            Ok(value) => serialize_response(value),
            Err(ExchangeError::Connection(_)) => {
                restart_and_exchange(&home, &request).and_then(serialize_response)
            }
            Err(error) => Err(error.message()),
        };
    }

    run_serve(&home, "start")?;
    let info = read_current_info(&home)
        .ok_or_else(|| "sivtr daemon did not publish the current local protocol".to_owned())?;
    match exchange_value(&info, &request) {
        Ok(value) => serialize_response(value),
        Err(ExchangeError::Connection(_)) => {
            restart_and_exchange(&home, &request).and_then(serialize_response)
        }
        Err(error) => Err(error.message()),
    }
}

fn restart_and_exchange(home: &Path, request: &Value) -> Result<Value, String> {
    let _guard = RESTART_LOCK
        .lock()
        .map_err(|_| "sivtr daemon restart lock poisoned".to_owned())?;
    if let Some(info) = read_current_info(home) {
        if let Ok(value) = exchange_value(&info, request) {
            return Ok(value);
        }
    }
    run_serve(home, "restart")?;
    exchange_after_start(home, request)
}

fn serialize_response(value: Value) -> Result<String, String> {
    serde_json::to_string(&value)
        .map_err(|_| "sivtr daemon response could not be encoded as JSON".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> DaemonInfo {
        DaemonInfo {
            port: 4321,
            token: "fixture-token".to_owned(),
            protocol_version: 8,
            transport: "tcp".to_owned(),
            socket: None,
        }
    }

    #[test]
    fn parses_unit_and_struct_request_shapes() {
        assert_eq!(
            parse_request("\"SystemInfo\"").expect("unit request"),
            Value::String("SystemInfo".to_owned())
        );
        let value = parse_request(r#"{"Thread":{"request":{"op":"thread_list"}}}"#)
            .expect("thread request");
        assert_eq!(value["Thread"]["request"]["op"], "thread_list");
        let storage = parse_request(r#"{"StorageAction":{"action":"vacuum"}}"#)
            .expect("storage request");
        assert_eq!(storage["StorageAction"]["action"], "vacuum");
    }

    #[test]
    fn rejects_malformed_request_json() {
        assert!(parse_request("not-json").is_err());
        assert!(parse_request("null").is_err());
        assert!(parse_request("42").is_err());
        assert!(parse_request("[]").is_err());
        assert!(parse_request(r#""""#).is_err());
        assert!(parse_request(r#"{"Thread":{},"StorageStatus":{}}"#).is_err());
    }

    #[test]
    fn envelope_uses_current_protocol_version() {
        let request = Value::String("SystemInfo".to_owned());
        let envelope = envelope_value(&info(), &request);
        assert_eq!(envelope["protocol_version"], PROTOCOL_VERSION);
        assert_eq!(envelope["token"], "fixture-token");
        assert_eq!(envelope["request"], "SystemInfo");
    }

    #[test]
    fn unwraps_known_response_envelopes() {
        assert_eq!(
            unwrap_response(json!({"Ok": null})).expect("ok"),
            Value::Null
        );
        assert_eq!(
            unwrap_response(json!({"Json": {"threads": 3}})).expect("json"),
            json!({"threads": 3})
        );
        assert_eq!(
            unwrap_response(json!({"Shares": []})).expect("shares"),
            json!([])
        );
        assert!(unwrap_response(json!({"Query": {"records": []}})).is_ok());
    }

    #[test]
    fn maps_daemon_errors_to_messages() {
        assert_eq!(
            unwrap_response(json!({"Error": {"message": "boom"}})),
            Err(ResponseError::Daemon("boom".to_owned()))
        );
        assert_eq!(
            unwrap_response(json!({"Error": "raw error"})),
            Err(ResponseError::Daemon("raw error".to_owned()))
        );
        assert_eq!(
            unwrap_response(json!({"Error": {}})),
            Err(ResponseError::Daemon(
                "sivtr daemon returned an error".to_owned()
            ))
        );
    }

    #[test]
    fn rejects_unrecognized_responses() {
        assert!(matches!(
            unwrap_response(json!({"Unknown": 1})),
            Err(ResponseError::Protocol(_))
        ));
        assert!(matches!(
            unwrap_response(json!({})),
            Err(ResponseError::Protocol(_))
        ));
        assert!(matches!(
            unwrap_response(json!([])),
            Err(ResponseError::Protocol(_))
        ));
        assert!(matches!(
            parse_response_line("not-json"),
            Err(ResponseError::Protocol(_))
        ));
    }

    #[test]
    fn resolves_home_from_environment_precedence() {
        assert_eq!(
            resolve_home(Some(" /tmp/sivtr "), Some("/home/u"), Some("/home/u")),
            PathBuf::from("/tmp/sivtr")
        );
        assert_eq!(
            resolve_home(Some("  "), Some("C:/Users/Ada"), Some("/home/ada")),
            PathBuf::from("C:/Users/Ada").join(".sivtr")
        );
        assert_eq!(
            resolve_home(None, None, Some("/home/ada")),
            PathBuf::from("/home/ada").join(".sivtr")
        );
        assert_eq!(resolve_home(None, None, None), PathBuf::from(".sivtr"));
    }

    #[test]
    fn parses_daemon_info_and_requires_a_token() {
        let parsed = parse_daemon_info(
            r#"{"port":5000,"token":"t","protocol_version":10,"transport":"pipe","socket":"sivtr-test"}"#,
        )
        .expect("valid daemon info");
        assert_eq!(parsed.port, 5000);
        assert_eq!(parsed.token, "t");
        assert_eq!(parsed.transport, "pipe");
        assert_eq!(parsed.socket.as_deref(), Some("sivtr-test"));
        assert!(parse_daemon_info(r#"{"token":""}"#).is_none());
        assert!(parse_daemon_info("not-json").is_none());
    }

    #[test]
    fn binary_candidates_prefer_cwd_and_current_exe_ancestors() {
        let cwd = Path::new("/work/tree/desktop");
        let exe = Path::new("/work/tree/desktop/.nsh/out/host.exe");
        let candidates = binary_candidates(Some(exe), Some(cwd));
        let expected = Path::new("/work/tree")
            .join("target")
            .join("debug")
            .join(binary_name());
        assert!(candidates.contains(&expected));
    }

    #[test]
    fn binary_candidates_skip_the_running_app_and_allow_cli_sidecar_names() {
        let out = Path::new("/work/tree/desktop/.nsh/out");
        let current = out.join(binary_name());
        let candidates = binary_candidates(Some(&current), Some(Path::new("/work/tree/desktop")));
        assert!(!candidates.contains(&current));
        assert!(candidates.contains(&out.join(binary_cli_name())));
        assert!(candidates.contains(&out.join("bin").join(binary_name())));
    }

    #[cfg(windows)]
    #[test]
    fn quotes_windows_command_line_arguments() {
        assert_eq!(quote_windows_arg("sivtr.exe"), "sivtr.exe");
        assert_eq!(
            quote_windows_arg("C:\\Program Files\\sivtr\\sivtr.exe"),
            "\"C:\\Program Files\\sivtr\\sivtr.exe\""
        );
        assert_eq!(quote_windows_arg("a\\\"b"), "\"a\\\\\\\"b\"");
    }
}
