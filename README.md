# CamNet

Turn phones, tablets and computers on your local network into **live cameras for OBS** — no database, no cloud, no recording.

CamNet runs a small local server. Any device on the same network opens the web app, shares its camera, and gets a stable path (`/c/<camera-id>`) that OBS can consume. Video flows directly from the device to OBS over WebRTC, with an automatic MJPEG fallback.

---

## Features

- **Multi-device camera sharing** over the local network.
- **WebRTC** for low latency, with an automatic **MJPEG** fallback.
- **Stable per-device paths** — every camera gets a unique 4-digit ID (`/c/4821`). No name is required; the ID is generated automatically.
- **OBS Browser Source** and **Media Source / VLC Source** support.
- Live thumbnails, viewer counts and **QR pairing** on the home page.
- Per-camera settings: resolution, frame rate, quality, microphone, **rotation** (0°/90°/180°/270°) and preview mirror.
- **Preview off by default** on phones to save battery.
- **Battery saver mode** and automatic low-battery suggestion to reduce phone drain.
- **Mobile app experience (PWA)** — phones and tablets open straight into the dedicated `/mobile` screen and can share their camera with one tap; installable to the home screen.
- **Native Android APK** — `CamNet-Android-x.y.z.apk` wraps the mobile screen in a WebView app with one-time server address setup, camera/microphone permissions, local HTTPS handling and back-button navigation.
- **Linux output** — portable `CamNet-Linux-x64.tar.gz` with the Rust server and web UI for x86_64 Linux.
- **Portable Windows package** — `CamNet.exe` (Rust server + web UI, no Electron): starts without administrator rights and opens the dashboard in your default browser. QR pairing, firewall rule management and camera controls live in the dashboard.
- **Windows camera without OBS** — a system-wide Media Foundation virtual camera that appears in Windows Camera, Teams, Zoom, Discord and browsers.
- **Stream settings** — change resolution, frame rate, quality, rotation, camera side, mirror, microphone and preview from the dashboard; changes are pushed live to the phone while it is streaming.
- **Light / dark theme** that follows the system, with a per-device toggle.
- **Stable camera identity per device** — reopening the app resumes the same camera instead of creating duplicates.
- **Live status in the browser** — online indicators, viewer counts, preview thumbnails and automatic refresh.
- **Installable PWA** for phones ("Add to Home Screen").
- **HTTPS certificate generated automatically** on first run with a local CA.
- **No database** — camera data lives in `~/.camnet/cameras.json` (or `data/` in a development checkout).
- **Nothing is recorded**; the image is only transmitted live.
- Automatic reconnect when the connection drops.
- **One-click Windows installer** — `CamNet-Setup-x.y.z.exe` installs per-user (no admin), creates Start Menu/Desktop shortcuts and an uninstaller; a portable zip remains available.
- **In-app updates** — the dashboard detects new GitHub releases, downloads the setup executable with SHA-256 verification, runs the silent installer and restarts automatically.
- **Update check** against GitHub Releases at startup and from the dashboard footer, with a direct link to the release and installer.
- **Internet connectivity check** at startup (and on retry): a warning banner in the app explains when the network is unreachable, while local streaming keeps working.

---

## Requirements

- **Rust** (stable toolchain, MSVC on Windows) to build and run the server.
- **Node.js** `^20.19.0` or `>=22.12.0` only for building the UI and Windows package.
- **Windows 10/11** to build the portable package (the Rust server itself is cross-platform).
- **Windows 11** (build 22000+) for the built-in **Windows camera without OBS** (Media Foundation virtual camera).
- A modern browser on the devices (Chrome, Edge, Safari, Firefox).

---

## Quick start

```bash
npm install
npm run build
npm start          # builds and runs the Rust server
```

Or run the server directly:

```bash
cargo run --release --manifest-path rust/Cargo.toml
```

The terminal prints the addresses:

```
This computer      : http://localhost:3000
Devices on your LAN: http://192.168.x.x:3000
Camera sharing     : https://192.168.x.x:3443
```

- **Watch / OBS:** `http://<server-ip>:3000`
- **Camera sharing (phones):** `https://<server-ip>:3443`

### Phone / tablet

1. Open `https://<server-ip>:3443` on the phone.
2. Accept the certificate warning once:
   - **Android/Chrome:** Advanced → Proceed
   - **iPhone/Safari:** Show Details → visit this website → Continue
3. Click **Share camera**, name the device, allow camera access.
4. Copy the OBS link from the share page.

> Camera access on phones only works over HTTPS (or `localhost`). That is why the server also runs HTTPS on port 3443 with a self-signed certificate.

---

## Windows installation / updates

Build the release files:

```bash
npm run dist:win
```

This produces:

- **`release/CamNet-Setup-<version>.exe`** — recommended installer (NSIS, ~11 MB). Installs per-user to `%LOCALAPPDATA%\Programs\CamNet` with no UAC prompt, creates Desktop and Start Menu shortcuts and registers an uninstaller in Windows Settings → Apps. After installation, **Launch CamNet** starts the Rust server and opens the dashboard in your browser.
- **`release/CamNet-win64.zip`** — portable folder (`CamNet.exe`, `dist/`, `native/`) for users who prefer not to install.
- `.sha256` files for both assets.

What the app does:

- **Starts in the system tray as a normal user — no UAC prompt on launch.** No browser window pops up unexpectedly: a CamNet tray icon appears with a notification. **Left-click** the icon to open the dashboard in your browser, **right-click** it for `Open CamNet dashboard`, `Open mobile page` and `Quit CamNet`. Use `--open` to open the browser immediately, or `--no-open` to only run the server. Release builds use the Windows GUI subsystem, so no console window appears on double-click.
- **Single instance:** launching again while already running shows a native warning dialog and leaves the first instance untouched; use the tray icon to open the dashboard or quit.
- **In-app update (Windows):** when a newer GitHub release is available, the dashboard shows **Install update**. CamNet downloads `CamNet-Setup-*.exe` to a temp folder, verifies its SHA-256 digest, runs it silently (`/S`), shuts the old server down and the new version starts automatically. On Linux/Android, download the matching release asset from the release page.
- **Firewall on demand:** the dashboard's **Network access → Windows Firewall** card shows the current rule and can add/repair or remove TCP 3000/3443 on all network profiles; Windows asks for administrator permission only for that change. The standalone `allow-firewall.bat` is still available as a one-time fix.
- Starts the HTTP + HTTPS server automatically.
- Dashboard features: addresses, copy buttons, **QR code** for phones, camera management, stream settings, OBS/Windows virtual camera controls, certificate trust, update check and internet status.
- **Windows Virtual Camera — no OBS**: registers and starts a system-wide camera. It appears in Windows Camera, Teams, Zoom, Discord, browsers and **Settings → Bluetooth &amp; devices → Cameras**; Device Manager lists virtual cameras under **Software devices**.
- Custom app-style top bar with **Window Controls Overlay** support: when installed as a desktop PWA (Chrome/Edge), the header becomes the draggable window titlebar and native window buttons sit in the top-right corner.
- Data (cameras, settings, certificates) is stored in **`~/.camnet`** and is kept across updates/uninstall.
- Copies the virtual camera media source to `C:\ProgramData\CamNet\vcam` on registration.

**First launch notes:**

- Windows SmartScreen may warn because the installer/executable is unsigned: choose **More info → Run anyway**.
- Make sure ports 3000/3443 are free (stop `npm run dev` / `npm start` before launching the installed app).
- If you prefer not to use the package, `allow-firewall.bat` is still available as a standalone firewall fix.

**Building the installer requires NSIS** (`makensis.exe`). The build script looks for `MAKENSIS` env variable, `C:\Program Files (x86)\NSIS\makensis.exe`, or an existing NSIS cache (for example from electron-builder).

---

## Mobile app (PWA + Android APK)

Phones and tablets get a dedicated mobile screen at **`/mobile`** (QR codes on the dashboard point there automatically, and installed PWAs start on it):

- One large **Share my camera** action reuses this device's existing camera (or creates one) and goes straight to streaming.
- **Cameras on this network** list with live badges, last-seen info, preview thumbnails, direct **Watch** and **Share** buttons.
- Same shadcn-svelte design, light/dark theme and offline/internet warnings as the dashboard.
- When you open the main address on a phone, CamNet redirects automatically to `/mobile` (use `/?desktop=1` to force the desktop dashboard).

### Android APK

Download `CamNet-Android-<version>.apk` from the GitHub release and install it (allow “Install unknown apps” for your browser/file manager). On first launch:

1. Enter the HTTPS address shown in the CamNet dashboard, for example `192.168.1.235:3443` (just the IP works — port 3443 is assumed).
2. Allow camera and microphone permissions when Android asks.
3. Tap **Share my camera** — the rest is the same mobile PWA screen, including camera switching, settings, OBS links and live preview.

The APK accepts the local CamNet CA for the configured LAN server, so the browser certificate warning does not appear inside the app. Change the server address later from **Back → Change server address**.

### PWA install

Install the web app like a native app:

- **Android / Chrome:** menu → **Install app** / **Add to Home screen**
- **iPhone / Safari:** Share → **Add to Home Screen**

It opens full-screen without the browser address bar and loads faster thanks to the service worker. Install the CamNet CA certificate once (see the next section) if you want to avoid the certificate warning permanently.

---

## Linux (x86_64)

Download **`CamNet-Linux-x64.tar.gz`** from the release, then:

```bash
tar -xzf CamNet-Linux-x64.tar.gz
cd CamNet-Linux-x64
./CamNet            # or: sh CamNet.sh
```

The Rust server starts on HTTP 3000 / HTTPS 3443 and opens the dashboard in your default browser (`--no-open` or `CAMNET_OPEN_BROWSER=0` disables this). Data lives in `~/.camnet`. Linux does not include the Windows virtual-camera/firewall helpers; OBS Browser Source / MJPEG streaming, mobile sharing, updates and the dashboard work normally. To silence HTTPS warnings on Linux, download the CA from the dashboard and add it to your browser/system trust store.

---

## HTTPS certificate (removing the browser warning)

CamNet creates a local **CamNet Local CA** on first run and signs the HTTPS
certificate for `localhost`, `127.0.0.1`, the computer name and every current LAN
address with it. The CA stays the same across renewals, so a device that trusts it
once keeps trusting it after the certificate is renewed (for example when the LAN
IP changes).

- **This computer:** the Rust server automatically adds the CamNet Local CA to the
  current Windows user's trusted root store on first run (no administrator rights
  needed; disable with `CAMNET_TRUST_CA=0`). The dashboard also has a
  **Network access → Trust on this PC** button.
- **Phones / other devices:** use **Download CA certificate** (also available at
  `/api/certs/ca.crt`) and install it once. On Android: Settings → Security →
  Encryption & credentials → Install a certificate → CA certificate. On iOS:
  install the downloaded profile, then enable it in Settings → General → About →
  Certificate Trust Settings.
- Certificate files are stored in the data folder under `certs/`:
  `ca.pem` / `ca.der` / `ca.key` (local CA) and `cert.pem` / `key.pem` (server
  certificate). The server certificate is renewed automatically when it is close
  to expiry or the LAN addresses change.

---

## Windows camera (no OBS)

CamNet can register itself as a **system-wide Windows camera** using the Media Foundation virtual camera API. No OBS installation is required.

1. Start sharing a camera from a phone (or create a camera on the computer).
2. In the dashboard, open **Virtual camera outputs → Windows Camera**.
3. Pick the camera and press **Start Windows camera**.

Windows apps now list **CamNet Virtual Camera (Windows Virtual Camera)**:

- Windows Camera
- Microsoft Teams, Zoom, Discord and browsers
- **Settings → Bluetooth &amp; devices → Cameras**

> Device Manager shows user-mode virtual cameras under **Software devices**, not under the physical **Cameras** class. This is how Windows exposes Media Foundation virtual cameras; applications still see it as a normal camera. Open Device Manager with `devmgmt.msc` (or the taskbar search).

Notes:

- A **one-time administrator registration** is required; Windows asks for permission only when you press **Register** (or **Start** before registering). The app itself keeps running as a normal user.
- The camera exists while CamNet is running and the virtual camera is started. Stopping it removes the device.
- The camera source reads the MJPEG fallback from `http://127.0.0.1:<httpPort>/c/<camera-id>.mjpeg`, so it works even when the phone uses WebRTC for OBS.
- Windows 11 build 22000+ is required for this feature.

---

## OBS (optional)

### Method 1 — Browser Source (recommended)

1. Sources → **+** → **Browser**
2. URL: `http://<server-ip>:3000/c/<camera-id>`
3. Width / height: `1280` / `720` (match your camera)
4. Turn **off** “Shutdown source when not visible”.

### Method 2 — Media Source / VLC (if WebRTC misbehaves)

```
http://<server-ip>:3000/c/<camera-id>.mjpeg
```

Add it as **Media Source** or **VLC Video Source** in OBS. MJPEG needs no browser and is usually lower latency, but uses more bandwidth.

---

## Watch URL parameters

| Parameter | Values | Description |
|---|---|---|
| `mode` | `auto` (default), `webrtc`, `ws` | Transport. `ws` = MJPEG. |
| `fit` | `contain` (default), `cover` | `cover` fills the frame and crops edges. |
| `mute` | `1` (default), `0` | `0` enables microphone audio. |
| `hud` | `1` (default), `0` | `0` hides the name/status overlay. |

Example:

```
http://192.168.1.20:3000/c/phone-ab12?fit=cover&hud=0
```

The watch page reconnects automatically. If WebRTC produces no frames within 8 seconds, it falls back to MJPEG.

---

## How it works

- **Signaling:** browsers connect over `/ws`; the server only relays SDP/ICE messages. Video flows directly from the device to OBS over WebRTC.
- **MJPEG fallback:** the publisher encodes JPEG frames on a canvas and sends them over WebSocket; the server distributes them to viewers and `.mjpeg` HTTP clients.
- **Rotation:** when set, the video is drawn to a canvas with the requested rotation and the rotated track is used for both WebRTC and MJPEG.
- **Persistence:** only the camera list (`~/.camnet/cameras.json`). Video, audio and recordings never touch disk.
- **Keys:** each camera's publish key is stored only in the creating browser's `localStorage` and in `~/.camnet/cameras.json`.

---

## Configuration

`~/.camnet/config.json` is created on first run:

```json
{
  "httpPort": 3000,
  "httpsPort": 3443,
  "bind": "0.0.0.0",
  "siteName": "CamNet",
  "maxCameras": 100,
  "maxViewersPerCamera": 12,
  "iceServers": [],
  "defaultWidth": 1280,
  "defaultHeight": 720,
  "defaultFps": 24,
  "defaultQuality": 0.72
}
```

- `httpsPort: 0` disables HTTPS (and therefore camera sharing from phones).
- `iceServers` — extra STUN/TURN servers for WebRTC. Usually unnecessary on a LAN.
- Restart the server after changing settings.

---

## Data layout

```
rust/              Rust server (API, WebSocket signaling, MJPEG)
src/               Svelte UI (Tailwind CSS v4 + shadcn-svelte components)
  routes/Mobile.svelte  Mobile PWA sharing screen (/mobile)
android/           Native Android WebView wrapper source (APK build)
installer/         NSIS installer script (CamNet.nsi)
native/            Windows Media Foundation virtual camera binaries
public/            PWA manifest (Window Controls Overlay), service worker, icons
~/.camnet/         Data folder for packaged builds (data/ in a checkout)
  cameras.json     Registered cameras (id, name, key, settings)
  config.json      Server settings
  certs/           Auto-generated HTTPS certificate & local CA (not committed)
dist/              Built UI
release/           Windows package output (CamNet-win64.zip)
```

`~/.camnet/cameras.json`, `~/.camnet/certs/` and build outputs are excluded from git.

---

## Troubleshooting

**Phone says “camera access unavailable”**
Use the HTTPS address (`https://<ip>:3443`) and accept the certificate warning.

**Phone cannot reach the server**
- Make sure both devices are on the same Wi-Fi / subnet.
- Allow TCP 3000 and 3443 in Windows Firewall (run `allow-firewall.bat`).
- Guest networks and AP/client isolation block device-to-device traffic.

**CamNet Virtual Camera is not listed in an app**
- **Start it from the dashboard:** **Windows Camera** card → select a camera → **Start Windows camera**.
- Check **Settings → Bluetooth &amp; devices → Cameras**. Device Manager shows virtual cameras under **Software devices**, not under **Cameras**.
- The camera is registered once with administrator rights (Windows asks for permission only when you press **Register**).
- The phone must be sharing a camera; until then the virtual camera shows a waiting screen.
- Windows 11 build 22000+ is required for the Media Foundation virtual camera API.

**Black screen in OBS**
- First check `http://<ip>:3000/c/<id>` in a browser.
- Keep “Shutdown source when not visible” off.
- If WebRTC fails, add `?mode=ws` or use the `.mjpeg` address as Media Source.

**High latency**
- `?mode=ws` usually gives lower latency (at the cost of bandwidth).
- Use 720p and 24 fps.

**Battery drain on the phone**
- The self-preview is off by default; keep it off unless you need framing.
- Lower the screen brightness, use 720p/24 fps, and keep the microphone off.
- Keep the device charging; mobile browsers stop the camera when the screen locks.

**Two devices connect to the same camera**
The latest publisher takes over; the previous device is notified.

---

## Security

CamNet is built for **local networks**. Watch pages (`/c/<id>`) require no key, so anyone on your network can watch the cameras. Do not expose it directly to the internet; use a VPN (for example Tailscale) for remote access.

The HTTPS certificate is generated automatically in `~/.camnet/certs/`. To use your own, place `cert.pem` and `key.pem` there.

---

## Development

```bash
npm run dev            # Rust backend + Vite dev server together
npm start              # production server (cargo run --release)
npm run build          # build the UI
npm run build:server   # build the release Rust server binary
npm run icons          # regenerate PWA icons
npm run smoke          # end-to-end protocol test against a running server
npm run dist:win       # build installer + portable zip in release/
npm run dist:android   # build signed Android APK in release/
npm run dist:linux     # build Linux tar.gz in release/
```

`npm run dev` starts both the Rust API/WebSocket server (ports 3000/3443) and Vite. Use either `npm run dev` or `npm start`, not both at the same time.

Build prerequisites:

- **Windows installer:** NSIS (`makensis.exe`)
- **Android APK:** Android SDK build-tools/platform + JDK 17+ (`ANDROID_HOME` or `C:\Android\Sdk`); no Gradle required
- **Linux:** `rustup target add x86_64-unknown-linux-musl`, Zig 0.15 and `cargo-zigbuild`; then `cargo zigbuild --release --target x86_64-unknown-linux-musl --manifest-path rust/Cargo.toml` before `npm run dist:linux`

---

## License

[MIT](LICENSE) © cihatksm
