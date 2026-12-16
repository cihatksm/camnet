<script>
  import { onMount } from 'svelte';
  import {
    ArrowLeft,
    BatteryCharging,
    BatteryMedium,
    Camera,
    Check,
    CircleAlert,
    Copy,
    ExternalLink,
    Gauge,
    Lightbulb,
    LoaderCircle,
    Monitor,
    Pencil,
    Play,
    QrCode,
    Radio,
    Route,
    Settings2,
    ShieldAlert,
    SlidersHorizontal,
    Square,
    Users,
    Video,
    Wifi
  } from '@lucide/svelte';
  import { api, getToken } from '../lib/api.js';
  import { Broadcaster } from '../lib/broadcaster.js';
  import { copyText, formatBitrate, isSecureEnough } from '../lib/util.js';
  import { getOwnedCamera, rememberOwnedCamera } from '../lib/identity.js';
  import ThemeToggle from '../lib/ThemeToggle.svelte';
  import { Alert, AlertDescription, AlertTitle } from '$lib/components/ui/alert/index.js';
  import { Badge } from '$lib/components/ui/badge/index.js';
  import { Button } from '$lib/components/ui/button/index.js';
  import {
    Card,
    CardContent,
    CardDescription,
    CardFooter,
    CardHeader,
    CardTitle
  } from '$lib/components/ui/card/index.js';
  import { Label } from '$lib/components/ui/label/index.js';
  import { Separator } from '$lib/components/ui/separator/index.js';
  import { Skeleton } from '$lib/components/ui/skeleton/index.js';
  import { Switch } from '$lib/components/ui/switch/index.js';

  const selectClass =
    'flex h-9 w-full rounded-md border border-input bg-background px-3 py-1 text-sm shadow-xs outline-none transition-[color,box-shadow] focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30';

  let { id } = $props();

  let camera = $state(null);
  let info = $state(null);
  let token = $state('');
  let loading = $state(true);
  let notFound = $state(false);
  let forbidden = $state(false);

  let stream = $state(null);
  let live = $state(false);
  let starting = $state(false);
  let changing = $state(false);
  let error = $state('');
  let connState = $state('idle');
  let viewers = $state(0);
  let peers = $state(0);
  let bitrate = $state(0);
  let sentFps = $state(0);
  let pump = $state(false);
  let actual = $state(null);

  let devices = $state([]);
  let selectedDevice = $state('');
  let copied = $state('');

  let settings = $state({
    width: 1280,
    height: 720,
    fps: 24,
    quality: 0.72,
    audio: false,
    mirror: false,
    rotation: 0,
    preview: false,
    facing: 'user'
  });

  let batterySaver = $state(false);
  let batteryLevel = $state(null);
  let batteryCharging = $state(false);

  let videoEl = $state(null);
  let broadcaster = null;
  let wakeLock = null;
  let saveTimer = null;

  const canShare = $derived(
    typeof navigator !== 'undefined' && Boolean(navigator.mediaDevices?.getUserMedia)
  );
  const httpsShare = $derived(
    info?.httpsPort ? `https://${info.primaryIp}:${info.httpsPort}${location.pathname}` : ''
  );
  const obsUrl = $derived(
    info ? `http://${info.primaryIp}:${info.httpPort}/c/${id}` : ''
  );
  const mjpegUrl = $derived(obsUrl ? `${obsUrl}.mjpeg` : '');
  const qrSrc = $derived(`/api/qr.svg?text=${encodeURIComponent(obsUrl)}`);
  const connLabel = $derived(
    ({
      idle: 'Ready',
      connecting: 'Connecting',
      online: 'Live',
      reconnecting: 'Reconnecting',
      replaced: 'Replaced'
    })[connState] ?? connState
  );
  const lowBattery = $derived(
    batteryLevel != null && batteryLevel <= 0.2 && !batteryCharging && !batterySaver
  );

  $effect(() => {
    const video = videoEl;
    const media = stream;
    if (!video) return;
    if (video.srcObject !== media) video.srcObject = media;
    if (media && live && settings.preview) {
      video.play().catch(() => {});
    } else {
      video.pause();
    }
  });

  $effect(() => {
    const track = stream?.getVideoTracks?.()[0];
    if (!track) {
      actual = null;
      return;
    }
    const s = track.getSettings?.() ?? {};
    if (s.width && s.height) {
      actual = {
        width: s.width,
        height: s.height,
        frameRate: Math.round(s.frameRate || settings.fps)
      };
    }
  });

  $effect(() => {
    if (!live) return;
    const handler = (event) => {
      event.preventDefault();
      event.returnValue = '';
    };
    window.addEventListener('beforeunload', handler);
    return () => window.removeEventListener('beforeunload', handler);
  });

  onMount(() => {
    // A cookie can survive when localStorage was cleared or the app was
    // opened on another port, so hydrate the token map before reading it.
    getOwnedCamera();
    token = getToken(id) ?? '';

    (async () => {
      try {
        info = await api('/api/info');
      } catch {
        /* ignore */
      }

      try {
        const data = await api(`/api/cameras/${id}`);
        camera = data.camera;
        if (data.camera?.settings) {
          settings = { ...settings, ...data.camera.settings };
          selectedDevice = data.camera.settings.deviceId ?? '';
        }
      } catch {
        notFound = true;
        loading = false;
        return;
      }

      if (!token) {
        forbidden = true;
        loading = false;
        return;
      }

      loading = false;

      rememberOwnedCamera({ id, token, name: camera?.name ?? '' });

      const wantsStart = new URLSearchParams(location.search).get('start') === '1';
      if (wantsStart && canShare && isSecureEnough()) {
        try {
          await start();
        } catch {
          /* fall back to showing the start button */
        }
      }
    })();

    const onVisible = () => {
      if (document.visibilityState === 'visible' && live) requestWakeLock();
    };
    document.addEventListener('visibilitychange', onVisible);

    // Battery API: show the level and auto-suggest battery saver when low.
    let battery = null;
    const syncBattery = () => {
      if (!battery) return;
      batteryLevel = battery.level != null ? battery.level : null;
      batteryCharging = Boolean(battery.charging);
    };
    if (navigator.getBattery) {
      navigator
        .getBattery()
        .then((b) => {
          battery = b;
          syncBattery();
          b.addEventListener('levelchange', syncBattery);
          b.addEventListener('chargingchange', syncBattery);
        })
        .catch(() => {});
    }

    return () => {
      document.removeEventListener('visibilitychange', onVisible);
      clearTimeout(saveTimer);
      try {
        broadcaster?.stop();
      } catch {
        /* ignore */
      }
      for (const track of stream?.getTracks() ?? []) track.stop();
      releaseWakeLock();
    };
  });

  function constraints(relaxed = false) {
    let video;
    if (relaxed) {
      video = selectedDevice
        ? { deviceId: { exact: selectedDevice } }
        : (settings.facing ? { facingMode: { ideal: settings.facing } } : {});
    } else {
      video = {
        width: { ideal: settings.width },
        height: { ideal: settings.height },
        frameRate: { ideal: settings.fps, max: 60 }
      };
      if (selectedDevice) video.deviceId = { exact: selectedDevice };
      else if (settings.facing) video.facingMode = { ideal: settings.facing };
    }

    const audio = settings.audio
      ? { echoCancellation: true, noiseSuppression: true, autoGainControl: true }
      : false;

    return { video, audio };
  }

  async function openMedia(constraints, attempts = 3) {
    let lastError;
    for (let attempt = 0; attempt < attempts; attempt++) {
      try {
        return await navigator.mediaDevices.getUserMedia(constraints);
      } catch (err) {
        lastError = err;
        // Android may keep the previous camera for a moment after stop().
        if (err?.name !== 'NotReadableError' || attempt === attempts - 1) throw err;
        await new Promise((resolve) => setTimeout(resolve, 300));
      }
    }
    throw lastError;
  }

  async function getMedia({ allowDefaultFallback = false } = {}) {
    try {
      return await openMedia(constraints());
    } catch (err) {
      const retryable =
        err?.name === 'OverconstrainedError' ||
        err?.name === 'NotFoundError' ||
        err?.name === 'DevicesNotFoundError';
      if (!retryable) throw err;

      try {
        return await openMedia(constraints(true));
      } catch (retryErr) {
        if (allowDefaultFallback && selectedDevice) {
          selectedDevice = '';
          return openMedia(constraints(true));
        }
        throw retryErr;
      }
    }
  }

  function releaseCurrentCamera() {
    if (videoEl) {
      try {
        videoEl.pause();
      } catch {
        /* ignore */
      }
      videoEl.srcObject = null;
    }

    try {
      broadcaster?.stopCapture?.();
    } catch {
      /* ignore */
    }

    for (const track of stream?.getTracks?.() ?? []) {
      try {
        track.stop();
      } catch {
        /* ignore */
      }
    }
  }

  async function start() {
    if (starting || live) return;
    starting = true;
    error = '';

    try {
      if (!canShare) {
        throw Object.assign(new Error('insecure'), { name: 'SecurityError' });
      }
      const media = await getMedia({ allowDefaultFallback: true });
      stream = media;
      live = true;
      connState = 'connecting';

      const deviceId = media.getVideoTracks()[0]?.getSettings?.().deviceId;
      if (deviceId) selectedDevice = deviceId;

      settings.audio = media.getAudioTracks().length > 0;

      broadcaster = new Broadcaster({
        id,
        token,
        onEvent: handleEvent,
        onStats: handleStats
      });
      broadcaster.start(media, settings);

      await requestWakeLock();
      await loadDevices();
      saveSettings();
    } catch (err) {
      error = describeError(err);
      live = false;
      connState = 'idle';
      for (const track of stream?.getTracks() ?? []) track.stop();
      stream = null;
    } finally {
      starting = false;
    }
  }

  function stop() {
    live = false;
    connState = 'idle';
    viewers = 0;
    peers = 0;
    bitrate = 0;
    sentFps = 0;
    try {
      broadcaster?.stop();
    } catch {
      /* ignore */
    }
    broadcaster = null;
    for (const track of stream?.getTracks() ?? []) track.stop();
    stream = null;
    releaseWakeLock();
  }

  async function changeMedia(target = selectedDevice, { persist = true } = {}) {
    const next = typeof target === 'string' ? target : selectedDevice;
    const previousDevice =
      stream?.getVideoTracks?.()[0]?.getSettings?.().deviceId || selectedDevice || '';

    selectedDevice = next;

    if (!live || changing) {
      if (persist) saveSettings();
      return;
    }

    changing = true;
    error = '';

    releaseCurrentCamera();
    await new Promise((resolve) => setTimeout(resolve, 200));

    try {
      const media = await getMedia();
      stream = media;
      broadcaster?.setStream(media);

      const actualDevice = media.getVideoTracks()[0]?.getSettings?.().deviceId;
      if (actualDevice) selectedDevice = actualDevice;

      settings.audio = media.getAudioTracks().length > 0;
      await loadDevices();
      if (persist) saveSettings();
    } catch (err) {
      selectedDevice = previousDevice;
      await new Promise((resolve) => setTimeout(resolve, 200));
      try {
        const media = await getMedia();
        stream = media;
        broadcaster?.setStream(media);
        settings.audio = media.getAudioTracks().length > 0;
        await loadDevices();
      } catch {
        /* keep the original error below */
      }
      error = describeError(err);
    } finally {
      changing = false;
    }
  }

  function applyRemoteSettings(incoming) {
    if (!incoming || typeof incoming !== 'object') return;

    const next = { ...settings, ...incoming };
    const deviceChanged =
      incoming.deviceId !== undefined && incoming.deviceId !== selectedDevice;
    const mediaChanged =
      next.width !== settings.width ||
      next.height !== settings.height ||
      next.audio !== settings.audio ||
      next.facing !== settings.facing ||
      deviceChanged;

    const changed =
      mediaChanged ||
      next.fps !== settings.fps ||
      next.quality !== settings.quality ||
      next.rotation !== settings.rotation ||
      next.mirror !== settings.mirror ||
      next.preview !== settings.preview;

    if (!changed) return;

    settings = next;
    if (incoming.deviceId !== undefined) selectedDevice = incoming.deviceId;

    broadcaster?.updateSettings(settings);
    broadcaster?.setRotation(settings.rotation);

    if (live && mediaChanged) changeMedia(selectedDevice, { persist: false });
  }

  function changeQuality(event) {
    settings.quality = Number(event.currentTarget.value);
    broadcaster?.updateSettings(settings);
    saveSettings();
  }

  function changeFps(event) {
    settings.fps = Number(event.currentTarget.value);
    broadcaster?.updateSettings(settings);
    saveSettings();
  }

  function changeRotation(event) {
    settings.rotation = Number(event.currentTarget.value);
    broadcaster?.setRotation(settings.rotation);
    saveSettings();
  }

  function setResolution(value) {
    const [width, height] = value.split('x').map(Number);
    if (!width || !height) return;
    settings.width = width;
    settings.height = height;
    changeMedia();
  }

  function toggleAudio(checked) {
    settings.audio = Boolean(checked);
    changeMedia();
  }

  function toggleBatterySaver(checked) {
    batterySaver = Boolean(checked);
    broadcaster?.setBatterySaver(batterySaver);
  }

  function toggleMirror(checked) {
    settings.mirror = Boolean(checked);
    saveSettings();
  }

  function togglePreview(checked) {
    settings.preview = Boolean(checked);
    saveSettings();
  }

  async function loadDevices() {
    if (!navigator.mediaDevices?.enumerateDevices) return;
    try {
      const list = await navigator.mediaDevices.enumerateDevices();
      const mapped = list
        .filter((device) => device.kind === 'videoinput')
        .map((device, index) => ({
          id: device.deviceId,
          label: device.label || `Camera ${index + 1}`
        }));

      const merged = [...mapped];
      for (const device of devices) {
        if (!device.id) continue;
        if (merged.some((item) => item.id === device.id)) continue;
        if (merged.some((item) => item.label === device.label)) continue;
        merged.push(device);
      }
      devices = merged;
    } catch {
      /* ignore */
    }
  }

  function saveSettings() {
    if (!token) return;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      api(`/api/cameras/${id}`, {
        method: 'PATCH',
        headers: { 'x-camera-token': token },
        body: JSON.stringify({
          settings: { ...settings, deviceId: selectedDevice }
        })
      }).catch(() => {});
    }, 500);
  }

  function handleEvent({ type, payload }) {
    switch (type) {
      case 'settings':
        applyRemoteSettings(payload);
        break;
      case 'open':
      case 'hello':
        connState = 'online';
        if (payload?.viewerCount !== undefined) viewers = payload.viewerCount;
        break;
      case 'close':
        if (!live) break;
        connState = payload?.replaced ? 'replaced' : 'reconnecting';
        break;
      case 'reconnecting':
        connState = 'reconnecting';
        break;
      case 'viewers':
        if (payload?.count !== undefined) viewers = payload.count;
        else viewers = Math.max(0, viewers + (payload?.delta ?? 0));
        break;
      case 'replaced':
        connState = 'replaced';
        error = payload || 'Another device took over this camera.';
        break;
      case 'fatal':
        stop();
        connState = 'replaced';
        error = payload?.message || 'The streaming session ended.';
        break;
      case 'pump':
        pump = Boolean(payload);
        break;
      case 'error':
        error = payload;
        break;
      default:
        break;
    }
  }

  function handleStats(stats) {
    bitrate = stats.bitrate;
    sentFps = Math.round(stats.fps || 0);
    peers = stats.peers;
    pump = Boolean(stats.pump);
  }

  async function rename() {
    const name = prompt('Camera name', camera?.name ?? '');
    if (!name?.trim()) return;
    try {
      const data = await api(`/api/cameras/${id}`, {
        method: 'PATCH',
        headers: { 'x-camera-token': token },
        body: JSON.stringify({ name })
      });
      camera = data.camera;
      rememberOwnedCamera({ id, token, name: camera?.name ?? '' });
    } catch (err) {
      error = err.message;
    }
  }

  async function copy(text, key) {
    if (!text) return;
    const ok = await copyText(text);
    if (!ok) return;
    copied = key;
    setTimeout(() => {
      if (copied === key) copied = '';
    }, 1600);
  }

  async function requestWakeLock() {
    try {
      if ('wakeLock' in navigator) wakeLock = await navigator.wakeLock.request('screen');
    } catch {
      /* not supported */
    }
  }

  function releaseWakeLock() {
    try {
      wakeLock?.release?.();
    } catch {
      /* ignore */
    }
    wakeLock = null;
  }

  function describeError(err) {
    const name = err?.name;
    if (name === 'SecurityError' || err?.message === 'insecure') {
      return 'Camera access requires HTTPS. Open this page over a secure connection.';
    }
    switch (name) {
      case 'NotAllowedError':
        return 'Camera permission was denied. Allow access from the camera icon in the address bar and try again.';
      case 'NotFoundError':
        return 'No available camera was found.';
      case 'NotReadableError':
        return 'The camera is being used by another application. Close other apps and try again.';
      case 'OverconstrainedError':
        return 'This camera does not support the selected resolution. Choose a different one.';
      default:
        return err?.message || 'Could not start the camera.';
    }
  }

  const resolutionOptions = [
    { value: '1920x1080', label: '1080p · 1920×1080' },
    { value: '1280x720', label: '720p · 1280×720' },
    { value: '960x540', label: '540p · 960×540' },
    { value: '640x360', label: '360p · 640×360' }
  ];
  const resolutionValue = $derived(`${settings.width}x${settings.height}`);
  const previewTransform = $derived(() => {
    const parts = [];
    if (settings.mirror) parts.push('scaleX(-1)');
    const rotation = settings.rotation || 0;
    if (rotation === 90 || rotation === 270) parts.push(`rotate(${rotation}deg) scale(0.5625)`);
    else if (rotation) parts.push(`rotate(${rotation}deg)`);
    return parts.join(' ') || 'none';
  });
</script>

<header class="app-topbar sticky top-0 z-30 border-b bg-background/85 shadow-[0_1px_0_rgba(15,23,42,0.04)] backdrop-blur supports-[backdrop-filter]:bg-background/75 dark:shadow-[0_1px_0_rgba(255,255,255,0.04)]">
  <div class="app-topbar-inner mx-auto flex h-16 max-w-6xl items-center gap-2 px-4 sm:gap-3 sm:px-6">
    <a class="flex items-center gap-3" href="/" data-link>
      <span class="flex size-9 items-center justify-center rounded-lg bg-primary text-primary-foreground shadow-sm">
        <Video class="size-5" />
      </span>
      <span class="flex flex-col leading-tight">
        <span class="text-base font-semibold tracking-tight">CamNet</span>
        <span class="hidden text-[10px] font-medium uppercase tracking-[0.16em] text-muted-foreground sm:block">
          Camera sharing
        </span>
      </span>
    </a>
    <div class="flex-1"></div>
    {#if camera}
      <Button variant="outline" size="sm" class="max-w-[180px] gap-1.5" onclick={rename} title="Rename camera">
        <span class="truncate">{camera.name}</span>
        <Pencil class="size-3.5 shrink-0 text-muted-foreground" />
      </Button>
    {/if}
    <Badge
      variant="outline"
      class={live && connState === 'online'
        ? 'gap-1.5 border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-400'
        : 'gap-1.5 text-muted-foreground'}
    >
      <span class="size-1.5 rounded-full {live && connState === 'online' ? 'animate-pulse bg-emerald-500' : 'bg-muted-foreground/50'}"></span>
      <span class="hidden sm:inline">{live ? connLabel : 'Off'}</span>
    </Badge>
    <ThemeToggle />
    <Button variant="ghost" size="sm" class="gap-1.5" href="/" data-link>
      <ArrowLeft class="size-4" />
      <span class="hidden sm:inline">Home</span>
    </Button>
  </div>
</header>

<main class="mx-auto max-w-6xl px-4 py-6 sm:px-6 lg:py-8">
  {#if loading}
    <div class="grid gap-5 lg:grid-cols-3">
      <div class="space-y-4 lg:col-span-2">
        <Card class="gap-0 overflow-hidden py-0">
          <Skeleton class="aspect-video w-full rounded-none" />
          <div class="flex items-center gap-3 p-4">
            <Skeleton class="h-9 w-36" />
            <Skeleton class="h-4 w-48" />
          </div>
        </Card>
        <Card>
          <CardContent class="space-y-4">
            <Skeleton class="h-5 w-40" />
            <div class="grid gap-4 sm:grid-cols-2">
              {#each Array(4) as _}
                <div class="space-y-2">
                  <Skeleton class="h-3 w-20" />
                  <Skeleton class="h-9 w-full" />
                </div>
              {/each}
            </div>
          </CardContent>
        </Card>
      </div>
      <div class="space-y-4">
        <Card><CardContent class="space-y-3"><Skeleton class="h-5 w-36" /><Skeleton class="h-9 w-full" /><Skeleton class="h-9 w-full" /></CardContent></Card>
        <Card><CardContent class="space-y-3"><Skeleton class="h-5 w-24" /><Skeleton class="h-4 w-full" /><Skeleton class="h-4 w-4/5" /></CardContent></Card>
      </div>
    </div>
  {:else if notFound}
    <div class="grid min-h-[60vh] place-items-center">
      <Card class="w-full max-w-md">
        <CardContent class="items-center gap-3 px-6 py-8 text-center">
          <div class="flex size-12 items-center justify-center rounded-xl bg-muted text-muted-foreground">
            <Camera class="size-6" />
          </div>
          <div class="space-y-1">
            <h2 class="text-lg font-semibold">Camera not found</h2>
            <p class="text-sm text-muted-foreground">This path is not registered or the camera was deleted.</p>
          </div>
          <Button href="/" data-link>Back to home</Button>
        </CardContent>
      </Card>
    </div>
  {:else if forbidden}
    <div class="grid min-h-[60vh] place-items-center">
      <Card class="w-full max-w-md">
        <CardContent class="items-center gap-3 px-6 py-8 text-center">
          <div class="flex size-12 items-center justify-center rounded-xl bg-muted text-muted-foreground">
            <ShieldAlert class="size-6" />
          </div>
          <div class="space-y-1">
            <h2 class="text-lg font-semibold">This camera belongs to another device</h2>
            <p class="text-sm text-muted-foreground">
              The key stored in the browser that created this camera is missing on this device.
              Use the original device to start streaming, or create a new camera from the home page.
            </p>
          </div>
          <Button href="/" data-link>Back to home</Button>
        </CardContent>
      </Card>
    </div>
  {:else}
    <div class="space-y-5">
      {#if !isSecureEnough()}
        <Alert variant="destructive">
          <ShieldAlert class="size-4" />
          <AlertTitle>Secure connection required</AlertTitle>
          <AlertDescription class="flex flex-wrap items-center gap-3">
            <span>Camera access on phones and tablets only works over HTTPS.</span>
            {#if httpsShare}
              <Button variant="outline" size="sm" href={httpsShare}>Open with HTTPS</Button>
            {/if}
          </AlertDescription>
        </Alert>
      {/if}

      {#if error}
        <Alert variant="destructive">
          <CircleAlert class="size-4" />
          <AlertTitle>Streaming problem</AlertTitle>
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      {/if}

      <div class="grid gap-5 lg:grid-cols-[minmax(0,1.65fr)_minmax(300px,0.85fr)]">
        <div class="space-y-5">
          <Card class="gap-0 overflow-hidden py-0">
            <div class="relative aspect-video overflow-hidden bg-black">
              <video
                bind:this={videoEl}
                autoplay
                playsinline
                muted
                style:transform={previewTransform}
                class="absolute inset-0 size-full object-contain {live && !settings.preview ? 'hidden' : ''}"
              ></video>

              {#if live && !settings.preview}
                <div class="absolute inset-0 flex flex-col items-center justify-center gap-2 text-sm text-white/70">
                  <span class="size-2.5 animate-pulse rounded-full bg-emerald-400"></span>
                  <span>Streaming · preview off</span>
                </div>
              {/if}

              {#if !live}
                <div class="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-gradient-to-b from-slate-900 to-black px-6 text-center">
                  {#if starting}
                    <LoaderCircle class="size-7 animate-spin text-blue-400" />
                    <h3 class="text-lg font-semibold text-white">Preparing camera…</h3>
                    <p class="max-w-sm text-sm text-slate-400">
                      Choose <span class="font-medium text-slate-200">Allow</span> if your browser asks for permission.
                    </p>
                  {:else}
                    <div class="flex size-14 items-center justify-center rounded-2xl border border-blue-400/30 bg-blue-500/15 text-blue-400">
                      <Camera class="size-7" />
                    </div>
                    <h3 class="text-lg font-semibold text-white">Stream your camera</h3>
                    <p class="max-w-sm text-sm text-slate-400">
                      The stream runs in this tab until you stop it.
                    </p>
                    <Button class="mt-1 gap-2" onclick={start} disabled={!canShare}>
                      <Play class="size-4" />
                      Start streaming
                    </Button>
                    {#if !canShare}
                      <p class="text-xs text-slate-400">Camera access unavailable. Use the HTTPS address.</p>
                    {/if}
                  {/if}
                </div>
              {/if}

              {#if live}
                <div class="absolute left-3 top-3 inline-flex items-center gap-1.5 rounded-md border border-emerald-400/40 bg-black/60 px-2 py-1 text-[11px] font-semibold uppercase tracking-wider text-emerald-300 backdrop-blur">
                  <span class="size-1.5 animate-pulse rounded-full bg-emerald-400"></span>
                  LIVE
                </div>
                <div class="absolute bottom-3 right-3 rounded-md bg-black/60 px-2 py-1 font-mono text-[11px] text-slate-200 backdrop-blur">
                  {#if actual}
                    {actual.width}×{actual.height} · {sentFps || actual.frameRate} fps
                  {:else}
                    —
                  {/if}
                </div>
              {/if}
            </div>

            <CardFooter class="flex flex-wrap gap-3 border-t py-3">
              {#if live}
                <Button variant="destructive" class="gap-2" onclick={stop}>
                  <Square class="size-4" />
                  Stop streaming
                </Button>
              {:else}
                <Button class="gap-2" onclick={start} disabled={starting || !canShare}>
                  {#if starting}
                    <LoaderCircle class="size-4 animate-spin" />
                  {:else}
                    <Play class="size-4" />
                  {/if}
                  Start streaming
                </Button>
              {/if}
              <span class="text-xs text-muted-foreground">
                Keep this tab open · streaming stops if the phone screen locks
              </span>
            </CardFooter>
          </Card>

          <Card>
            <CardHeader>
              <div class="flex flex-wrap items-center justify-between gap-3">
                <div class="space-y-1">
                  <CardTitle class="flex items-center gap-2">
                    <SlidersHorizontal class="size-4 text-muted-foreground" />
                    Stream settings
                  </CardTitle>
                  <CardDescription>Saved to the server and applied live to this camera.</CardDescription>
                </div>
                <div class="flex flex-wrap items-center gap-2">
                  {#if batteryLevel != null}
                    <Badge variant="outline" class="gap-1 font-normal text-muted-foreground">
                      {#if batteryCharging}
                        <BatteryCharging class="size-3.5 text-emerald-600" />
                      {:else}
                        <BatteryMedium class="size-3.5" />
                      {/if}
                      {Math.round(batteryLevel * 100)}%
                    </Badge>
                  {/if}
                  {#if pump}
                    <Badge variant="secondary" class="text-primary">MJPEG active</Badge>
                  {/if}
                </div>
              </div>
            </CardHeader>
            <CardContent class="space-y-5">
              <div class="grid gap-4 sm:grid-cols-2">
                <div class="space-y-2">
                  <Label for="device" class="text-xs text-muted-foreground">Camera</Label>
                  <select
                    id="device"
                    class={selectClass}
                    value={selectedDevice}
                    onchange={(e) => changeMedia(e.currentTarget.value)}
                    disabled={!live || changing}
                  >
                    <option value="">Default camera</option>
                    {#each devices as device (device.id)}
                      <option value={device.id}>{device.label}</option>
                    {/each}
                  </select>
                </div>

                <div class="space-y-2">
                  <Label for="resolution" class="text-xs text-muted-foreground">Resolution</Label>
                  <select
                    id="resolution"
                    class={selectClass}
                    value={resolutionValue}
                    onchange={(e) => setResolution(e.currentTarget.value)}
                    disabled={!live}
                  >
                    {#each resolutionOptions as option (option.value)}
                      <option value={option.value}>{option.label}</option>
                    {/each}
                  </select>
                </div>

                <div class="space-y-2">
                  <Label for="fps" class="text-xs text-muted-foreground">Frame rate</Label>
                  <select id="fps" class={selectClass} value={String(settings.fps)} onchange={changeFps} disabled={!live}>
                    <option value="30">30 fps</option>
                    <option value="24">24 fps</option>
                    <option value="15">15 fps</option>
                    <option value="10">10 fps</option>
                  </select>
                </div>

                <div class="space-y-2">
                  <Label for="quality" class="text-xs text-muted-foreground">Quality</Label>
                  <select id="quality" class={selectClass} value={String(settings.quality)} onchange={changeQuality} disabled={!live}>
                    <option value="0.9">High</option>
                    <option value="0.72">Balanced</option>
                    <option value="0.55">Low bandwidth</option>
                  </select>
                </div>

                <div class="space-y-2 sm:col-span-2">
                  <Label for="rotation" class="text-xs text-muted-foreground">Rotation</Label>
                  <select id="rotation" class={selectClass} value={String(settings.rotation)} onchange={changeRotation} disabled={!live}>
                    <option value="0">0° (normal)</option>
                    <option value="90">90° clockwise</option>
                    <option value="180">180°</option>
                    <option value="270">270° clockwise</option>
                  </select>
                </div>
              </div>

              <Separator />

              <div class="grid gap-3 sm:grid-cols-2">
                <div class="flex items-center justify-between gap-3 rounded-lg border px-3 py-2.5">
                  <div class="space-y-0.5">
                    <Label for="toggle-audio" class="text-sm font-medium">Microphone</Label>
                    <p class="text-xs text-muted-foreground">Send audio with the stream</p>
                  </div>
                  <Switch
                    id="toggle-audio"
                    checked={settings.audio}
                    onCheckedChange={toggleAudio}
                    disabled={!live}
                  />
                </div>
                <div class="flex items-center justify-between gap-3 rounded-lg border px-3 py-2.5">
                  <div class="space-y-0.5">
                    <Label for="toggle-mirror" class="text-sm font-medium">Mirror preview</Label>
                    <p class="text-xs text-muted-foreground">Flip the local preview</p>
                  </div>
                  <Switch
                    id="toggle-mirror"
                    checked={settings.mirror}
                    onCheckedChange={toggleMirror}
                  />
                </div>
                <div class="flex items-center justify-between gap-3 rounded-lg border px-3 py-2.5">
                  <div class="space-y-0.5">
                    <Label for="toggle-preview" class="text-sm font-medium">Show preview</Label>
                    <p class="text-xs text-muted-foreground">Saves battery when off</p>
                  </div>
                  <Switch
                    id="toggle-preview"
                    checked={settings.preview}
                    onCheckedChange={togglePreview}
                  />
                </div>
                <div class="flex items-center justify-between gap-3 rounded-lg border px-3 py-2.5">
                  <div class="space-y-0.5">
                    <Label for="toggle-battery" class="text-sm font-medium">Battery saver</Label>
                    <p class="text-xs text-muted-foreground">Reduce capture load</p>
                  </div>
                  <Switch
                    id="toggle-battery"
                    checked={batterySaver}
                    onCheckedChange={toggleBatterySaver}
                  />
                </div>
              </div>

              {#if lowBattery}
                <Alert class="border-amber-500/40 bg-amber-500/5">
                  <CircleAlert class="size-4 text-amber-600 dark:text-amber-400" />
                  <AlertTitle class="text-sm">Battery low</AlertTitle>
                  <AlertDescription class="flex flex-wrap items-center justify-between gap-2">
                    <span>Enable battery saver to reduce drain?</span>
                    <Button
                      variant="outline"
                      size="sm"
                      onclick={() => {
                        batterySaver = true;
                        broadcaster?.setBatterySaver(true);
                      }}
                    >
                      Enable
                    </Button>
                  </AlertDescription>
                </Alert>
              {/if}
            </CardContent>
          </Card>
        </div>

        <aside class="space-y-5">
          <Card>
            <CardHeader>
              <CardTitle class="flex items-center gap-2">
                <Monitor class="size-4 text-muted-foreground" />
                OBS connection
              </CardTitle>
              <CardDescription>Add this camera as a Browser Source or MJPEG Media Source.</CardDescription>
            </CardHeader>
            <CardContent class="space-y-5">
              <div class="space-y-2">
                <Label class="text-xs text-muted-foreground">Browser Source URL</Label>
                <div class="flex items-center gap-2">
                  <code class="flex-1 truncate rounded-md border bg-muted/50 px-3 py-2 font-mono text-xs">
                    {obsUrl || '…'}
                  </code>
                  <Button variant="outline" size="sm" class="gap-1.5" onclick={() => copy(obsUrl, 'obs')}>
                    {#if copied === 'obs'}<Check class="size-3.5" />{:else}<Copy class="size-3.5" />{/if}
                    {copied === 'obs' ? 'Copied' : 'Copy'}
                  </Button>
                </div>
                <p class="text-xs leading-relaxed text-muted-foreground">
                  OBS → Add Source → <span class="font-medium text-foreground">Browser</span> → paste the URL.
                  Width/height 1280×720. Add <span class="font-mono">?mute=0</span> for audio,
                  <span class="font-mono">?fit=cover</span> to fill the frame.
                </p>
              </div>

              <Separator />

              <div class="space-y-2">
                <Label class="text-xs text-muted-foreground">MJPEG (Media Source / VLC)</Label>
                <div class="flex items-center gap-2">
                  <code class="flex-1 truncate rounded-md border bg-muted/50 px-3 py-2 font-mono text-xs">
                    {mjpegUrl || '…'}
                  </code>
                  <Button variant="outline" size="sm" class="gap-1.5" onclick={() => copy(mjpegUrl, 'mjpeg')}>
                    {#if copied === 'mjpeg'}<Check class="size-3.5" />{:else}<Copy class="size-3.5" />{/if}
                    {copied === 'mjpeg' ? 'Copied' : 'Copy'}
                  </Button>
                </div>
                <p class="text-xs leading-relaxed text-muted-foreground">
                  If WebRTC gives you trouble, use this address with Media Source or VLC Source in OBS.
                </p>
              </div>

              <Separator />

              <div class="flex items-center gap-3">
                <div class="shrink-0 rounded-lg border bg-white p-1.5">
                  <img src={qrSrc} alt="QR code for the watch link" class="size-20" />
                </div>
                <div class="space-y-1">
                  <div class="flex items-center gap-1.5 text-sm font-medium">
                    <QrCode class="size-4 text-muted-foreground" />
                    Preview on phone
                  </div>
                  <p class="text-xs leading-relaxed text-muted-foreground">
                    Scan the QR code on another device to check the stream.
                  </p>
                </div>
              </div>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle class="flex items-center gap-2">
                <Radio class="size-4 text-muted-foreground" />
                Status
              </CardTitle>
            </CardHeader>
            <CardContent class="space-y-1">
              <div class="flex items-center justify-between py-2 text-sm">
                <span class="text-muted-foreground">Connection</span>
                <span class={connState === 'online' ? 'font-medium text-emerald-600 dark:text-emerald-400' : connState === 'replaced' ? 'font-medium text-destructive' : 'font-medium'}>
                  {live ? connLabel : 'Off'}
                </span>
              </div>
              <Separator />
              <div class="flex items-center justify-between py-2 text-sm">
                <span class="text-muted-foreground">Viewers</span>
                <span class="font-medium">{viewers}</span>
              </div>
              <Separator />
              <div class="flex items-center justify-between py-2 text-sm">
                <span class="text-muted-foreground">Sent</span>
                <span class="font-medium">{formatBitrate(bitrate)}</span>
              </div>
              <Separator />
              <div class="flex items-center justify-between py-2 text-sm">
                <span class="text-muted-foreground">Camera</span>
                <span class="font-medium">{actual ? `${actual.width}×${actual.height}` : '—'}</span>
              </div>
              <Separator />
              <div class="flex items-center justify-between py-2 text-sm">
                <span class="text-muted-foreground">WebRTC peers</span>
                <span class="font-medium">{peers}</span>
              </div>
              <Separator />
              <div class="flex items-center justify-between gap-3 py-2 text-sm">
                <span class="text-muted-foreground">Path</span>
                <span class="truncate font-mono text-xs" title={obsUrl}>/c/{id}</span>
              </div>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle class="flex items-center gap-2">
                <Lightbulb class="size-4 text-muted-foreground" />
                Tips
              </CardTitle>
            </CardHeader>
            <CardContent>
              <ul class="space-y-2 text-xs leading-relaxed text-muted-foreground">
                <li class="flex gap-2">
                  <span class="mt-1.5 size-1 shrink-0 rounded-full bg-muted-foreground/60"></span>
                  Keep the phone charging and the screen on; background tabs may stop the camera.
                </li>
                <li class="flex gap-2">
                  <span class="mt-1.5 size-1 shrink-0 rounded-full bg-muted-foreground/60"></span>
                  If a second device connects to the same camera, the latest one takes over.
                </li>
                <li class="flex gap-2">
                  <span class="mt-1.5 size-1 shrink-0 rounded-full bg-muted-foreground/60"></span>
                  If latency matters, try <span class="font-mono">?mode=ws</span> instead of Browser Source.
                </li>
                <li class="flex gap-2">
                  <span class="mt-1.5 size-1 shrink-0 rounded-full bg-muted-foreground/60"></span>
                  Nothing is recorded; the image is only transmitted live.
                </li>
              </ul>
            </CardContent>
          </Card>
        </aside>
      </div>
    </div>
  {/if}
</main>
