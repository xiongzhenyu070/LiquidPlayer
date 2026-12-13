use crate::UserEvent;
use std::path::PathBuf;
use winit::event_loop::EventLoopProxy;

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::thread;
    use windows::core::w;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, HANDLE,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE,
        FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE,
        PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows::Win32::System::Threading::CreateMutexW;

    pub struct InstanceGuard {
        mutex: HANDLE,
    }

    impl Drop for InstanceGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.mutex);
            }
        }
    }

    pub fn try_acquire_or_forward(paths: &[PathBuf]) -> Option<InstanceGuard> {
        unsafe {
            let mutex = CreateMutexW(None, false, w!("Local\\LiquidPlayer_SingleInstance_Mutex"))
                .ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                forward_to_running(paths);
                let _ = CloseHandle(mutex);
                return None;
            }
            Some(InstanceGuard { mutex })
        }
    }

    unsafe fn forward_to_running(paths: &[PathBuf]) {
        let pipe_name = w!(r"\\.\pipe\LiquidPlayer_IPC");
        for _ in 0..8 {
            if let Ok(handle) = CreateFileW(
                pipe_name,
                FILE_GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            ) {
                let mut payload = String::new();
                for p in paths {
                    payload.push_str(&p.to_string_lossy());
                    payload.push('\n');
                }
                if payload.is_empty() {
                    payload.push('\n');
                }
                let mut written = 0u32;
                let _ = WriteFile(handle, Some(payload.as_bytes()), Some(&mut written), None);
                let _ = CloseHandle(handle);
                return;
            }
            let _ = WaitNamedPipeW(pipe_name, 120);
        }
    }

    pub fn spawn_ipc_listener(proxy: EventLoopProxy<UserEvent>) {
        let _ = thread::Builder::new()
            .name("liquid-ipc-listener".to_string())
            .spawn(move || unsafe {
                let pipe_name = w!(r"\\.\pipe\LiquidPlayer_IPC");
                loop {
                    let pipe = CreateNamedPipeW(
                        pipe_name,
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                        4,
                        4096,
                        4096,
                        0,
                        None,
                    );
                    if pipe.is_invalid() {
                        thread::sleep(std::time::Duration::from_millis(200));
                        continue;
                    }

                    let connected = match ConnectNamedPipe(pipe, None) {
                        Ok(()) => true,
                        Err(e) => e.code() == ERROR_PIPE_CONNECTED.into(),
                    };

                    if connected {
                        let mut buf = [0u8; 4096];
                        let mut data = Vec::new();
                        loop {
                            let mut read_len = 0u32;
                            if ReadFile(pipe, Some(&mut buf), Some(&mut read_len), None).is_err()
                                || read_len == 0
                            {
                                break;
                            }
                            data.extend_from_slice(&buf[..read_len as usize]);
                            if data.len() > 65536 {
                                break;
                            }
                        }
                        let text = String::from_utf8_lossy(&data);
                        let received: Vec<PathBuf> = text
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty())
                            .map(PathBuf::from)
                            .filter(|p| p.exists())
                            .collect();
                        let _ = proxy.send_event(UserEvent::FilesPicked(received));
                        let _ = DisconnectNamedPipe(pipe);
                    }
                    let _ = CloseHandle(pipe);
                    let _ = core::mem::size_of::<*const c_void>();
                }
            });
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::*;
    pub struct InstanceGuard;
    pub fn try_acquire_or_forward(_paths: &[PathBuf]) -> Option<InstanceGuard> {
        Some(InstanceGuard)
    }
    pub fn spawn_ipc_listener(_proxy: EventLoopProxy<UserEvent>) {}
}

pub use imp::{spawn_ipc_listener, try_acquire_or_forward};
