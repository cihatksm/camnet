<script>
  import { onMount } from 'svelte';
  import {
    Activity,
    ArrowUpCircle,
    Camera as CameraIcon,
    Cast,
    Check,
    CircleAlert,
    Copy,
    Download,
    ExternalLink,
    Eye,
    Info,
    LoaderCircle,
    Monitor,
    Plus,
    QrCode,
    RefreshCw,
    Server,
    Share2,
    Shield,
    ShieldAlert,
    ShieldCheck,
    Square,
    Trash2,
    Users,
    Video,
    Wifi,
    WifiOff
  } from '@lucide/svelte';
  import { api, getToken, setToken, snapshotUrl } from '../lib/api.js';
  import { copyText, deviceLabel, formatRelative, isSecureEnough, resolutionLabel } from '../lib/util.js';
  import { navigate } from '../lib/router.svelte.js';
  import { forgetOwnedCamera, getOwnedCamera, rememberOwnedCamera } from '../lib/identity.js';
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
  import * as Dialog from '$lib/components/ui/dialog/index.js';
  import { Label } from '$lib/components/ui/label/index.js';
  import { Separator } from '$lib/components/ui/separator/index.js';
  import { Skeleton } from '$lib/components/ui/skeleton/index.js';

  const selectClass =
    'flex h-9 w-full rounded-md border border-input bg-background px-3 py-1 text-sm shadow-xs outline-none transition-[color,box-shadow] focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30';

  let cameras = $state([]);
  let info = $state(null);
  let loading = $state(true);
  let error = $state('');
  let busy = $state(false);
  let copiedId = $state('');
  let copiedKey = $state('');
  let showPair = $state(false);
  let failedThumbs = $state({});
  let ownedId = $state('');

  let virtualCamId = $state('');
  let obsConnected = $state(false);
  let virtualActive = $state(false);
  let virtualBusy = $state(false);
  let virtualError = $state('');
  let nativeVcamActive = $state(false);
  let nativeVcamBusy = $state(false);
  let nativeVcamError = $state('');
  let nativeVcamRegistered = $state(false);
  let nativeVcamDevice = $state(false);

  let updateInfo = $state(null);
  let updateChecking = $state(false);
  let trustingCert = $state(false);
  let certMessage = $state('');
  let certError = $state(false);
  let networkInfo = $state(null);
  let networkChecking = $state(false);
  let firewallStatus = $state(null);
  let firewallBusy = $state(false);
  let firewallMessage = $state('');
  let firewallError = $state(false);

  async function refreshFirewall() {
    try {
      firewallStatus = await api('/api/firewall/status');
    } catch {
      firewallStatus = null;
    }
  }

  async function changeFirewall(action) {
    if (firewallBusy) return;
    firewallBusy = true;
    firewallMessage = '';
    firewallError = false;
    try {
      await api(`/api/firewall/${action}`, { method: 'POST', body: '{}' });
      firewallMessage = action === 'add' ? 'Firewall rule is active for CamNet.' : 'Firewall rule removed.';
      await refreshFirewall();
    } catch (err) {
      firewallMessage = err.message || 'Could not change the firewall rule.';
      firewallError = true;
    } finally {
      firewallBusy = false;
    }
  }

  async function checkNetwork(force = false) {
    if (networkChecking) return;
    networkChecking = true;
    try {
      networkInfo = await api(`/api/network/check${force ? '?force=1' : ''}`);
    } catch (err) {
      networkInfo = {
        online: false,
        error: err.message || String(err)
      };
    } finally {
      networkChecking = false;
    }
  }

  async function trustCertOnPc() {
    if (trustingCert) return;
    trustingCert = true;
    certMessage = '';
    certError = false;
    try {
      const data = await api('/api/certs/trust', { method: 'POST', body: '{}' });
      certMessage = data.message || 'Certificate trusted on this computer.';
      certError = false;
    } catch (err) {
      certMessage = err.message || 'Could not trust the certificate.';
      certError = true;
    } finally {
      trustingCert = false;
    }
  }

  async function checkUpdates(force = false) {
    if (updateChecking) return;
    updateChecking = true;
    try {
      updateInfo = await api(`/api/update/check${force ? '?force=1' : ''}`);
    } catch (err) {
      updateInfo = {
        currentVersion: info?.version ?? '',
        updateAvailable: false,
        error: err.message || String(err)
      };
    } finally {
      updateChecking = false;
    }
  }

  const updateAsset = $derived.by(() => {
    const assets = updateInfo?.assets ?? [];
    if (info?.platform === 'linux') {
      return (
        assets.find((asset) => /\.tar\.gz$/i.test(asset.name || '')) ??
        assets.find((asset) => !/\.exe$/i.test(asset.name || '')) ??
        null
      );
    }
    if (info?.platform === 'windows') {
      return (
        assets.find((asset) => /CamNet-Setup.*\.exe$/i.test(asset.name || '')) ??
        assets.find((asset) => /\.exe$/i.test(asset.name || '')) ??
        assets.find((asset) => /\.zip$/i.test(asset.name || '')) ??
        null
      );
    }
    return assets.find((asset) => /\.zip$/i.test(asset.name || '')) ?? null;
  });
  const updateInstaller = $derived(
    (updateInfo?.assets ?? []).find((asset) => /CamNet-Setup.*\.exe$/i.test(asset.name || '')) ?? null
  );
  let updating = $state(false);
  let updateMessage = $state('');
  let updateActionError = $state(false);

  async function installUpdate() {
    if (updating) return;
    updating = true;
    updateMessage = 'Downloading update…';
    updateActionError = false;
    try {
      const data = await api('/api/update/install', { method: 'POST', body: '{}' });
      updateMessage = data.message || 'Installing update and restarting…';
      const previous = info?.version;
      const started = Date.now();
      const poll = async () => {
        if (Date.now() - started > 90000) {
          updating = false;
          updateActionError = true;
          updateMessage = 'Update is taking longer than expected. Check the installer window.';
          return;
        }
        try {
          const latest = await api('/api/info');
          if (latest.version && latest.version !== previous) {
            updateMessage = `Updated to v${latest.version}. Reloading…`;
            setTimeout(() => location.reload(), 900);
            return;
          }
        } catch {
          /* server restarting */
        }
        setTimeout(poll, 1500);
      };
      setTimeout(poll, 2500);
    } catch (err) {
      updating = false;
      updateActionError = true;
      updateMessage = err.message || 'Could not install the update.';
    }
  }

  const httpsHome = $derived(
    info?.httpsPort ? `https://${info.primaryIp}:${info.httpsPort}/` : ''
  );
  const pairUrl = $derived(httpsHome || `${location.protocol}//${location.host}/`);
  const qrSrc = $derived(`/api/qr.svg?text=${encodeURIComponent(pairUrl)}`);
  const cameraCount = $derived(cameras.length);
  const onlineCount = $derived(cameras.filter((c) => c.online).length);
  const ownedCamera = $derived(cameras.find((camera) => camera.id === ownedId) ?? null);

  function httpBase() {
    const ip =
      info?.primaryIp && info.primaryIp !== '127.0.0.1' ? info.primaryIp : location.hostname;
    const port = info?.httpPort ?? (location.port || 80);
    const suffix = port === 80 ? '' : `:${port}`;
    return `http://${ip}${suffix}`;
  }

  function obsUrl(id) {
    return `${httpBase()}/c/${id}`;
  }

  function shareHref(id) {
    if (isSecureEnough()) return `/share/${id}`;
    if (!info?.httpsPort) return `/share/${id}`;
    return `https://${info.primaryIp}:${info.httpsPort}/share/${id}`;
  }

  function thumbKey(camera) {
    return `${camera.id}:${camera.snapshotTs}`;
  }

  function thumbFailed(key) {
    failedThumbs = { ...failedThumbs, [key]: true };
  }

  /**
   * Keep the "this device" camera in sync with the server list.
   * Existing installs only have per-camera tokens, so the newest token we
   * still hold is adopted as this device's camera on the first run.
   */
  function reconcileOwner() {
    const owner = getOwnedCamera();
    if (owner && cameras.some((camera) => camera.id === owner.id)) {
      ownedId = owner.id;
      return;
    }
    if (owner) forgetOwnedCamera(owner.id);

    const newest = cameras
      .filter((camera) => getToken(camera.id))
      .sort((a, b) => (b.createdAt || 0) - (a.createdAt || 0))[0];
    if (newest) {
      rememberOwnedCamera({ id: newest.id, token: getToken(newest.id), name: newest.name });
      ownedId = newest.id;
    } else {
      ownedId = '';
    }
  }

  async function refresh() {
    try {
      const data = await api('/api/cameras');
      cameras = data.cameras ?? [];
      error = '';
      reconcileOwner();
      if (!virtualCamId) {
        const firstOnline = cameras.find((camera) => camera.online);
        const preferred =
          firstOnline ?? cameras.find((camera) => camera.id === ownedId) ?? cameras[0];
        if (preferred) virtualCamId = preferred.id;
      }
    } catch (err) {
      if (!loading) console.warn('failed to load camera list', err);
      error = 'Cannot reach the server.';
    }
  }

  async function refreshObs() {
    try {
      const data = await api('/api/obs/status');
      obsConnected = Boolean(data.connected);
      virtualActive = Boolean(data.active);
      if (!data.connected && data.error) virtualError = data.error;
      else if (data.connected) virtualError = '';
    } catch {
      obsConnected = false;
    }
  }

  async function refreshNativeVcam() {
    try {
      const data = await api('/api/vcam/status');
      nativeVcamActive = Boolean(data.running);
      nativeVcamRegistered = Boolean(data.registered);
      nativeVcamDevice = Boolean(data.devicePresent);
      if (!nativeVcamBusy) nativeVcamError = data.error || '';
    } catch {
      nativeVcamActive = false;
    }
  }

  async function registerNativeVcam() {
    if (nativeVcamBusy) return;
    nativeVcamBusy = true;
    nativeVcamError = '';
    try {
      await api('/api/vcam/register', { method: 'POST', body: '{}' });
      await refreshNativeVcam();
    } catch (err) {
      nativeVcamError = err.message || 'Could not register the Windows camera.';
    } finally {
      nativeVcamBusy = false;
    }
  }

  async function startNativeVirtualCamera() {
    if (nativeVcamBusy || !virtualCamId) return;
    nativeVcamBusy = true;
    nativeVcamError = '';
    try {
      await api('/api/vcam/start', {
        method: 'POST',
        body: JSON.stringify({ cameraId: virtualCamId })
      });
      await refreshNativeVcam();
    } catch (err) {
      nativeVcamError = err.message || 'Could not start native virtual camera.';
    } finally {
      nativeVcamBusy = false;
    }
  }

  async function stopNativeVirtualCamera() {
    if (nativeVcamBusy) return;
    nativeVcamBusy = true;
    nativeVcamError = '';
    try {
      await api('/api/vcam/stop', { method: 'POST', body: '{}' });
      await refreshNativeVcam();
    } catch (err) {
      nativeVcamError = err.message || 'Could not stop native virtual camera.';
    } finally {
      nativeVcamBusy = false;
    }
  }

  async function startVirtual() {
    if (virtualBusy || !virtualCamId) return;
    virtualBusy = true;
    virtualError = '';
    try {
      await api('/api/obs/virtual-camera/start', {
        method: 'POST',
        body: JSON.stringify({ cameraId: virtualCamId })
      });
      await refreshObs();
    } catch (err) {
      virtualError = err.message || 'Could not start the OBS virtual camera.';
    } finally {
      virtualBusy = false;
    }
  }

  async function stopVirtual() {
    if (virtualBusy) return;
    virtualBusy = true;
    virtualError = '';
    try {
      await api('/api/obs/virtual-camera/stop', { method: 'POST', body: '{}' });
      await refreshObs();
    } catch (err) {
      virtualError = err.message || 'Could not stop the OBS virtual camera.';
    } finally {
      virtualBusy = false;
    }
  }

  onMount(() => {
    // Phones go straight to the mobile sharing screen (the orchestrator can still
    // be forced with /?desktop=1).
    const params = new URLSearchParams(location.search);
    const isPhone =
      !params.has('desktop') &&
      (window.matchMedia('(max-width: 820px)').matches &&
        (window.matchMedia('(pointer: coarse)').matches || /Android|iPhone|iPad|Mobile/i.test(navigator.userAgent)));
    if (isPhone) {
      navigate('/mobile', { replace: true });
      return;
    }

    (async () => {
      try {
        info = await api('/api/info');
      } catch {
        /* continue without server info */
      }
      await refresh();
      await refreshObs();
      await refreshNativeVcam();
      loading = false;
      checkUpdates();
      checkNetwork();
      refreshFirewall();
    })();

    const timer = setInterval(() => {
      if (!document.hidden) refresh();
    }, 2500);

    const obsTimer = setInterval(() => {
      if (!document.hidden) refreshObs();
    }, 5000);

    const nativeVcamTimer = setInterval(() => {
      if (!document.hidden) refreshNativeVcam();
    }, 5000);

    const onVisible = () => {
      if (!document.hidden) {
        refresh();
        refreshObs();
        refreshNativeVcam();
      }
    };
    document.addEventListener('visibilitychange', onVisible);

    return () => {
      clearInterval(timer);
      clearInterval(obsTimer);
      clearInterval(nativeVcamTimer);
      document.removeEventListener('visibilitychange', onVisible);
    };
  });

  async function createCamera(force = false) {
    if (busy) return;
    error = '';

    // Reuse the camera this device already owns instead of minting a new ID
    // on every visit. "New camera" passes force = true for a second camera.
    if (!force) {
      const owner = getOwnedCamera();
      if (owner && cameras.some((camera) => camera.id === owner.id)) {
        navigate(`/share/${owner.id}?start=1`);
        return;
      }
    }

    if (!isSecureEnough()) {
      error = 'Camera sharing requires the HTTPS address.';
      return;
    }
    busy = true;
    try {
      // A 4-digit numeric ID is generated automatically — no name required.
      const data = await api('/api/cameras', {
        method: 'POST',
        body: JSON.stringify({ name: deviceLabel() })
      });
      setToken(data.camera.id, data.token);
      rememberOwnedCamera({
        id: data.camera.id,
        token: data.token,
        name: data.camera?.name ?? ''
      });
      navigate(`/share/${data.camera.id}?start=1`);
    } catch (err) {
      error = err.message || 'Could not create the camera.';
    } finally {
      busy = false;
    }
  }

  async function removeCamera(camera) {
    const token = getToken(camera.id);
    if (!token) return;
    if (!confirm(`Delete "${camera.name}"?`)) return;
    try {
      await api(`/api/cameras/${camera.id}`, {
        method: 'DELETE',
        headers: { 'x-camera-token': token }
      });
      forgetOwnedCamera(camera.id);
      await refresh();
    } catch (err) {
      error = err.message;
    }
  }

  async function copyObs(camera) {
    const ok = await copyText(obsUrl(camera.id));
    if (ok) {
      copiedId = camera.id;
      setTimeout(() => {
        if (copiedId === camera.id) copiedId = '';
      }, 1700);
    }
  }

  async function copyValue(text, key) {
    if (!text) return;
    const ok = await copyText(text);
    if (!ok) return;
    copiedKey = key;
    setTimeout(() => {
      if (copiedKey === key) copiedKey = '';
    }, 1700);
  }
</script>

<header class="app-topbar sticky top-0 z-30 border-b bg-background/85 shadow-[0_1px_0_rgba(15,23,42,0.04)] backdrop-blur supports-[backdrop-filter]:bg-background/75 dark:shadow-[0_1px_0_rgba(255,255,255,0.04)]">
  <div class="app-topbar-inner mx-auto flex h-16 max-w-6xl items-center gap-2 px-4 sm:gap-3 sm:px-6">
    <a class="flex items-center gap-3" href="/" data-link>
      <span class="flex size-9 items-center justify-center rounded-lg bg-primary text-primary-foreground shadow-sm">
        <Video class="size-5" />
      </span>
      <span class="flex flex-col leading-tight">
        <span class="text-base font-semibold tracking-tight">CamNet</span>
        <span class="flex items-center gap-1.5 text-[9px] font-medium uppercase tracking-[0.16em] text-muted-foreground">
          <span class="size-1.5 animate-pulse rounded-full bg-emerald-500"></span>
          Server running
        </span>
      </span>
    </a>
    <nav class="ml-4 hidden items-center gap-0.5 lg:flex" aria-label="Sections">
      <a class="rounded-md px-2.5 py-1.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-muted hover:text-foreground" href="#virtual-cameras">Virtual cameras</a>
      <a class="rounded-md px-2.5 py-1.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-muted hover:text-foreground" href="#cameras">Cameras</a>
      <a class="rounded-md px-2.5 py-1.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-muted hover:text-foreground" href="#network">Network</a>
    </nav>
    <div class="flex-1"></div>
    {#if info}
      <Badge variant="outline" class="hidden gap-1.5 font-mono text-xs font-normal text-muted-foreground md:inline-flex">
        <Wifi class="size-3" />
        {info.primaryIp}:{info.httpPort}
      </Badge>
    {/if}
    <a class="hidden rounded-md px-2.5 py-1.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-muted hover:text-foreground sm:inline-flex sm:items-center sm:gap-1.5" href="/mobile" data-link>
      <Video class="size-3.5" />
      Mobile
    </a>
    <ThemeToggle />
    <Button variant="outline" size="sm" class="gap-2" onclick={() => (showPair = true)}>
      <QrCode class="size-4" />
      <span class="hidden sm:inline">Connect phone</span>
    </Button>
    <Button size="sm" class="gap-2" onclick={() => createCamera()} disabled={busy}>
      {#if busy}
        <LoaderCircle class="size-4 animate-spin" />
      {:else if ownedCamera}
        <Video class="size-4" />
      {:else}
        <Plus class="size-4" />
      {/if}
      <span class="hidden sm:inline">{ownedCamera ? 'Continue sharing' : 'Share camera'}</span>
    </Button>
  </div>
</header>

<main class="mx-auto max-w-6xl space-y-8 px-4 py-8 sm:px-6 lg:py-10">
  <section class="space-y-2">
    <div class="inline-flex items-center gap-2 text-xs font-semibold uppercase tracking-[0.12em] text-primary">
      <span class="size-1.5 rounded-full bg-primary"></span>
      Workspace overview
    </div>
    <h1 class="text-2xl font-semibold tracking-tight sm:text-3xl">Camera management</h1>
    <p class="max-w-2xl text-sm leading-relaxed text-muted-foreground">
      Manage cameras on your local network and publish them to OBS, video calls and Windows applications.
    </p>
  </section>

  {#if !isSecureEnough()}
    <Alert class="border-amber-500/40 bg-amber-500/5">
      <ShieldAlert class="size-4 text-amber-600 dark:text-amber-400" />
      <AlertTitle>HTTPS is required to share a camera</AlertTitle>
      <AlertDescription>
        Browsers only allow camera access in a secure context (HTTPS or localhost). Open
        <span class="mx-1 font-mono text-xs">{httpsHome || 'https://…'}</span>
        and accept the certificate warning once.
      </AlertDescription>
    </Alert>
  {/if}

  {#if error}
    <Alert variant="destructive">
      <CircleAlert class="size-4" />
      <AlertTitle>Something went wrong</AlertTitle>
      <AlertDescription>{error}</AlertDescription>
    </Alert>
  {/if}

  {#if networkInfo && !networkInfo.online}
    <Alert class="border-amber-500/40 bg-amber-500/5">
      <WifiOff class="size-4 text-amber-600 dark:text-amber-400" />
      <AlertTitle>No internet connection</AlertTitle>
      <AlertDescription class="flex flex-wrap items-center justify-between gap-3">
        <span>
          {networkInfo.error || 'CamNet cannot reach the internet.'}
          Local streaming still works; update checks and download links are unavailable.
        </span>
        <Button variant="outline" size="sm" onclick={() => checkNetwork(true)} disabled={networkChecking}>
          {#if networkChecking}
            <LoaderCircle class="size-3.5 animate-spin" />
          {:else}
            <RefreshCw class="size-3.5" />
          {/if}
          Retry
        </Button>
      </AlertDescription>
    </Alert>
  {/if}

  {#if updateInfo?.updateAvailable}
    <Alert class="border-primary/30 bg-primary/5">
      <ArrowUpCircle class="size-4 text-primary" />
      <AlertTitle>Update v{updateInfo.latestVersion} is available</AlertTitle>
      <AlertDescription class="space-y-2">
        <div class="flex flex-wrap items-center gap-2">
          <span>You are using v{updateInfo.currentVersion}.</span>
          {#if updateInstaller && info?.platform === 'windows'}
            <Button size="sm" class="h-8 gap-1.5" onclick={installUpdate} disabled={updating}>
              {#if updating}
                <LoaderCircle class="size-3.5 animate-spin" />
              {:else}
                <Download class="size-3.5" />
              {/if}
              {updating ? 'Installing…' : 'Install update'}
            </Button>
          {/if}
          {#if updateInfo.releaseUrl}
            <a class="text-xs font-medium text-primary underline-offset-4 hover:underline" href={updateInfo.releaseUrl} target="_blank" rel="noreferrer">
              View release
            </a>
          {/if}
          {#if updateAsset?.url}
            <a class="text-xs font-medium text-primary underline-offset-4 hover:underline" href={updateAsset.url} target="_blank" rel="noreferrer">
              Direct download
            </a>
          {/if}
        </div>
        {#if updateMessage}
          <p class="text-xs {updateActionError ? 'text-destructive' : 'text-muted-foreground'}">{updateMessage}</p>
        {/if}
      </AlertDescription>
    </Alert>
  {/if}

  <section class="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
    <Card size="sm">
      <CardContent class="flex-row items-center justify-between gap-3">
        <div class="space-y-1">
          <div class="text-xs font-medium text-muted-foreground">Registered cameras</div>
          <div class="text-2xl font-semibold tracking-tight">{loading ? '—' : cameraCount}</div>
          <div class="text-[11px] text-muted-foreground">Device paths assigned</div>
        </div>
        <div class="flex size-9 items-center justify-center rounded-lg bg-muted text-muted-foreground">
          <CameraIcon class="size-4" />
        </div>
      </CardContent>
    </Card>
    <Card size="sm">
      <CardContent class="flex-row items-center justify-between gap-3">
        <div class="space-y-1">
          <div class="text-xs font-medium text-muted-foreground">Online now</div>
          <div class="text-2xl font-semibold tracking-tight">{loading ? '—' : onlineCount}</div>
          <div class="text-[11px] text-muted-foreground">Ready for viewers</div>
        </div>
        <div class="flex size-9 items-center justify-center rounded-lg bg-emerald-500/10 text-emerald-600 dark:text-emerald-400">
          <Activity class="size-4" />
        </div>
      </CardContent>
    </Card>
    <Card size="sm">
      <CardContent class="flex-row items-center justify-between gap-3">
        <div class="min-w-0 space-y-1">
          <div class="text-xs font-medium text-muted-foreground">HTTP port</div>
          <div class="text-2xl font-semibold tracking-tight">{info?.httpPort ?? '—'}</div>
          <div class="truncate text-[11px] text-muted-foreground">OBS Browser Source &amp; MJPEG</div>
        </div>
        <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground">
          <Server class="size-4" />
        </div>
      </CardContent>
    </Card>
    <Card size="sm">
      <CardContent class="flex-row items-center justify-between gap-3">
        <div class="space-y-1">
          <div class="text-xs font-medium text-muted-foreground">Application</div>
          <div class="text-2xl font-semibold tracking-tight">v{info?.version ?? '—'}</div>
          <div class="text-[11px] text-muted-foreground">
            {#if updateInfo?.error}
              Update check unavailable
            {:else if updateInfo?.updateAvailable}
              Update v{updateInfo.latestVersion} available
            {:else if updateInfo}
              Up to date
            {:else}
              Checking for updates…
            {/if}
          </div>
        </div>
        <div class="flex size-9 items-center justify-center rounded-lg bg-muted text-muted-foreground">
          <ArrowUpCircle class="size-4" />
        </div>
      </CardContent>
    </Card>
  </section>

  <section id="virtual-cameras" class="scroll-mt-24 space-y-4">
    <div class="space-y-1">
      <h2 class="text-lg font-semibold tracking-tight">Virtual camera outputs</h2>
      <p class="text-sm text-muted-foreground">
        Publish a CamNet camera as a webcam for OBS, Zoom, Teams, Discord and Windows applications.
      </p>
    </div>
    <div class="grid gap-4 lg:grid-cols-2">
      <Card>
        <CardHeader class="flex flex-row items-start justify-between gap-3 space-y-0">
          <div class="flex items-start gap-3">
            <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground">
              <Cast class="size-4" />
            </div>
            <div class="space-y-1">
              <CardTitle>OBS Virtual Camera</CardTitle>
              <CardDescription>Drive OBS Virtual Camera through OBS WebSocket.</CardDescription>
            </div>
          </div>
          <Badge
            variant={obsConnected ? 'default' : 'secondary'}
            class={obsConnected ? 'bg-emerald-600 text-white hover:bg-emerald-600' : ''}
          >
            {obsConnected ? (virtualActive ? 'Live' : 'Connected') : 'Not connected'}
          </Badge>
        </CardHeader>
        <CardContent class="space-y-4">
          <div class="space-y-2">
            <Label for="virtual-cam">Camera source</Label>
            <select id="virtual-cam" class={selectClass} bind:value={virtualCamId}>
              <option value="">Select a camera…</option>
              {#each cameras as camera (camera.id)}
                <option value={camera.id}>
                  {camera.name} · /c/{camera.id}{camera.online ? '' : ' (offline)'}
                </option>
              {/each}
            </select>
          </div>
          <div class="flex items-start gap-2 rounded-lg border bg-muted/40 px-3 py-2.5 text-xs text-muted-foreground">
            <span
              class="mt-1 size-2 shrink-0 rounded-full {obsConnected ? 'bg-emerald-500' : 'bg-muted-foreground/50'}"
            ></span>
            <span>
              {#if obsConnected}
                OBS connected{virtualActive ? ' · Virtual camera is live' : ''}
              {:else}
                OBS not connected — open OBS with the WebSocket server enabled.
              {/if}
            </span>
          </div>
          {#if virtualError}
            <div class="rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 text-xs text-destructive">
              {virtualError}
            </div>
          {/if}
          <p class="text-xs leading-relaxed text-muted-foreground">
            Starts OBS's Virtual Camera and adds a Browser Source for the selected camera. Then choose
            <span class="font-medium text-foreground">OBS Virtual Camera</span> in your video app.
          </p>
        </CardContent>
        <CardFooter class="gap-2">
          {#if virtualActive}
            <Button variant="destructive" onclick={stopVirtual} disabled={virtualBusy}>
              {#if virtualBusy}
                <LoaderCircle class="size-4 animate-spin" />
              {:else}
                <Square class="size-4" />
              {/if}
              {virtualBusy ? 'Stopping…' : 'Stop virtual camera'}
            </Button>
          {:else}
            <Button onclick={startVirtual} disabled={virtualBusy || !virtualCamId}>
              <LoaderCircle class="size-4 {virtualBusy ? 'animate-spin' : 'hidden'}" />
              {#if !virtualBusy}<Video class="size-4" />{/if}
              {virtualBusy ? 'Starting…' : 'Start virtual camera'}
            </Button>
          {/if}
        </CardFooter>
      </Card>

      {#if info?.platform === 'windows' || !info}
      <Card>
        <CardHeader class="flex flex-row items-start justify-between gap-3 space-y-0">
          <div class="flex items-start gap-3">
            <div class="flex size-9 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground">
              <Monitor class="size-4" />
            </div>
            <div class="space-y-1">
              <CardTitle>Windows Camera</CardTitle>
              <CardDescription>System-wide virtual camera using Windows Media Foundation — no OBS.</CardDescription>
            </div>
          </div>
          <Badge
            variant={nativeVcamActive ? 'default' : 'secondary'}
            class={nativeVcamActive ? 'bg-emerald-600 text-white hover:bg-emerald-600' : ''}
          >
            {nativeVcamActive ? 'Live' : nativeVcamRegistered ? 'Ready' : 'Not registered'}
          </Badge>
        </CardHeader>
        <CardContent class="space-y-4">
          <div class="space-y-2">
            <Label for="native-virtual-cam">Camera source</Label>
            <select id="native-virtual-cam" class={selectClass} bind:value={virtualCamId}>
              <option value="">Select a camera…</option>
              {#each cameras as camera (camera.id)}
                <option value={camera.id}>
                  {camera.name} · /c/{camera.id}{camera.online ? '' : ' (offline)'}
                </option>
              {/each}
            </select>
          </div>
          <div class="flex items-start gap-2 rounded-lg border bg-muted/40 px-3 py-2.5 text-xs text-muted-foreground">
            <span
              class="mt-1 size-2 shrink-0 rounded-full {nativeVcamActive
                ? 'bg-emerald-500'
                : nativeVcamRegistered
                  ? 'bg-primary'
                  : 'bg-muted-foreground/50'}"
            ></span>
            <span>
              {#if nativeVcamActive}
                {nativeVcamDevice
                  ? 'CamNet Virtual Camera is live in Windows'
                  : 'Driver is running — waiting for Windows to list the camera…'}
              {:else if !nativeVcamRegistered}
                Not registered with Windows yet.
              {:else}
                Ready — select a camera and press Start.
              {/if}
            </span>
          </div>
          {#if nativeVcamError}
            <div class="rounded-md border border-destructive/30 bg-destructive/5 px-3 py-2 text-xs text-destructive">
              {nativeVcamError}
            </div>
          {/if}
          <p class="text-xs leading-relaxed text-muted-foreground">
            Windows apps see <span class="font-medium text-foreground">CamNet Virtual Camera</span> in
            Settings → Bluetooth &amp; devices → Cameras. Registration may ask for administrator permission once.
          </p>
        </CardContent>
        <CardFooter class="flex flex-wrap gap-2">
          {#if !nativeVcamRegistered}
            <Button variant="outline" onclick={registerNativeVcam} disabled={nativeVcamBusy}>
              {nativeVcamBusy ? 'Registering…' : 'Register with Windows'}
            </Button>
          {/if}
          {#if nativeVcamActive}
            <Button variant="destructive" onclick={stopNativeVirtualCamera} disabled={nativeVcamBusy}>
              <Square class="size-4" />
              {nativeVcamBusy ? 'Stopping…' : 'Stop Windows camera'}
            </Button>
          {:else}
            <Button onclick={startNativeVirtualCamera} disabled={nativeVcamBusy || !virtualCamId}>
              {#if nativeVcamBusy}
                <LoaderCircle class="size-4 animate-spin" />
              {:else}
                <Video class="size-4" />
              {/if}
              {nativeVcamBusy ? 'Starting…' : 'Start Windows camera'}
            </Button>
          {/if}
        </CardFooter>
      </Card>
      {/if}
    </div>
  </section>

  <section id="cameras" class="scroll-mt-24 space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <div class="space-y-1">
        <h2 class="text-lg font-semibold tracking-tight">Cameras</h2>
        <p class="text-sm text-muted-foreground">
          {onlineCount} online · {cameraCount} registered
        </p>
      </div>
      {#if ownedCamera}
        <Button variant="outline" size="sm" class="gap-2" onclick={() => createCamera(true)} title="Create an additional camera">
          <Plus class="size-4" />
          New camera
        </Button>
      {/if}
    </div>

    {#if loading}
      <div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {#each Array(3) as _}
          <Card class="gap-0 overflow-hidden py-0">
            <Skeleton class="aspect-video w-full rounded-none" />
            <div class="space-y-3 p-4">
              <div class="flex items-center justify-between gap-2">
                <Skeleton class="h-4 w-32" />
                <Skeleton class="h-5 w-16" />
              </div>
              <Skeleton class="h-3 w-24" />
              <div class="flex gap-2">
                <Skeleton class="h-8 w-24" />
                <Skeleton class="h-8 w-20" />
              </div>
            </div>
          </Card>
        {/each}
      </div>
    {:else if cameras.length === 0}
      <Card>
        <CardContent class="flex flex-col items-center gap-3 px-6 py-14 text-center">
          <div class="flex size-14 items-center justify-center rounded-xl border bg-muted/50 text-muted-foreground">
            <CameraIcon class="size-7" />
          </div>
          <div class="space-y-1">
            <h3 class="text-base font-semibold">No cameras yet</h3>
            <p class="mx-auto max-w-md text-sm text-muted-foreground">
              Create your first camera on this computer or on a phone connected to the same network.
              As soon as streaming starts, the OBS link is ready.
            </p>
          </div>
          <div class="mt-2 flex flex-wrap justify-center gap-2">
            <Button class="gap-2" onclick={() => createCamera()}>
              <Plus class="size-4" />
              Create camera
            </Button>
            <Button variant="outline" class="gap-2" onclick={() => (showPair = true)}>
              <QrCode class="size-4" />
              Connect phone
            </Button>
          </div>
        </CardContent>
      </Card>
    {:else}
      <div class="grid gap-4 sm:grid-cols-2 lg:grid-cols-3">
        {#each cameras as camera (camera.id)}
          <Card class="gap-0 overflow-hidden py-0 transition-shadow hover:shadow-md">
            <div class="relative aspect-video overflow-hidden border-b bg-muted/50">
              {#if camera.snapshotTs && !failedThumbs[thumbKey(camera)]}
                <img
                  class="size-full object-cover"
                  src={snapshotUrl(camera.id, camera.snapshotTs)}
                  alt={`${camera.name} preview`}
                  loading="lazy"
                  onerror={() => thumbFailed(thumbKey(camera))}
                />
              {:else}
                <div class="flex size-full flex-col items-center justify-center gap-2 text-muted-foreground">
                  <Video class="size-8 opacity-50" />
                  <span class="text-xs">{camera.online ? 'Preparing video…' : 'No stream yet'}</span>
                </div>
              {/if}

              <div class="absolute left-2.5 top-2.5 flex flex-wrap gap-1.5">
                {#if camera.online}
                  <Badge class="bg-emerald-600 text-white hover:bg-emerald-600">
                    <span class="size-1.5 animate-pulse rounded-full bg-white"></span>
                    Live
                  </Badge>
                {:else}
                  <Badge variant="secondary">Offline</Badge>
                {/if}
                {#if camera.id === ownedId}
                  <Badge variant="outline" class="bg-background/80 backdrop-blur">This device</Badge>
                {/if}
                {#if camera.online && camera.viewers > 0}
                  <Badge variant="outline" class="gap-1 bg-background/80 backdrop-blur">
                    <Users class="size-3" />
                    {camera.viewers}
                  </Badge>
                {/if}
              </div>

              {#if camera.status?.width}
                <div class="absolute bottom-2.5 right-2.5 rounded-md bg-background/85 px-2 py-1 font-mono text-[11px] text-muted-foreground backdrop-blur">
                  {resolutionLabel(camera.status)} · {camera.status.fps} fps
                </div>
              {/if}
            </div>

            <div class="space-y-3 p-4">
              <div class="flex items-start justify-between gap-2">
                <div class="min-w-0 space-y-1">
                  <h3 class="truncate text-sm font-semibold" title={camera.name}>{camera.name}</h3>
                  <p class="text-xs text-muted-foreground">
                    {#if camera.online}
                      <span class="font-medium text-emerald-600 dark:text-emerald-400">Live</span>
                    {:else}
                      {camera.lastSeen ? `Last seen ${formatRelative(camera.lastSeen)}` : 'Never connected'}
                    {/if}
                  </p>
                </div>
                <Badge variant="outline" class="shrink-0 font-mono text-[11px] font-normal text-muted-foreground">
                  /c/{camera.id}
                </Badge>
              </div>

              <Separator />

              <div class="flex flex-wrap items-center gap-1.5">
                <Button variant="outline" size="sm" class="gap-1.5" onclick={() => copyObs(camera)}>
                  {#if copiedId === camera.id}
                    <Check class="size-3.5 text-emerald-600" />
                    Copied
                  {:else}
                    <Copy class="size-3.5" />
                    OBS link
                  {/if}
                </Button>
                <Button variant="ghost" size="sm" class="gap-1.5" href={`/c/${camera.id}`} target="_blank" rel="noreferrer">
                  <Eye class="size-3.5" />
                  Watch
                </Button>
                {#if getToken(camera.id)}
                  <Button variant="ghost" size="sm" class="gap-1.5" href={shareHref(camera.id)} data-link>
                    <Share2 class="size-3.5" />
                    Share
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    class="ml-auto text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                    onclick={() => removeCamera(camera)}
                    title="Delete camera"
                  >
                    <Trash2 class="size-4" />
                  </Button>
                {/if}
              </div>
            </div>
          </Card>
        {/each}
      </div>
    {/if}
  </section>

  <section id="network" class="scroll-mt-24 grid gap-4 lg:grid-cols-5">
    <Card class="lg:col-span-3">
      <CardHeader>
        <CardTitle>Network access</CardTitle>
        <CardDescription>Addresses for browsers on this computer and devices on your local network.</CardDescription>
      </CardHeader>
      <CardContent class="space-y-4">
        <div class="space-y-1.5">
          <Label class="text-xs text-muted-foreground">This computer</Label>
          <div class="flex items-center gap-2">
            <code class="flex-1 truncate rounded-md border bg-muted/50 px-3 py-2 font-mono text-xs">
              {info ? `http://localhost:${info.httpPort}` : '—'}
            </code>
            <Button
              variant="outline"
              size="sm"
              class="gap-1.5"
              onclick={() => copyValue(info ? `http://localhost:${info.httpPort}` : '', 'local')}
            >
              {#if copiedKey === 'local'}<Check class="size-3.5" />{:else}<Copy class="size-3.5" />{/if}
              Copy
            </Button>
          </div>
        </div>
        <div class="space-y-1.5">
          <Label class="text-xs text-muted-foreground">Devices on your LAN</Label>
          <div class="flex items-center gap-2">
            <code class="flex-1 truncate rounded-md border bg-muted/50 px-3 py-2 font-mono text-xs">
              {httpBase()}
            </code>
            <Button variant="outline" size="sm" class="gap-1.5" onclick={() => copyValue(httpBase(), 'http')}>
              {#if copiedKey === 'http'}<Check class="size-3.5" />{:else}<Copy class="size-3.5" />{/if}
              Copy
            </Button>
          </div>
        </div>
        <div class="space-y-1.5">
          <Label class="text-xs text-muted-foreground">Camera sharing (HTTPS)</Label>
          <div class="flex items-center gap-2">
            <code class="flex-1 truncate rounded-md border bg-muted/50 px-3 py-2 font-mono text-xs">
              {httpsHome || 'disabled'}
            </code>
            <Button
              variant="outline"
              size="sm"
              class="gap-1.5"
              disabled={!httpsHome}
              onclick={() => copyValue(httpsHome, 'https')}
            >
              {#if copiedKey === 'https'}<Check class="size-3.5" />{:else}<Copy class="size-3.5" />{/if}
              Copy
            </Button>
          </div>
        </div>
        <Separator />
        <div class="space-y-2">
          <Label class="text-xs text-muted-foreground">HTTPS certificate</Label>
          <p class="text-xs leading-relaxed text-muted-foreground">
            CamNet creates a local certificate authority once. Trust it on this computer or install it
            on a phone to remove the browser warning and avoid repeated certificate prompts.
          </p>
          <div class="flex flex-wrap gap-2">
            <Button variant="outline" size="sm" class="gap-1.5" onclick={trustCertOnPc} disabled={trustingCert}>
              {#if trustingCert}
                <LoaderCircle class="size-4 animate-spin" />
              {:else}
                <ShieldCheck class="size-4" />
              {/if}
              Trust on this PC
            </Button>
            <Button variant="outline" size="sm" class="gap-1.5" href="/api/certs/ca.crt" download="camnet-ca.crt">
              <Download class="size-4" />
              Download CA certificate
            </Button>
          </div>
          {#if certMessage}
            <p class="text-xs {certError ? 'text-destructive' : 'text-emerald-600 dark:text-emerald-400'}">
              {certMessage}
            </p>
          {/if}
        </div>
        {#if firewallStatus?.supported !== false && info?.platform === 'windows'}
          <Separator />
          <div class="space-y-2">
            <Label class="text-xs text-muted-foreground">Windows Firewall</Label>
            <div class="flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted/30 px-3 py-2">
              <div class="flex items-center gap-2 text-xs">
                <span
                  class="size-2 rounded-full {firewallStatus?.exists && firewallStatus?.enabled
                    ? 'bg-emerald-500'
                    : 'bg-amber-500'}"
                ></span>
                <span>
                  {#if firewallStatus?.exists && firewallStatus?.enabled}
                    CamNet rule is active on all profiles
                  {:else if firewallStatus?.exists}
                    CamNet rule exists but is disabled
                  {:else}
                    CamNet rule is missing — phones may not connect
                  {/if}
                </span>
              </div>
              <div class="flex gap-1.5">
                <Button
                  variant="outline"
                  size="sm"
                  class="gap-1.5"
                  onclick={() => changeFirewall('add')}
                  disabled={firewallBusy}
                >
                  {#if firewallBusy}
                    <LoaderCircle class="size-3.5 animate-spin" />
                  {:else}
                    <Shield class="size-3.5" />
                  {/if}
                  Allow / repair
                </Button>
                {#if firewallStatus?.exists}
                  <Button variant="ghost" size="sm" onclick={() => changeFirewall('remove')} disabled={firewallBusy}>
                    Remove
                  </Button>
                {/if}
              </div>
            </div>
            <p class="text-xs text-muted-foreground">
              Allows TCP {info?.httpPort ?? 3000}{info?.httpsPort && info.httpsPort !== info.httpPort ? ` and ${info.httpsPort}` : ''} on
              all network profiles. Windows asks for administrator permission only for this change.
            </p>
            {#if firewallMessage}
              <p class="text-xs {firewallError ? 'text-destructive' : 'text-emerald-600 dark:text-emerald-400'}">
                {firewallMessage}
              </p>
            {/if}
          </div>
        {/if}
      </CardContent>
    </Card>

    <Card class="lg:col-span-2">
      <CardHeader>
        <CardTitle>Quick start</CardTitle>
        <CardDescription>Three steps from a phone to an OBS source.</CardDescription>
      </CardHeader>
      <CardContent class="space-y-4">
        <div class="flex gap-3">
          <span class="flex size-6 shrink-0 items-center justify-center rounded-full bg-primary/10 text-xs font-semibold text-primary">1</span>
          <div class="space-y-0.5">
            <div class="text-sm font-medium">Connect your phone</div>
            <p class="text-xs leading-relaxed text-muted-foreground">
              Scan the QR code or open the LAN address and accept the certificate warning once.
            </p>
          </div>
        </div>
        <div class="flex gap-3">
          <span class="flex size-6 shrink-0 items-center justify-center rounded-full bg-primary/10 text-xs font-semibold text-primary">2</span>
          <div class="space-y-0.5">
            <div class="text-sm font-medium">Start streaming</div>
            <p class="text-xs leading-relaxed text-muted-foreground">
              Allow camera access. Each device gets its own stable path automatically.
            </p>
          </div>
        </div>
        <div class="flex gap-3">
          <span class="flex size-6 shrink-0 items-center justify-center rounded-full bg-primary/10 text-xs font-semibold text-primary">3</span>
          <div class="space-y-0.5">
            <div class="text-sm font-medium">Add to OBS</div>
            <p class="text-xs leading-relaxed text-muted-foreground">
              Browser Source → paste the <span class="font-mono">/c/&lt;id&gt;</span> path as the URL.
            </p>
          </div>
        </div>
        <Button variant="outline" size="sm" class="w-full gap-2" onclick={() => (showPair = true)}>
          <QrCode class="size-4" />
          Show connection QR code
        </Button>
      </CardContent>
    </Card>
  </section>

  <footer class="flex flex-wrap items-center gap-x-4 gap-y-3 border-t pt-6 text-xs text-muted-foreground">
    <span class="font-medium text-foreground">CamNet v{info?.version ?? '1.0.0'}</span>
    <span class="hidden sm:inline">Video never leaves your devices; it only travels over your local network.</span>
    <span class="flex-1"></span>
    <Button variant="ghost" size="sm" class="gap-2 text-xs text-muted-foreground" onclick={() => checkUpdates(true)} disabled={updateChecking}>
      {#if updateChecking}
        <LoaderCircle class="size-3.5 animate-spin" />
        Checking…
      {:else}
        <RefreshCw class="size-3.5" />
        Check for updates
      {/if}
    </Button>
    {#if updateInfo && !updateChecking}
      {#if updateInfo.error}
        <span>Update check failed</span>
      {:else if updateInfo.updateAvailable}
        <Badge variant="secondary" class="text-primary">v{updateInfo.latestVersion} available</Badge>
      {:else}
        <Badge variant="outline" class="font-normal text-muted-foreground">Up to date</Badge>
      {/if}
    {/if}
    <a class="inline-flex items-center gap-1 underline-offset-4 hover:text-foreground hover:underline" href="/api/cameras" target="_blank" rel="noreferrer">
      API
      <ExternalLink class="size-3" />
    </a>
  </footer>
</main>

<Dialog.Root bind:open={showPair}>
  <Dialog.Content class="sm:max-w-md">
    <Dialog.Header>
      <Dialog.Title>Connect a phone</Dialog.Title>
      <Dialog.Description>
        Scan this QR code with your phone camera to share it. On the certificate warning, choose
        <span class="font-medium text-foreground">Advanced → Proceed</span>, or install the
        <a class="font-medium text-primary underline-offset-4 hover:underline" href="/api/certs/ca.crt" download="camnet-ca.crt">
          CamNet CA certificate
        </a> to remove the warning permanently.
      </Dialog.Description>
    </Dialog.Header>
    <div class="flex flex-col items-center gap-4 py-2">
      <div class="rounded-xl border bg-white p-3 shadow-sm">
        <img src={qrSrc} alt="QR code for the connection" class="size-52" />
      </div>
      <div class="flex w-full items-center gap-2 rounded-md border bg-muted/40 px-3 py-2">
        <code class="flex-1 truncate font-mono text-xs">{pairUrl}</code>
        <Button variant="outline" size="sm" onclick={() => copyValue(pairUrl, 'pair')}>
          {copiedKey === 'pair' ? 'Copied' : 'Copy'}
        </Button>
      </div>
    </div>
    <Dialog.Footer>
      <Button variant="outline" onclick={() => (showPair = false)}>Close</Button>
    </Dialog.Footer>
  </Dialog.Content>
</Dialog.Root>

