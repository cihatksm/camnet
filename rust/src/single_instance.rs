use std::ffi::OsStr;

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn env_flag(name: &str) -> bool {
    std::env::var(name)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false)
}

/// Shows a native warning dialog (falls back to stderr when `CAMNET_NO_DIALOG=1`).
pub fn show_warning(title: &str, message: &str) {
    if env_flag("CAMNET_NO_DIALOG") {
        eprintln!("[camnet] {}: {}", title, message);
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
        };
        let caption = wide(title);
        let text = wide(message);
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                MB_OK | MB_ICONWARNING | MB_SETFOREGROUND | MB_TOPMOST,
            );
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("[camnet] {}: {}", title, message);
    }
}

pub struct InstanceGuard {
    #[cfg(windows)]
    handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl Drop for InstanceGuard {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// Acquires the per-session single-instance mutex.
/// Returns `Ok(None)` when another CamNet instance is already running.
/// `CAMNET_ALLOW_MULTI=1` bypasses the guard for development or tests.
pub fn acquire() -> Result<Option<InstanceGuard>, String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::CreateMutexW;

        let name = if env_flag("CAMNET_ALLOW_MULTI") {
            format!("Local\\CamNet-SingleInstance-{}", std::process::id())
        } else {
            "Local\\CamNet-SingleInstance".to_string()
        };
        let wide_name = wide(&name);
        let handle = unsafe { CreateMutexW(std::ptr::null(), 1, wide_name.as_ptr()) };
        if handle.is_null() {
            return Err("Could not create the single-instance guard.".into());
        }
        let last_error = unsafe { GetLastError() };
        if last_error == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle) };
            return Ok(None);
        }
        Ok(Some(InstanceGuard { handle }))
    }
    #[cfg(not(windows))]
    {
        Ok(Some(InstanceGuard {}))
    }
}
