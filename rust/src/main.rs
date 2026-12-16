#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod certs;
mod firewall;
mod http;
mod network;
mod obs;
mod signaling;
mod single_instance;
mod state;
mod store;
mod tray;
mod update;
mod util;
mod vcam;

use axum_server::tls_rustls::RustlsConfig;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;
use state::AppState;

fn resolve_root_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("CAMNET_ROOT_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn resolve_data_dir(root: &PathBuf) -> PathBuf {
    if let Ok(dir) = std::env::var("CAMNET_DATA_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    // Development checkout: keep data next to the project (same as before).
    if root.join("rust").join("Cargo.toml").exists() {
        return root.join("data");
    }
    // Packaged release: store user data in the profile folder like the app always did.
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_else(|_| root.to_string_lossy().to_string());
    PathBuf::from(home).join(".camnet")
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

#[tokio::main]
async fn main() {
    // Release builds use the Windows GUI subsystem so double-clicking CamNet.exe
    // does not open a console window. Attach back to a parent terminal when the
    // binary is started from a console (npm start / cargo run / cmd).
    #[cfg(all(windows, not(debug_assertions)))]
    unsafe {
        use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }

    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|arg| arg == "--firewall") {
        let action = args.get(pos + 1).map(|s| s.as_str()).unwrap_or("");
        let ports = args.get(pos + 2).map(|s| s.as_str()).unwrap_or("");
        match firewall::run_action(action, ports) {
            Ok(_) => std::process::exit(0),
            Err(err) => {
                eprintln!("[firewall] {}", err);
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|arg| arg == "--register-vcam") {
        let root = resolve_root_dir();
        let mut vcam = vcam::VcamState::new();
        match vcam.register_com(&root).await {
            Ok(_) => std::process::exit(0),
            Err(err) => {
                eprintln!("[vcam] {}", err);
                std::process::exit(1);
            }
        }
    }

    // Single-instance guard: a second launch shows a warning instead of starting.
    let _instance_guard = match single_instance::acquire() {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            single_instance::show_warning(
                "CamNet is already running",
                "CamNet is already running.\n\nUse the CamNet icon in the system tray (bottom-right corner of the taskbar) to open the dashboard or quit.",
            );
            std::process::exit(0);
        }
        Err(err) => {
            eprintln!("[camnet] {}", err);
            std::process::exit(1);
        }
    };

    let root_dir = resolve_root_dir();
    let data_dir = resolve_data_dir(&root_dir);
    let version = env!("CARGO_PKG_VERSION").to_string();
    let state = AppState::new(root_dir.clone(), data_dir.clone(), version);

    if !state.dist_dir.exists() {
        eprintln!("\n[!] dist/ not found. Build the UI first: npm run build\n");
    }

    // Check internet connectivity in the background on startup.
    {
        let network_state = state.network.clone();
        tokio::spawn(async move {
            let result = network_state.check(false).await;
            if result.get("online").and_then(|v| v.as_bool()).unwrap_or(false) {
                let ms = result.get("latencyMs").and_then(|v| v.as_u64()).unwrap_or(0);
                println!("[network] Internet connection available ({} ms)", ms);
            } else {
                eprintln!(
                    "[network] No internet connection: {}",
                    result
                        .get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown error")
                );
            }
        });
    }

    // Check GitHub releases on startup (non-blocking, result is cached for the UI).
    {
        let update_state = state.update.clone();
        tokio::spawn(async move {
            let result = update_state.check(false).await;
            if let Some(err) = result.get("error").and_then(|v| v.as_str()) {
                eprintln!("[update] Update check skipped: {}", err);
            } else if result
                .get("updateAvailable")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                println!(
                    "[update] New version available: v{} (current v{}) — {}",
                    result
                        .get("latestVersion")
                        .and_then(|v| v.as_str())
                        .unwrap_or("?"),
                    result
                        .get("currentVersion")
                        .and_then(|v| v.as_str())
                        .unwrap_or("?"),
                    result
                        .get("releaseUrl")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                );
            }
        });
    }

    // Note: the Windows virtual camera is registered on demand (only if the
    // user uses that feature), not at every startup. This keeps startup fast
    // and means the app does not need administrator rights to launch.

    let bind_ip: std::net::IpAddr = state
        .config
        .bind
        .parse()
        .unwrap_or(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));

    // ---------------- HTTP
    let http_addr = SocketAddr::new(bind_ip, state.config.http_port);
    let http_listener = match std::net::TcpListener::bind(http_addr) {
        Ok(l) => l,
        Err(err) => {
            eprintln!("\n[ERROR] Could not start the server: {}", err);
            let in_use = err.kind() == std::io::ErrorKind::AddrInUse;
            if in_use {
                eprintln!("Port already in use. Change it in data/config.json.");
            }
            let message = if in_use {
                format!(
                    "CamNet could not start because port {} is already in use.\n\nCamNet may already be running, or another application is using this port. Close the other application or change httpPort in config.json.",
                    state.config.http_port
                )
            } else {
                format!("CamNet could not start the server:\n\n{}", err)
            };
            single_instance::show_warning("CamNet", &message);
            std::process::exit(1);
        }
    };
    if let Err(err) = http_listener.set_nonblocking(true) {
        eprintln!("[ERROR] Could not configure HTTP listener: {}", err);
        std::process::exit(1);
    }
    let http_handle = axum_server::Handle::new();
    let http_router = http::build_router(state.clone(), false);
    let http_handle_task = http_handle.clone();
    let http_task = tokio::spawn(async move {
        let server = axum_server::from_tcp(http_listener)
            .expect("HTTP server")
            .handle(http_handle_task);
        let _ = server.serve(http_router.into_make_service()).await;
    });

    // ---------------- HTTPS
    let mut https_handle: Option<axum_server::Handle<SocketAddr>> = None;
    let mut https_task = None;
    let https_enabled = state.config.https_port > 0
        && state.config.https_port != state.config.http_port;
    if https_enabled {
        match certs::ensure_certs(&data_dir) {
            Ok(cert_bundle) => {
                let key_pem = cert_bundle.key;
                let cert_pem = cert_bundle.cert;
                let trust_pref = std::env::var("CAMNET_TRUST_CA").unwrap_or_else(|_| "1".into());
                let should_trust = !matches!(
                    trust_pref.trim().to_ascii_lowercase().as_str(),
                    "0" | "false" | "no" | "off"
                );
                if cfg!(windows) && should_trust {
                    match certs::trust_ca_for_user(&data_dir) {
                        Ok(true) => println!("[certs] Local CamNet CA added to the current user's trusted root store"),
                        Ok(false) => {}
                        Err(err) => eprintln!("[certs] Could not trust local CA for this user: {}", err),
                    }
                }
                let https_addr = SocketAddr::new(bind_ip, state.config.https_port);
                match std::net::TcpListener::bind(https_addr) {
                    Ok(listener) => {
                        let _ = listener.set_nonblocking(true);
                        match RustlsConfig::from_pem(cert_pem, key_pem).await {
                            Ok(tls_config) => {
                                let handle = axum_server::Handle::new();
                                let router = http::build_router(state.clone(), true);
                                let handle_clone = handle.clone();
                                https_handle = Some(handle);
                                https_task = Some(tokio::spawn(async move {
                                    let server = axum_server::from_tcp_rustls(listener, tls_config)
                                        .expect("HTTPS server")
                                        .handle(handle_clone);
                                    let _ = server.serve(router.into_make_service()).await;
                                }));
                            }
                            Err(err) => {
                                eprintln!(
                                    "[!] Could not start HTTPS ({}): {}",
                                    state.config.https_port, err
                                );
                            }
                        }
                    }
                    Err(err) => {
                        eprintln!(
                            "[!] Could not start HTTPS ({}): {}",
                            state.config.https_port, err
                        );
                    }
                }
            }
            Err(err) => {
                eprintln!(
                    "[!] Could not start HTTPS ({}): {}",
                    state.config.https_port, err
                );
            }
        }
    }

    // ---------------- Startup banner
    let ips = util::get_lan_ips();
    let lan = ips.first().cloned().unwrap_or_else(|| "127.0.0.1".into());
    let line = "-".repeat(60);
    println!("\n+{}+", line);
    println!("  {} ready", state.config.site_name);
    println!("+{}+", line);
    println!("  This computer      : http://localhost:{}", state.config.http_port);
    if !ips.is_empty() {
        println!(
            "  Devices on your LAN: http://{}:{}",
            lan, state.config.http_port
        );
    }
    if https_handle.is_some() {
        println!(
            "  Camera sharing     : https://{}:{}",
            lan, state.config.https_port
        );
        println!("  (local CamNet CA certificate — trust it once on phones if the browser warns)");
    }
    println!();
    println!(
        "  OBS Browser Source : http://{}:{}/c/<camera-id>",
        lan, state.config.http_port
    );
    println!(
        "  OBS Media / VLC    : http://{}:{}/c/<camera-id>.mjpeg",
        lan, state.config.http_port
    );
    println!();
    let camera_count = state.store.lock().unwrap().cameras.len();
    println!(
        "  Registered cameras: {}   |   Data: {}",
        camera_count,
        data_dir.display()
    );
    if cfg!(windows) {
        println!("  Tray icon          : Click the CamNet tray icon to open the dashboard (right-click to quit)");
    }
    println!("  Press Ctrl+C to stop\n");

    // System tray icon (Windows): open dashboard, open mobile page, quit.
    let mut tray_handle = None;
    if cfg!(windows)
        && !std::env::var("CAMNET_NO_TRAY")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false)
    {
        let icon_path = [
            root_dir.join("icon.ico"),
            root_dir.join("public").join("icons").join("icon.ico"),
        ]
        .into_iter()
        .find(|path| path.exists());
        let dashboard_url = format!("http://localhost:{}", state.config.http_port);
        let mobile_url = format!("{}/mobile", dashboard_url);
        match tray::spawn(icon_path, dashboard_url, mobile_url, state.shutdown.clone()) {
            Ok(handle) => tray_handle = Some(handle),
            Err(err) => eprintln!("[tray] {}", err),
        }
    }

    let open_setting = std::env::var("CAMNET_OPEN_BROWSER")
        .ok()
        .map(|v| v.trim().to_ascii_lowercase());
    let explicit_open = args.iter().any(|arg| arg == "--open")
        || matches!(open_setting.as_deref(), Some("1" | "true" | "yes" | "on"));
    let explicit_no_open = args.iter().any(|arg| arg == "--no-open")
        || matches!(open_setting.as_deref(), Some("0" | "false" | "no" | "off"));
    let should_open = explicit_open || (!explicit_no_open && !cfg!(windows));
    if should_open {
        open_browser(&format!("http://localhost:{}", state.config.http_port));
    }

    tokio::select! {
        _ = shutdown_signal() => {
            println!("\nShutting down...");
        }
        _ = state.shutdown.notified() => {
            println!("\nInstalling update and restarting...");
        }
    }
    http_handle.graceful_shutdown(Some(Duration::from_millis(1500)));
    if let Some(handle) = https_handle {
        handle.graceful_shutdown(Some(Duration::from_millis(1500)));
    }
    let _ = tokio::time::timeout(Duration::from_millis(2000), http_task).await;
    if let Some(task) = https_task {
        let _ = tokio::time::timeout(Duration::from_millis(2000), task).await;
    }
    {
        let mut vcam = state.vcam.lock().await;
        vcam.stop_virtual_camera(&root_dir).await;
        vcam.kill_on_exit();
    }
    {
        let store = state.store.lock().unwrap();
        store.save();
    }
    if let Some(mut tray) = tray_handle {
        tray::close(&mut tray);
    }
    std::process::exit(0);
}
