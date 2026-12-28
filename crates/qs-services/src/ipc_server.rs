//! Windows Named Pipe (`\\.\pipe\quickshell-win`) IPC server and synchronous client.
//! Uses newline-delimited JSON framing over `CreateNamedPipeW` / `ConnectNamedPipe` / `CreateFileW`.

use crate::{ServiceError, ServiceResult};
use qs_core::ipc::{IpcRequest, IpcResponse, PIPE_NAME};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_BROKEN_PIPE, ERROR_MORE_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
    GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, FlushFileBuffers, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT, WaitNamedPipeW,
};
use windows_core::PCWSTR;

const PIPE_BUFFER_SIZE: u32 = 65_536;
const MAX_LINE_BYTES: usize = 1024 * 1024;
const DEFAULT_CONNECT_TIMEOUT_MS: u32 = 2_000;

struct PipeHandle(HANDLE);

unsafe impl Send for PipeHandle {}

impl PipeHandle {
    fn is_valid(&self) -> bool {
        !self.0.is_invalid() && self.0 != INVALID_HANDLE_VALUE
    }
}

impl Drop for PipeHandle {
    fn drop(&mut self) {
        if self.is_valid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn create_pipe_instance(pipe_wide: &[u16]) -> ServiceResult<PipeHandle> {
    let handle = unsafe {
        CreateNamedPipeW(
            PCWSTR(pipe_wide.as_ptr()),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
            PIPE_UNLIMITED_INSTANCES,
            PIPE_BUFFER_SIZE,
            PIPE_BUFFER_SIZE,
            1_000,
            None,
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
        return Err(ServiceError::from(windows_core::Error::from_thread()));
    }
    Ok(PipeHandle(handle))
}

fn write_all_pipe(handle: HANDLE, bytes: &[u8]) -> ServiceResult<()> {
    let mut offset = 0usize;
    while offset < bytes.len() {
        let mut written = 0u32;
        unsafe {
            WriteFile(handle, Some(&bytes[offset..]), Some(&mut written), None)?;
        }
        if written == 0 {
            return Err(ServiceError::Io("Named pipe WriteFile wrote 0 bytes".into()));
        }
        offset += written as usize;
    }
    Ok(())
}

fn read_line_pipe(handle: HANDLE) -> ServiceResult<String> {
    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        let res = unsafe { ReadFile(handle, Some(&mut chunk), Some(&mut read), None) };
        match res {
            Ok(()) => {
                if read == 0 {
                    break;
                }
                let slice = &chunk[..read as usize];
                if let Some(nl_pos) = slice.iter().position(|&b| b == b'\n') {
                    buf.extend_from_slice(&slice[..nl_pos]);
                    break;
                }
                buf.extend_from_slice(slice);
                if buf.len() > MAX_LINE_BYTES {
                    return Err(ServiceError::Parse(
                        "IPC message exceeded 1 MiB limit".into(),
                    ));
                }
            }
            Err(e) if e.code() == ERROR_MORE_DATA.to_hresult() => {
                let slice = &chunk[..read as usize];
                buf.extend_from_slice(slice);
                if buf.len() > MAX_LINE_BYTES {
                    return Err(ServiceError::Parse(
                        "IPC message exceeded 1 MiB limit".into(),
                    ));
                }
            }
            Err(e) if e.code() == ERROR_BROKEN_PIPE.to_hresult() => {
                break;
            }
            Err(e) => {
                return Err(ServiceError::from(e));
            }
        }
    }
    String::from_utf8(buf).map_err(|e| ServiceError::Parse(format!("IPC UTF-8 error: {e}")))
}

fn send_json_line(handle: HANDLE, value: &impl serde::Serialize) -> ServiceResult<()> {
    let mut payload = serde_json::to_vec(value)?;
    payload.push(b'\n');
    write_all_pipe(handle, &payload)?;
    unsafe {
        let _ = FlushFileBuffers(handle);
    }
    Ok(())
}

/// Multi-threaded Windows Named Pipe IPC server (`\\.\pipe\quickshell-win`).
pub struct IpcServer {
    pipe_name: String,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
}

impl IpcServer {
    /// Starts the IPC server on the default `\\.\pipe\quickshell-win` pipe.
    pub fn start<F>(handler: F) -> ServiceResult<Self>
    where
        F: Fn(IpcRequest) -> IpcResponse + Send + Sync + 'static,
    {
        Self::start_named(PIPE_NAME, handler)
    }

    /// Starts the IPC server on a custom named pipe (useful for isolated tests).
    pub fn start_named<F>(pipe_name: impl Into<String>, handler: F) -> ServiceResult<Self>
    where
        F: Fn(IpcRequest) -> IpcResponse + Send + Sync + 'static,
    {
        let pipe_name = pipe_name.into();
        let pipe_wide = to_wide_null(&pipe_name);
        let first_pipe = create_pipe_instance(&pipe_wide)?;

        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_bg = Arc::clone(&shutdown);
        let handler: Arc<dyn Fn(IpcRequest) -> IpcResponse + Send + Sync> = Arc::new(handler);
        let (ready_tx, ready_rx) = mpsc::channel::<()>();

        let accept_thread = std::thread::Builder::new()
            .name("qs-ipc-server".into())
            .spawn(move || {
                let mut next_pipe = Some(first_pipe);
                let _ = ready_tx.send(());

                loop {
                    if shutdown_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let pipe = match next_pipe.take() {
                        Some(p) => p,
                        None => match create_pipe_instance(&pipe_wide) {
                            Ok(p) => p,
                            Err(_) => break,
                        },
                    };

                    let connected = match unsafe { ConnectNamedPipe(pipe.0, None) } {
                        Ok(()) => true,
                        Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => true,
                        Err(_) => false,
                    };

                    if shutdown_bg.load(Ordering::Acquire) {
                        if connected {
                            unsafe {
                                let _ = DisconnectNamedPipe(pipe.0);
                            }
                        }
                        break;
                    }
                    if !connected {
                        continue;
                    }

                    let h = Arc::clone(&handler);
                    let _ = std::thread::Builder::new()
                        .name("qs-ipc-conn".into())
                        .spawn(move || handle_client(pipe, h));
                }
            })
            .map_err(|e| ServiceError::Io(format!("Failed spawning IPC thread: {e}")))?;

        let _ = ready_rx.recv();
        Ok(Self {
            pipe_name,
            shutdown,
            accept_thread: Some(accept_thread),
        })
    }

    pub fn pipe_name(&self) -> &str {
        &self.pipe_name
    }

    pub fn stop(&mut self) {
        if !self.shutdown.swap(true, Ordering::AcqRel) {
            let wide = to_wide_null(&self.pipe_name);
            for _ in 0..3 {
                if self
                    .accept_thread
                    .as_ref()
                    .is_some_and(|t| t.is_finished())
                {
                    break;
                }
                let res = unsafe {
                    CreateFileW(
                        PCWSTR(wide.as_ptr()),
                        GENERIC_READ.0 | GENERIC_WRITE.0,
                        FILE_SHARE_NONE,
                        None,
                        OPEN_EXISTING,
                        FILE_ATTRIBUTE_NORMAL,
                        None,
                    )
                };
                match res {
                    Ok(h) => {
                        unsafe {
                            let _ = CloseHandle(h);
                        }
                        break;
                    }
                    Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() => {
                        let _ = unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), 100) };
                    }
                    Err(_) => break,
                }
            }
        }
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn handle_client(
    pipe: PipeHandle,
    handler: Arc<dyn Fn(IpcRequest) -> IpcResponse + Send + Sync>,
) {
    let response = match read_line_pipe(pipe.0) {
        Ok(line) if !line.trim().is_empty() => match serde_json::from_str::<IpcRequest>(&line) {
            Ok(req) => handler(req),
            Err(e) => IpcResponse::err(format!("Invalid IPC JSON request: {e}")),
        },
        Ok(_) => IpcResponse::err("Empty IPC request"),
        Err(e) => IpcResponse::err(format!("IPC read error: {e}")),
    };
    let _ = send_json_line(pipe.0, &response);
    unsafe {
        let _ = DisconnectNamedPipe(pipe.0);
    }
}

/// Sends a synchronous IPC request to the default `\\.\pipe\quickshell-win` server.
pub fn send_ipc(req: &IpcRequest) -> ServiceResult<IpcResponse> {
    send_ipc_to(PIPE_NAME, req, DEFAULT_CONNECT_TIMEOUT_MS)
}

/// Sends a synchronous IPC request to a named pipe, waiting up to `timeout_ms` if busy.
pub fn send_ipc_to(
    pipe_name: &str,
    req: &IpcRequest,
    timeout_ms: u32,
) -> ServiceResult<IpcResponse> {
    let wide = to_wide_null(pipe_name);
    let start = std::time::Instant::now();
    let deadline = std::time::Duration::from_millis(timeout_ms as u64);

    let handle = loop {
        let res = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        match res {
            Ok(h) => break PipeHandle(h),
            Err(e) if e.code() == ERROR_PIPE_BUSY.to_hresult() => {
                let elapsed = start.elapsed();
                if elapsed >= deadline {
                    return Err(ServiceError::Network(format!(
                        "Timed out waiting for IPC pipe {pipe_name}"
                    )));
                }
                let rem = (deadline - elapsed).as_millis().max(1) as u32;
                let _ = unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), rem) };
            }
            Err(e) => return Err(ServiceError::from(e)),
        }
    };

    send_json_line(handle.0, req)?;
    let resp_line = read_line_pipe(handle.0)?;
    if resp_line.trim().is_empty() {
        return Err(ServiceError::Parse("IPC server returned empty response".into()));
    }
    let resp: IpcResponse = serde_json::from_str(&resp_line)?;
    Ok(resp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_pipe_loopback_roundtrip() {
        let pipe_name = format!(r"\\.\pipe\quickshell-win-test-{}", std::process::id());
        let mut server = IpcServer::start_named(pipe_name.clone(), |req| {
            if req.target == "launcherWindow" && req.func == "toggle" {
                IpcResponse::ok(format!("toggled:{:?}", req.args))
            } else {
                IpcResponse::err("unknown target")
            }
        })
        .expect("start named pipe server");

        let resp1 = send_ipc_to(
            &pipe_name,
            &IpcRequest {
                target: "launcherWindow".into(),
                func: "toggle".into(),
                args: vec!["fast".into()],
            },
            2_000,
        )
        .expect("ipc roundtrip 1");
        assert!(resp1.ok);
        assert_eq!(resp1.output, r#"toggled:["fast"]"#);

        let resp2 = send_ipc_to(
            &pipe_name,
            &IpcRequest {
                target: "missing".into(),
                func: "nope".into(),
                args: vec![],
            },
            2_000,
        )
        .expect("ipc roundtrip 2");
        assert!(!resp2.ok);
        assert_eq!(resp2.error.as_deref(), Some("unknown target"));

        server.stop();
    }
}
