use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// Must match Shared.CLSID_VCamNetAOT in the native AOT source.
const CLSID: &str = "{570b1532-4fcb-472f-ae37-b5daf86abfd4}";
const CAMERA_INTERFACE_CLASS: &str = "{e5323777-f976-4f5b-9b55-b94699c46e44}";

pub struct VcamState {
    driver: Option<Child>,
    current_camera_id: Option<String>,
    last_error: String,
    acl_applied: bool,
    registration_cache: Option<(Instant, bool)>,
    device_cache: Option<(Instant, bool)>,
}

struct VcamPaths {
    public_dir: PathBuf,
    public_dll: PathBuf,
    public_exe: PathBuf,
    error_log: PathBuf,
    url_file: PathBuf,
    source_dll: PathBuf,
    source_exe: PathBuf,
}

impl VcamPaths {
    fn new(root_dir: &Path) -> Self {
        let vcam_dir = root_dir.join("native").join("vcam");
        let program_data = std::env::var("ProgramData").unwrap_or_else(|_| "C:\\ProgramData".into());
        let public_dir = PathBuf::from(program_data).join("CamNet").join("vcam");
        Self {
            source_dll: vcam_dir.join("VCamNetSampleSourceAOT.dll"),
            source_exe: vcam_dir.join("VCamNetSampleAOT.exe"),
            public_dll: public_dir.join("VCamNetSampleSourceAOT.dll"),
            public_exe: public_dir.join("VCamNetSampleAOT.exe"),
            error_log: public_dir.join("vcam-error.log"),
            url_file: public_dir.join("url.txt"),
            public_dir,
        }
    }
}

fn command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn run_output(program: &str, args: &[&str], cwd: Option<&Path>) -> Result<std::process::Output, String> {
    let mut cmd = command(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.output().map_err(|e| e.to_string())
}

fn file_hash(file: &Path) -> Result<String, String> {
    let data = fs::read(file).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    hasher.update(&data);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(out, "{:02x}", b);
    }
    Ok(out)
}

fn copy_if_changed(source: &Path, target: &Path) -> Result<(), String> {
    if !source.exists() {
        return Err(format!(
            "Native virtual camera file is missing: {}",
            source.display()
        ));
    }
    let hash = file_hash(source)?;
    let marker = PathBuf::from(format!("{}.sha256", target.display()));
    let current = fs::read_to_string(&marker).unwrap_or_default().trim().to_string();
    if target.exists() && current == hash {
        return Ok(());
    }
    match fs::copy(source, target).and_then(|_| fs::write(&marker, &hash)) {
        Ok(_) => Ok(()),
        Err(err) => {
            // A stale running driver can lock the exe. Keep the existing copy.
            if !target.exists() {
                return Err(err.to_string());
            }
            Ok(())
        }
    }
}

fn ps_quote(value: &str) -> String {
    value.replace('\'', "''")
}

/// Runs `camnet-server.exe --register-vcam` elevated through UAC. Only this
/// small helper needs administrator rights; the app itself stays non-elevated.
fn run_self_elevated(root_dir: &Path) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Could not locate the CamNet server binary: {}", e))?;
    let exe_s = ps_quote(&exe.to_string_lossy());
    let root_s = ps_quote(&root_dir.to_string_lossy());
    let script = format!(
        "$ErrorActionPreference='Stop'; try {{ $p = Start-Process -FilePath '{}' -ArgumentList '--register-vcam' -WorkingDirectory '{}' -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode }} catch {{ exit 1223 }}",
        exe_s, root_s
    );
    let status = command("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ])
        .env("CAMNET_ROOT_DIR", root_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Could not request administrator permission: {}", e))?;
    if status.success() {
        Ok(())
    } else if status.code() == Some(1223) {
        Err("Administrator permission was cancelled.".into())
    } else {
        Err(format!(
            "Windows camera registration failed (elevation exit {}).",
            status.code().unwrap_or(-1)
        ))
    }
}

fn read_start_error(paths: &VcamPaths) -> String {
    fs::read_to_string(&paths.error_log)
        .map(|s| {
            let trimmed = s.trim();
            trimmed.chars().take(800).collect()
        })
        .unwrap_or_default()
}

impl VcamState {
    pub fn new() -> Self {
        Self {
            driver: None,
            current_camera_id: None,
            last_error: String::new(),
            acl_applied: false,
            registration_cache: None,
            device_cache: None,
        }
    }

    fn grant_read_access(&mut self, paths: &VcamPaths) {
        if self.acl_applied {
            return;
        }
        self.acl_applied = true;

        // Runtime files must exist before we grant write access to them, so a
        // normal (non-admin) server process can update the camera URL and logs
        // without ever getting write access to the native DLL/EXE.
        if !paths.url_file.exists() {
            let _ = fs::write(&paths.url_file, "");
        }
        if !paths.error_log.exists() {
            let _ = fs::write(&paths.error_log, "");
        }

        let dir = paths.public_dir.to_string_lossy().to_string();
        let _ = command("icacls.exe")
            .args([
                &dir,
                "/grant",
                "*S-1-1-0:(OI)(CI)RX",
                "/T",
                "/C",
                "/Q",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        // BUILTIN\Users may modify only the runtime files, never the drivers.
        for file in [&paths.url_file, &paths.error_log] {
            if let Some(path) = file.to_str() {
                let _ = command("icacls.exe")
                    .args([path, "/grant", "*S-1-5-32-545:M", "/C", "/Q"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        }
    }

    fn prepare_files(&mut self, paths: &VcamPaths) -> Result<(), String> {
        fs::create_dir_all(&paths.public_dir).map_err(|e| e.to_string())?;
        copy_if_changed(&paths.source_dll, &paths.public_dll)?;
        copy_if_changed(&paths.source_exe, &paths.public_exe)?;
        self.grant_read_access(paths);
        Ok(())
    }

    fn is_com_registered(&mut self, paths: &VcamPaths, force: bool) -> bool {
        if !force {
            if let Some((at, ok)) = self.registration_cache {
                if at.elapsed() < Duration::from_secs(10) {
                    return ok;
                }
            }
        }
        let key = format!("HKCR\\CLSID\\{}\\InprocServer32", CLSID);
        let ok = match run_output("reg.exe", &["query", &key, "/ve"], None) {
            Ok(out) => String::from_utf8_lossy(&out.stdout)
                .to_lowercase()
                .contains(&paths.public_dll.to_string_lossy().to_lowercase()),
            Err(_) => false,
        };
        self.registration_cache = Some((Instant::now(), ok));
        ok
    }

    fn kill_orphan_drivers() {
        let _ = command("taskkill.exe")
            .args(["/IM", "VCamNetSampleAOT.exe", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    fn is_device_present(&mut self, force: bool) -> bool {
        if !force {
            if let Some((at, present)) = self.device_cache {
                let max_age = if self.driver.is_some() { 4 } else { 15 };
                if at.elapsed() < Duration::from_secs(max_age) {
                    return present;
                }
            }
        }
        let key = format!(
            "HKLM\\SYSTEM\\CurrentControlSet\\Control\\DeviceClasses\\{}",
            CAMERA_INTERFACE_CLASS
        );
        let present = match run_output("reg.exe", &["query", &key, "/s"], None) {
            Ok(out) => String::from_utf8_lossy(&out.stdout)
                .to_lowercase()
                .contains(&CLSID.to_lowercase()),
            Err(_) => false,
        };
        self.device_cache = Some((Instant::now(), present));
        present
    }

    fn refresh_driver(&mut self, paths: &VcamPaths) {
        let exited = match self.driver.as_mut() {
            Some(child) => match child.try_wait() {
                Ok(Some(status)) => Some(status.code().unwrap_or(0)),
                Ok(None) => None,
                Err(_) => Some(0),
            },
            None => return,
        };
        if let Some(code) = exited {
            self.driver = None;
            self.current_camera_id = None;
            if code != 0 {
                let log = read_start_error(paths);
                self.last_error = if log.is_empty() {
                    format!("Windows camera driver stopped with code {}.", code)
                } else {
                    log
                };
            }
        }
    }

    fn status_inner(&mut self, paths: &VcamPaths) -> Value {
        self.refresh_driver(paths);
        let registered = self.is_com_registered(paths, false);
        let running = self.driver.is_some();
        let files_ready = paths.public_dll.exists() && paths.public_exe.exists();
        let device_present = if running {
            self.is_device_present(false)
        } else {
            false
        };
        json!({
            "registered": registered,
            "running": running,
            "cameraId": self.current_camera_id,
            "filesReady": files_ready,
            "devicePresent": device_present,
            "deviceName": "CamNet Virtual Camera",
            "publicDir": paths.public_dir,
            "error": self.last_error
        })
    }

    pub fn status(&mut self, root_dir: &Path) -> Value {
        let paths = VcamPaths::new(root_dir);
        self.status_inner(&paths)
    }

    pub async fn register_com(&mut self, root_dir: &Path) -> Result<Value, String> {
        let paths = VcamPaths::new(root_dir);
        Self::kill_orphan_drivers();
        self.prepare_files(&paths)?;
        if self.is_com_registered(&paths, true) {
            return Ok(self.status_inner(&paths));
        }

        let dll = paths.public_dll.to_string_lossy().to_string();
        let output = run_output("regsvr32.exe", &["/s", &dll], Some(&paths.public_dir))
            .map_err(|e| format!("COM registration failed: {}", e))?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let detail = if detail.is_empty() {
                String::from_utf8_lossy(&output.stdout).trim().to_string()
            } else {
                detail
            };
            let code = output.status.code().unwrap_or(-1);
            return Err(format!(
                "Windows camera registration failed (regsvr32 exit {}){}",
                code,
                if detail.is_empty() {
                    ". Run CamNet as administrator.".to_string()
                } else {
                    format!(": {}. Run CamNet as administrator.", detail)
                }
            ));
        }
        if !self.is_com_registered(&paths, true) {
            return Err(
                "Windows did not register the camera source. Run CamNet as administrator and try again.".into(),
            );
        }
        self.last_error.clear();
        Ok(self.status_inner(&paths))
    }

    /// Registers the Windows camera on demand. When CamNet is running as a
    /// normal user, only this helper process is elevated via UAC.
    pub async fn ensure_registered(&mut self, root_dir: &Path) -> Result<Value, String> {
        let paths = VcamPaths::new(root_dir);
        if self.is_com_registered(&paths, true) {
            return Ok(self.status_inner(&paths));
        }
        if crate::util::is_admin() {
            return self.register_com(root_dir).await;
        }

        run_self_elevated(root_dir)?;
        self.registration_cache = None;
        if self.is_com_registered(&paths, true) {
            self.last_error.clear();
            Ok(self.status_inner(&paths))
        } else {
            Err("Windows camera registration failed. Please try again.".into())
        }
    }

    async fn stop_inner(&mut self, paths: &VcamPaths) -> Value {
        let child = self.driver.take();
        self.current_camera_id = None;
        self.last_error.clear();
        self.device_cache = None;

        if let Some(mut child) = child {
            let mut exited = matches!(child.try_wait(), Ok(Some(_)));
            if !exited {
                let _ = child.kill();
                let deadline = Instant::now() + Duration::from_millis(1500);
                while Instant::now() < deadline {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        exited = true;
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                if !exited {
                    let _ = child.kill();
                }
            }
        }

        let _ = fs::write(&paths.url_file, "");
        json!({ "stopped": true })
    }

    pub async fn stop_virtual_camera(&mut self, root_dir: &Path) -> Value {
        let paths = VcamPaths::new(root_dir);
        self.stop_inner(&paths).await
    }

    pub async fn start_virtual_camera(
        &mut self,
        root_dir: &Path,
        camera_id: &str,
        base_url: &str,
    ) -> Result<Value, String> {
        if camera_id.is_empty() {
            return Err("Select a camera first.".into());
        }
        let paths = VcamPaths::new(root_dir);
        if !self.is_com_registered(&paths, true) {
            if let Err(err) = self.ensure_registered(root_dir).await {
                return Err(format!("Windows camera is not registered. {}", err));
            }
        }
        self.prepare_files(&paths)?;

        self.stop_inner(&paths).await;

        self.last_error.clear();
        let _ = fs::write(&paths.error_log, "");

        let url = format!("{}/c/{}.mjpeg", base_url, camera_id);
        if let Err(err) = fs::write(&paths.url_file, &url) {
            if err.kind() == std::io::ErrorKind::PermissionDenied && !crate::util::is_admin() {
                // Existing installs registered by an older version need the
                // runtime-file permissions refreshed once via UAC.
                run_self_elevated(root_dir)?;
                fs::write(&paths.url_file, &url)
                    .map_err(|e| format!("Could not write the virtual camera URL: {}", e))?;
            } else {
                return Err(format!("Could not write the virtual camera URL: {}", err));
            }
        }

        let mut cmd = Command::new(&paths.public_exe);
        cmd.current_dir(&paths.public_dir)
            .env("CAMNET_VIRTUAL_CAM_URL", &url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let child = cmd
            .spawn()
            .map_err(|e| format!("Could not start the Windows camera driver: {}", e))?;
        self.driver = Some(child);
        self.current_camera_id = Some(camera_id.to_string());

        tokio::time::sleep(Duration::from_secs(2)).await;
        self.refresh_driver(&paths);
        if self.driver.is_none() {
            let log = read_start_error(&paths);
            return Err(if log.is_empty() {
                "The Windows camera driver exited before the camera was ready.".to_string()
            } else {
                log
            });
        }

        let mut present = false;
        let deadline = Instant::now() + Duration::from_millis(6000);
        while Instant::now() < deadline {
            if self.is_device_present(true) {
                present = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        if !present {
            present = self.is_device_present(true);
        }
        if !present {
            self.last_error =
                "The driver is running, but Windows has not listed the camera yet. Check Settings → Bluetooth & devices → Cameras.".into();
        } else {
            self.last_error.clear();
        }

        Ok(json!({
            "started": true,
            "cameraId": camera_id,
            "url": url,
            "registered": self.is_com_registered(&paths, false),
            "devicePresent": present
        }))
    }

    pub fn kill_on_exit(&mut self) {
        if let Some(child) = self.driver.as_mut() {
            let _ = child.kill();
        }
    }
}
