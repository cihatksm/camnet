#[cfg(not(windows))]
use std::sync::Arc;

#[cfg(windows)]
mod win {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use std::sync::{Arc, Mutex, OnceLock};
    use tokio::sync::Notify;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
        NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
        DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, LoadIconW, LoadImageW,
        PostMessageW, PostQuitMessage, RegisterClassExW, SetForegroundWindow, TrackPopupMenu,
        TranslateMessage, UnregisterClassW, HMENU, HICON, WNDCLASSEXW,
        IMAGE_ICON, LR_DEFAULTSIZE, LR_LOADFROMFILE, MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN,
        TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY,
        WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WS_OVERLAPPED,
    };

    const TRAY_MSG: u32 = WM_APP + 1;
    const CMD_OPEN: usize = 1;
    const CMD_MOBILE: usize = 2;
    const CMD_QUIT: usize = 3;

    struct TrayContext {
        shutdown: Arc<Notify>,
        dashboard_url: String,
        mobile_url: String,
    }

    static CONTEXT: OnceLock<Mutex<Option<TrayContext>>> = OnceLock::new();

    fn wide(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn copy_wide(target: &mut [u16], value: &str) {
        let encoded: Vec<u16> = OsStr::new(value).encode_wide().collect();
        let max = target.len().saturating_sub(1);
        let len = encoded.len().min(max);
        target[..len].copy_from_slice(&encoded[..len]);
        if len < target.len() {
            target[len] = 0;
        }
    }

    fn open_browser(url: &str) {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        let _ = Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    fn context() -> Option<(Arc<Notify>, String, String)> {
        let guard = CONTEXT.get()?.lock().ok()?;
        let ctx = guard.as_ref()?;
        Some((
            ctx.shutdown.clone(),
            ctx.dashboard_url.clone(),
            ctx.mobile_url.clone(),
        ))
    }

    fn handle_command(hwnd: HWND, command: u32) {
        match command as usize {
            CMD_OPEN => {
                if let Some((_, dashboard, _)) = context() {
                    open_browser(&dashboard);
                }
            }
            CMD_MOBILE => {
                if let Some((_, _, mobile)) = context() {
                    open_browser(&mobile);
                }
            }
            CMD_QUIT => {
                if let Some((shutdown, _, _)) = context() {
                    shutdown.notify_one();
                }
                unsafe {
                    DestroyWindow(hwnd);
                }
            }
            _ => {}
        }
    }

    fn show_menu(hwnd: HWND) {
        unsafe {
            let menu: HMENU = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let open = wide("Open CamNet dashboard");
            let mobile = wide("Open mobile page");
            let quit = wide("Quit CamNet");
            AppendMenuW(menu, MF_STRING, CMD_OPEN, open.as_ptr());
            AppendMenuW(menu, MF_STRING, CMD_MOBILE, mobile.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            AppendMenuW(menu, MF_STRING, CMD_QUIT, quit.as_ptr());

            let mut point = POINT { x: 0, y: 0 };
            GetCursorPos(&mut point);
            SetForegroundWindow(hwnd);
            let command = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                point.x,
                point.y,
                0,
                hwnd,
                ptr::null(),
            ) as u32;
            PostMessageW(hwnd, 0, 0, 0);
            DestroyMenu(menu);
            handle_command(hwnd, command);
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            TRAY_MSG => {
                let event = lparam as u32;
                match event {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                        if let Some((_, dashboard, _)) = context() {
                            open_browser(&dashboard);
                        }
                        return 0;
                    }
                    WM_RBUTTONUP => {
                        show_menu(hwnd);
                        return 0;
                    }
                    _ => {}
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_COMMAND => {
                handle_command(hwnd, (wparam & 0xffff) as u32);
                0
            }
            WM_DESTROY => {
                unsafe {
                    let mut data: NOTIFYICONDATAW = std::mem::zeroed();
                    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                    data.hWnd = hwnd;
                    data.uID = 1;
                    Shell_NotifyIconW(NIM_DELETE, &data);
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub struct TrayHandle {
        pub hwnd: HWND,
    }

    unsafe impl Send for TrayHandle {}

    pub fn spawn(
        icon_path: Option<std::path::PathBuf>,
        dashboard_url: String,
        mobile_url: String,
        shutdown: Arc<Notify>,
    ) -> Result<TrayHandle, String> {
        let _ = CONTEXT.set(Mutex::new(Some(TrayContext {
            shutdown,
            dashboard_url,
            mobile_url,
        })));

        let (tx, rx) = std::sync::mpsc::channel::<Result<TrayHandle, String>>();
        std::thread::Builder::new()
            .name("camnet-tray".into())
            .spawn(move || unsafe {
                let hinstance = GetModuleHandleW(ptr::null());
                let class_name = wide("CamNetTrayWindowClass");
                let window_name = wide("CamNet Tray");

                let mut wc: WNDCLASSEXW = std::mem::zeroed();
                wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
                wc.lpfnWndProc = Some(wnd_proc);
                wc.hInstance = hinstance;
                wc.lpszClassName = class_name.as_ptr();
                if RegisterClassExW(&wc) == 0 {
                    let _ = tx.send(Err("Could not register the tray window class.".into()));
                    return;
                }

                let hwnd = CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    window_name.as_ptr(),
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    hinstance,
                    ptr::null(),
                );
                if hwnd.is_null() {
                    UnregisterClassW(class_name.as_ptr(), hinstance);
                    let _ = tx.send(Err("Could not create the tray window.".into()));
                    return;
                }

                let mut icon: HICON = ptr::null_mut();
                if let Some(path) = icon_path {
                    if path.exists() {
                        let path_wide = wide(&path.to_string_lossy());
                        let handle = LoadImageW(
                            ptr::null_mut(),
                            path_wide.as_ptr(),
                            IMAGE_ICON,
                            0,
                            0,
                            LR_LOADFROMFILE | LR_DEFAULTSIZE,
                        );
                        icon = handle as HICON;
                    }
                }
                if icon.is_null() {
                    icon = LoadIconW(ptr::null_mut(), 32512usize as *const u16);
                }

                let mut data: NOTIFYICONDATAW = std::mem::zeroed();
                data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                data.hWnd = hwnd;
                data.uID = 1;
                data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_INFO;
                data.uCallbackMessage = TRAY_MSG;
                data.hIcon = icon;
                copy_wide(&mut data.szTip, "CamNet - Local Camera Network");
                copy_wide(&mut data.szInfoTitle, "CamNet is running");
                copy_wide(
                    &mut data.szInfo,
                    "Click the tray icon to open the dashboard. Right-click to quit CamNet.",
                );
                data.dwInfoFlags = NIIF_INFO;
                data.Anonymous.uTimeout = 5000;
                if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                    let _ = tx.send(Err("Could not add the tray icon.".into()));
                    DestroyWindow(hwnd);
                    return;
                }

                let _ = tx.send(Ok(TrayHandle { hwnd }));

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                if !icon.is_null() {
                    DestroyIcon(icon);
                }
                UnregisterClassW(class_name.as_ptr(), hinstance);
            })
            .map_err(|e| format!("Could not start tray thread: {}", e))?;

        let handle = rx
            .recv()
            .map_err(|_| "Tray thread stopped unexpectedly.".to_string())??;
        Ok(handle)
    }

    pub fn close(handle: &mut TrayHandle) {
        unsafe {
            PostMessageW(handle.hwnd, WM_CLOSE, 0, 0);
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}

#[cfg(windows)]
pub use win::{close, spawn, TrayHandle};

#[cfg(not(windows))]
pub struct TrayHandle;

#[cfg(not(windows))]
pub fn close(_handle: &mut TrayHandle) {}

#[cfg(not(windows))]
pub fn spawn(
    _icon_path: Option<std::path::PathBuf>,
    _dashboard_url: String,
    _mobile_url: String,
    _shutdown: Arc<tokio::sync::Notify>,
) -> Result<TrayHandle, String> {
    Ok(TrayHandle)
}
