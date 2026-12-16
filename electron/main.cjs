const { app, BrowserWindow, shell, ipcMain, dialog, nativeTheme } = require('electron');
const { execFile, execFileSync, spawn } = require('node:child_process');
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');

let serverProc = null;
let serverInfo = null;
let adminToken = null;
let win = null;
let quitting = false;
let pollTimer = null;
const onlineState = new Map();

function psQuote(value) {
  return String(value).replace(/'/g, "''");
}

function isAdmin() {
  try {
    const output = execFileSync(
      'powershell.exe',
      [
        '-NoProfile',
        '-NonInteractive',
        '-Command',
        '([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)'
      ],
      { encoding: 'utf8', windowsHide: true, timeout: 15000 }
    );
    return output.trim().toLowerCase() === 'true';
  } catch {
    return false;
  }
}

/**
 * The app must run as administrator: it needs to open the firewall ports so
 * phones on the LAN can reach it. If it was started normally, relaunch the
 * same executable elevated via UAC and exit this instance.
 */
function relaunchElevated() {
  const packaged = app.isPackaged;
  const target = packaged
    ? process.env.PORTABLE_EXECUTABLE_FILE || process.execPath
    : process.execPath;
  const args = packaged ? [] : process.argv.slice(1);

  const argList = args.length
    ? ` -ArgumentList @(${args.map((arg) => `'${psQuote(arg)}'`).join(',')})`
    : '';
  const script =
    `Start-Process -FilePath '${psQuote(target)}'` +
    ` -WorkingDirectory '${psQuote(process.cwd())}'` +
    argList +
    ' -Verb RunAs';

  const encoded = Buffer.from(script, 'utf16le').toString('base64');
  try {
    execFileSync(
      'powershell.exe',
      ['-NoProfile', '-NonInteractive', '-WindowStyle', 'Hidden', '-EncodedCommand', encoded],
      { windowsHide: true, timeout: 120000 }
    );
    process.exit(0);
  } catch {
    dialog.showErrorBox(
      'CamNet — administrator privileges required',
      'CamNet needs administrator privileges to open the firewall ports so phones on your network can reach it.\n\nPlease run the app again and choose "Yes" when Windows asks for permission.'
    );
    process.exit(1);
  }
}

if (!isAdmin()) {
  relaunchElevated();
}

function dataDir() {
  if (process.env.CAMNET_DATA_DIR) return process.env.CAMNET_DATA_DIR;
  const home = process.env.USERPROFILE || os.homedir();
  return path.join(home, '.camnet');
}

function serverBinary() {
  const root = path.join(__dirname, '..');
  const releaseBin = path.join(root, 'rust', 'target', 'release', 'camnet-server.exe');
  if (fs.existsSync(releaseBin)) return releaseBin;
  const debugBin = path.join(root, 'rust', 'target', 'debug', 'camnet-server.exe');
  if (fs.existsSync(debugBin)) return debugBin;
  return releaseBin;
}

function configuredHttpPort() {
  try {
    const cfg = JSON.parse(fs.readFileSync(path.join(dataDir(), 'config.json'), 'utf8'));
    if (Number(cfg.httpPort) > 0) return Number(cfg.httpPort);
  } catch {
    /* use default */
  }
  return 3000;
}

function apiFetch(pathname, options = {}) {
  const headers = { ...(options.headers || {}) };
  if (adminToken) headers['x-camnet-admin'] = adminToken;
  if (options.body && !headers['content-type']) headers['content-type'] = 'application/json';
  return fetch(`http://127.0.0.1:${configuredHttpPort()}${pathname}`, {
    ...options,
    headers
  });
}

async function fetchInfo() {
  const res = await apiFetch('/api/info');
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  const info = await res.json();
  return {
    siteName: info.siteName,
    version: info.version,
    localUrl: `http://localhost:${info.httpPort}`,
    httpUrl: `http://${info.primaryIp}:${info.httpPort}`,
    httpsUrl: info.httpsPort ? `https://${info.primaryIp}:${info.httpsPort}` : null,
    lan: info.primaryIp,
    httpPort: info.httpPort,
    httpsPort: info.httpsPort
  };
}

function watchPublishers() {
  const tick = async () => {
    if (quitting || !serverProc) return;
    try {
      const res = await apiFetch('/api/cameras');
      if (res.ok) {
        const data = await res.json();
        const seen = new Set();
        for (const camera of data.cameras || []) {
          seen.add(camera.id);
          const prev = onlineState.get(camera.id);
          const entry = { online: Boolean(camera.online), name: camera.name };
          if (!prev) {
            onlineState.set(camera.id, entry);
            continue;
          }
          if (prev.online !== entry.online && win && !win.isDestroyed()) {
            const info = { cameraId: camera.id, cameraName: camera.name };
            if (entry.online) win.webContents.send('publisher-online', info);
            else win.webContents.send('publisher-offline', info);
          }
          onlineState.set(camera.id, entry);
        }
        for (const id of [...onlineState.keys()]) {
          if (!seen.has(id)) onlineState.delete(id);
        }
      }
    } catch {
      /* server not ready yet */
    }
    if (!quitting) pollTimer = setTimeout(tick, 1500);
  };
  pollTimer = setTimeout(tick, 1500);
}

async function startBackend() {
  const rootDir = path.join(__dirname, '..');
  const binary = serverBinary();
  if (!fs.existsSync(binary)) {
    throw new Error(
      `Rust server binary not found at ${binary}. Build it first: cargo build --release --manifest-path rust/Cargo.toml`
    );
  }
  adminToken = crypto.randomBytes(24).toString('hex');
  const env = {
    ...process.env,
    CAMNET_DATA_DIR: dataDir(),
    CAMNET_ROOT_DIR: rootDir,
    CAMNET_ADMIN_TOKEN: adminToken
  };
  let stderrText = '';
  const proc = spawn(binary, [], {
    cwd: rootDir,
    env,
    windowsHide: true,
    stdio: ['ignore', 'pipe', 'pipe']
  });
  serverProc = proc;
  proc.stdout.on('data', (chunk) => process.stdout.write(`[server] ${chunk}`));
  proc.stderr.on('data', (chunk) => {
    stderrText += chunk.toString();
    process.stderr.write(`[server] ${chunk}`);
  });
  proc.on('exit', (code) => {
    if (serverProc === proc) serverProc = null;
    if (!quitting && win && !win.isDestroyed()) {
      win.webContents.send(
        'start-error',
        stderrText.trim() || `CamNet server stopped unexpectedly (code ${code}).`
      );
    }
  });

  const deadline = Date.now() + 15000;
  while (Date.now() < deadline) {
    if (proc.exitCode !== null) {
      throw new Error(stderrText.trim() || `CamNet server exited with code ${proc.exitCode}`);
    }
    try {
      const res = await apiFetch('/api/health');
      if (res.ok) {
        serverInfo = await fetchInfo();
        watchPublishers();
        return;
      }
    } catch {
      /* keep waiting */
    }
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  throw new Error('CamNet server did not respond in time.');
}

async function stopBackend() {
  if (pollTimer) {
    clearTimeout(pollTimer);
    pollTimer = null;
  }
  const proc = serverProc;
  serverProc = null;
  if (!proc) return;
  try {
    await Promise.race([
      apiFetch('/api/vcam/stop', { method: 'POST', body: '{}' }),
      new Promise((resolve) => setTimeout(resolve, 800))
    ]);
  } catch {
    /* ignore */
  }
  try {
    proc.kill();
  } catch {
    /* already gone */
  }
  await new Promise((resolve) => setTimeout(resolve, 300));
  try {
    if (proc.exitCode === null) execFileSync('taskkill.exe', ['/PID', String(proc.pid), '/T', '/F'], { windowsHide: true, stdio: 'ignore' });
  } catch {
    /* ignore */
  }
}

/**
 * Ensures the Windows Firewall rule allows the configured ports on every
 * network profile (Domain, Private and Public). Runs elevated, so no UAC.
 */
function applyFirewall(ports) {
  if (!ports) return;
  const script =
    "$name='CamNet'; " +
    "$rule=Get-NetFirewallRule -DisplayName $name -ErrorAction SilentlyContinue; " +
    'if($rule){ ' +
    'Set-NetFirewallRule -DisplayName $name -Profile Any -Enabled True -Action Allow -ErrorAction SilentlyContinue ' +
    '} else { ' +
    `New-NetFirewallRule -DisplayName $name -Direction Inbound -Action Allow -Protocol TCP -LocalPort ${ports} -Profile Any -ErrorAction SilentlyContinue | Out-Null ` +
    '}';

  execFile(
    'powershell.exe',
    ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', script],
    { windowsHide: true, timeout: 20000 },
    (err) => {
      if (err) console.error('[firewall] could not apply rule:', err.message);
      else console.log('[firewall] CamNet is allowed on all network profiles');
    }
  );
}

/**
 * Checks whether the Windows Firewall rule for CamNet currently exists and is enabled.
 */
function checkFirewallRule() {
  const script =
    "$name='CamNet'; " +
    "$rule=Get-NetFirewallRule -DisplayName $name -ErrorAction SilentlyContinue; " +
    'if($rule){ @{Exists=$true; Enabled=$rule.Enabled; Profile=$rule.Profile} | ConvertTo-Json } else { @{Exists=$false} | ConvertTo-Json }';
  try {
    const output = execFileSync(
      'powershell.exe',
      ['-NoProfile', '-NonInteractive', '-Command', script],
      { encoding: 'utf8', windowsHide: true, timeout: 15000 }
    );
    return JSON.parse(output.trim());
  } catch {
    return { Exists: false };
  }
}

/**
 * Removes the Windows Firewall rule for CamNet.
 */
function removeFirewallRule() {
  const script = "Remove-NetFirewallRule -DisplayName 'CamNet' -ErrorAction SilentlyContinue";
  return new Promise((resolve, reject) => {
    execFile(
      'powershell.exe',
      ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', script],
      { windowsHide: true, timeout: 20000 },
      (err) => {
        if (err) reject(err);
        else resolve();
      }
    );
  });
}

function currentPorts() {
  if (serverInfo) {
    return [serverInfo.httpPort, serverInfo.httpsPort]
      .filter((port) => Number(port) > 0)
      .join(',');
  }
  return String(configuredHttpPort());
}

function windowBackground() {
  return nativeTheme.shouldUseDarkColors ? '#0b1017' : '#ffffff';
}

function createWindow() {
  win = new BrowserWindow({
    width: 580,
    height: 800,
    minWidth: 480,
    minHeight: 660,
    resizable: true,
    maximizable: false,
    fullscreenable: false,
    title: 'CamNet',
    backgroundColor: windowBackground(),
    autoHideMenuBar: true,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
      preload: path.join(__dirname, 'preload.cjs')
    }
  });
  win.loadFile(path.join(__dirname, 'renderer', 'index.html'));
  return win;
}

ipcMain.handle('get-info', () => serverInfo);

ipcMain.handle('get-permissions', () => {
  if (!serverInfo) return null;
  const ports = currentPorts();
  const firewall = checkFirewallRule();
  return {
    firewall,
    dataDir: dataDir(),
    httpPort: serverInfo.httpPort,
    httpsPort: serverInfo.httpsPort,
    ports
  };
});

ipcMain.handle('get-cameras', async () => {
  if (!serverInfo) return [];
  try {
    const res = await apiFetch('/api/cameras');
    if (!res.ok) return [];
    const data = await res.json();
    return data.cameras || [];
  } catch {
    return [];
  }
});

ipcMain.handle('update-camera-settings', async (_event, cameraId, settings) => {
  if (!serverInfo) return null;
  const id = String(cameraId ?? '').trim();
  if (!id || !settings || typeof settings !== 'object') return null;
  try {
    const res = await apiFetch(`/api/cameras/${encodeURIComponent(id)}`, {
      method: 'PATCH',
      body: JSON.stringify({ settings })
    });
    if (!res.ok) return null;
    const data = await res.json();
    return data.camera ?? null;
  } catch {
    return null;
  }
});

ipcMain.handle('delete-camera', async (_event, cameraId) => {
  if (!serverInfo) return false;
  try {
    const res = await apiFetch(`/api/cameras/${encodeURIComponent(String(cameraId ?? ''))}`, {
      method: 'DELETE'
    });
    return res.ok;
  } catch {
    return false;
  }
});

ipcMain.handle('remove-firewall-rule', async () => {
  await removeFirewallRule();
  return true;
});

ipcMain.handle('add-firewall-rule', () => {
  if (!serverInfo) return false;
  applyFirewall(currentPorts());
  return true;
});

ipcMain.handle('get-data-dir', () => dataDir());

ipcMain.on('open-browser', (_event, url) => {
  if (typeof url === 'string' && /^https?:\/\//.test(url)) shell.openExternal(url);
});

ipcMain.on('open-device-manager', () => {
  try {
    execFile('mmc.exe', ['devmgmt.msc'], { windowsHide: false });
  } catch (err) {
    console.error('[device-manager] could not open:', err.message);
  }
});

ipcMain.on('open-camera-settings', () => {
  shell.openExternal('ms-settings:privacy-camera').catch(() => {});
});

ipcMain.on('set-theme', (_event, pref) => {
  if (pref !== 'system' && pref !== 'light' && pref !== 'dark') return;
  nativeTheme.themeSource = pref;
  if (win && !win.isDestroyed()) win.setBackgroundColor(windowBackground());
});

nativeTheme.on('updated', () => {
  if (win && !win.isDestroyed()) win.setBackgroundColor(windowBackground());
});

ipcMain.on('quit', () => app.quit());

app.whenReady().then(async () => {
  let startError = null;
  try {
    await startBackend();
  } catch (err) {
    startError = err;
    console.error('Failed to start the server:', err);
  }

  if (serverInfo) {
    applyFirewall(currentPorts());
  }

  const mainWin = createWindow();
  mainWin.webContents.on('did-finish-load', () => {
    if (startError) {
      mainWin.webContents.send('start-error', startError.message || String(startError));
    }
  });
});

app.on('window-all-closed', () => {
  app.quit();
});

app.on('before-quit', (event) => {
  if (quitting) return;
  if (!serverProc) return;
  event.preventDefault();
  quitting = true;
  stopBackend()
    .catch(() => {})
    .finally(() => app.exit(0));
});
