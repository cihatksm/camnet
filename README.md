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
- **Portable desktop app** (single `.exe`) with a control panel, QR code, and a **Settings &amp; Permissions** panel for managing the firewall rule and registered cameras.
- **Windows camera without OBS** — a system-wide Media Foundation virtual camera that appears in Windows Camera, Teams, Zoom, Discord and browsers.
- **Desktop stream settings** — change resolution, frame rate, quality, rotation, camera side, mirror, microphone and preview from the desktop app; changes are pushed live to the phone while it is streaming.
- **Light / dark theme** that follows the system, with a per-device toggle.
- **Stable camera identity per device** — reopening the app resumes the same camera instead of creating duplicates.
- **Live notifications** in the desktop app when a device connects or disconnects.
- **Installable PWA** for phones ("Add to Home Screen").
- **HTTPS certificate generated automatically** on first run.
- **No database** — camera data lives in `~/.camnet/cameras.json`.
- **Nothing is recorded**; the image is only transmitted live.
- Automatic reconnect when the connection drops.
- **Update check** against GitHub Releases at startup and from the app (desktop Settings panel and web home footer), with a direct link to the release and installer.
- **Internet connectivity check** at startup (and on retry): a warning banner in the desktop app and web UI explains when the network is unreachable, while local streaming keeps working.

---

## Requirements

- **Rust** (stable toolchain, MSVC on Windows) to build and run the server.
- **Node.js** `^20.19.0` or `>=22.12.0` only for the UI build and desktop tooling.
- **Windows 10/11** to build the portable `.exe` (the Rust server itself is cross-platform).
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

## Desktop app (portable `.exe`)

Build a single, double-clickable Windows executable:

```bash
npm run dist:win
```

This produces **`release/CamNet.exe`** (portable, no Node.js required on the target machine).

What it does:

- **Starts as a normal user — no UAC prompt on launch.** The window appears immediately while the Rust server starts in the background, so startup is fast.
- **Firewall on demand:** the Settings &amp; Permissions tab can add or update the TCP 3000/3443 rule on all network profiles; Windows asks for administrator permission only for that change (the rule persists afterwards). The standalone `allow-firewall.bat` is still available as a one-time fix.
- Starts the HTTP + HTTPS server automatically.
- Opens a small control panel with the addresses, copy buttons, a **QR code** for phones, the camera count, a **Cameras** tab for deleting cameras, a **Settings &amp; Permissions** tab for firewall rule management, and **Open in browser** / **Quit**.
- **Windows Virtual Camera — no OBS**: registers and starts a system-wide camera. It appears in Windows Camera, Teams, Zoom, Discord, browsers and **Settings → Bluetooth &amp; devices → Cameras**; Device Manager lists virtual cameras under **Software devices**.
- **Stream settings** card: pick a camera and edit resolution, frame rate, quality, rotation, camera side, mirror, microphone and preview. Settings are saved on the server and **applied live** to a phone that is already streaming.
- Stores cameras, settings and certificates in **`~/.camnet`** (portable: in the user's profile folder, not next to the executable).
- Copies the virtual camera media source to `C:\ProgramData\CamNet\vcam` so the Windows Frame Server services can load it.

**First launch notes:**

- Windows SmartScreen may warn because the executable is unsigned: choose **More info → Run anyway**.
- Make sure ports 3000/3443 are free (stop `npm run dev` / `npm start` before launching the app).
- If you prefer not to use the desktop app, `allow-firewall.bat` is still available as a standalone firewall fix.

---

## PWA (phones)

The web app can be installed like a native app:

- **Android / Chrome:** menu → **Install app** / **Add to Home screen**
- **iPhone / Safari:** Share → **Add to Home Screen**

It opens full-screen without the browser address bar and loads faster thanks to the service worker. The first visit still requires accepting the self-signed HTTPS certificate.

---

## HTTPS certificate (removing the browser warning)

CamNet creates a local **CamNet Local CA** on first run and signs the HTTPS
certificate for `localhost`, `127.0.0.1`, the computer name and every current LAN
address with it. The CA stays the same across renewals, so a device that trusts it
once keeps trusting it after the certificate is renewed (for example when the LAN
IP changes).

- **This computer:** the desktop app automatically adds the CamNet Local CA to the
  current Windows user's trusted root store (no administrator rights needed).
  From the web interface use **Network access → Trust on this PC**.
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
2. In the desktop app, open **Windows Virtual Camera — no OBS**.
3. Pick the camera and press **Start**.

Windows apps now list **CamNet Virtual Camera (Windows Virtual Camera)**:

- Windows Camera
- Microsoft Teams, Zoom, Discord and browsers
- **Settings → Bluetooth &amp; devices → Cameras**

> Device Manager shows user-mode virtual cameras under **Software devices**, not under the physical **Cameras** class. This is how Windows exposes Media Foundation virtual cameras; applications still see it as a normal camera. Use the **Device Manager** button in the desktop app to open it.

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
electron/          Desktop app (Electron main process + control panel)
public/            Static assets (manifest, service worker, icons)
~/.camnet/         Data folder (created on first run)
  cameras.json     Registered cameras (id, name, key, settings)
  config.json      Server settings
  certs/           Auto-generated HTTPS certificate (not committed)
dist/              Built UI
release/           Portable desktop build output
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
- Start it from the desktop app: **Windows Virtual Camera — no OBS** → select a camera → **Start**.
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
npm run dist:win       # build the portable Windows desktop app
```

`npm run dev` starts both the Rust API/WebSocket server (ports 3000/3443) and Vite. Use either `npm run dev` or `npm start`, not both at the same time.

---

## License

[MIT](LICENSE) © cihatksm
