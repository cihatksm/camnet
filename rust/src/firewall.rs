use serde_json::{json, Value};
use std::process::{Command, Stdio};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn ps_quote(value: &str) -> String {
    value.replace('\'', "''")
}

fn add_script(ports: &str) -> String {
    format!(
        "$ErrorActionPreference='Stop'; \
         $name='CamNet'; \
         $rule=Get-NetFirewallRule -DisplayName $name -ErrorAction SilentlyContinue; \
         if($rule){{ \
           Set-NetFirewallRule -DisplayName $name -Profile Any -Enabled True -Action Allow | Out-Null \
         }} else {{ \
           New-NetFirewallRule -DisplayName $name -Direction Inbound -Action Allow -Protocol TCP -LocalPort {} -Profile Any | Out-Null \
         }}",
        ports
    )
}

fn remove_script() -> String {
    "$ErrorActionPreference='Stop'; Remove-NetFirewallRule -DisplayName 'CamNet' -ErrorAction SilentlyContinue".into()
}

fn run_ps(script: &str) -> Result<std::process::Output, String> {
    command("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Could not run PowerShell: {}", e))
}

/// Reads the current CamNet firewall rule status (no administrator rights needed).
pub fn status() -> Value {
    if !cfg!(windows) {
        return json!({ "supported": false, "exists": false, "enabled": false, "profile": "" });
    }
    let script = "$ErrorActionPreference='SilentlyContinue'; \
        $rule=Get-NetFirewallRule -DisplayName 'CamNet' -ErrorAction SilentlyContinue; \
        if($rule){ @{Exists=$true; Enabled=($rule.Enabled -eq 2 -or $rule.Enabled -eq 'True' -or \"$($rule.Enabled)\" -eq '1' -or \"$($rule.Enabled)\" -eq 'True'); Profile=\"$($rule.Profile)\"} | ConvertTo-Json -Compress } else { @{Exists=$false} | ConvertTo-Json -Compress }";
    match run_ps(script) {
        Ok(output) => {
            let text = String::from_utf8_lossy(&output.stdout);
            let parsed: Value = serde_json::from_str(text.trim()).unwrap_or_else(|_| json!({}));
            json!({
                "supported": true,
                "exists": parsed.get("Exists").and_then(|v| v.as_bool()).unwrap_or(false),
                "enabled": parsed.get("Enabled").and_then(|v| v.as_bool()).unwrap_or(false),
                "profile": parsed.get("Profile").and_then(|v| v.as_str()).unwrap_or(""),
            })
        }
        Err(err) => json!({ "supported": true, "exists": false, "enabled": false, "profile": "", "error": err }),
    }
}

/// Executes a firewall action in an already elevated process (used by `--firewall`).
pub fn run_action(action: &str, ports: &str) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("Windows Firewall is only available on Windows.".into());
    }
    let script = match action {
        "add" => add_script(ports),
        "remove" => remove_script(),
        _ => return Err(format!("Unknown firewall action: {}", action)),
    };
    let output = run_ps(&script)?;
    if output.status.success() {
        Ok(())
    } else {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(format!(
            "Windows Firewall command failed{}",
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {}", detail)
            }
        ))
    }
}

/// Runs a firewall action normally when already elevated, otherwise through a
/// one-time UAC prompt for a small helper process.
pub fn apply(action: &str, ports: &str) -> Result<(), String> {
    if crate::util::is_admin() {
        return run_action(action, ports);
    }
    let exe = std::env::current_exe()
        .map_err(|e| format!("Could not locate the CamNet server binary: {}", e))?;
    let exe_s = ps_quote(&exe.to_string_lossy());
    let action_s = ps_quote(action);
    let ports_s = ps_quote(ports);
    let script = format!(
        "$ErrorActionPreference='Stop'; try {{ $p = Start-Process -FilePath '{}' -ArgumentList @('--firewall','{}','{}') -Verb RunAs -Wait -PassThru -WindowStyle Hidden; exit $p.ExitCode }} catch {{ exit 1223 }}",
        exe_s, action_s, ports_s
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
            "Windows Firewall change failed (elevation exit {}).",
            status.code().unwrap_or(-1)
        ))
    }
}
