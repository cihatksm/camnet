<script>
  import { onMount } from 'svelte';
  import {
    Activity,
    ArrowRight,
    Camera,
    Check,
    CircleAlert,
    Copy,
    Download,
    Eye,
    LoaderCircle,
    QrCode,
    RefreshCw,
    Share2,
    ShieldAlert,
    Smartphone,
    Users,
    Video,
    Wifi,
    WifiOff
  } from '@lucide/svelte';
  import { api, getToken, setToken, snapshotUrl } from '../lib/api.js';
  import { copyText, deviceLabel, formatRelative, isSecureEnough } from '../lib/util.js';
  import { navigate } from '../lib/router.svelte.js';
  import { forgetOwnedCamera, getOwnedCamera, rememberOwnedCamera } from '../lib/identity.js';
  import ThemeToggle from '../lib/ThemeToggle.svelte';
  import { Alert, AlertDescription, AlertTitle } from '$lib/components/ui/alert/index.js';
  import { Badge } from '$lib/components/ui/badge/index.js';
  import { Button } from '$lib/components/ui/button/index.js';
  import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '$lib/components/ui/card/index.js';
  import { Skeleton } from '$lib/components/ui/skeleton/index.js';

  let info = $state(null);
  let cameras = $state([]);
  let loading = $state(true);
  let busy = $state(false);
  let error = $state('');
  let ownedId = $state('');
  let networkInfo = $state(null);
  let networkChecking = $state(false);
  let copiedId = $state('');
  let installPrompt = $state(null);
  let failedThumbs = $state({});

  const httpsHome = $derived(
    info?.httpsPort ? `https://${info.primaryIp}:${info.httpsPort}/mobile` : ''
  );
  const secure = $derived(typeof window === 'undefined' ? true : isSecureEnough());
  const onlineCount = $derived(cameras.filter((camera) => camera.online).length);
  const ownedCamera = $derived(cameras.find((camera) => camera.id === ownedId) ?? null);

  function thumbKey(camera) {
    return `${camera.id}:${camera.snapshotTs}`;
  }

  function reconcileOwner() {
    const owner = getOwnedCamera();
    if (owner && cameras.some((camera) => camera.id === owner.id) && getToken(owner.id)) {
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
      reconcileOwner();
      error = '';
    } catch (err) {
      error = 'Cannot reach the CamNet server.';
    }
  }

  async function checkNetwork(force = false) {
    if (networkChecking) return;
    networkChecking = true;
    try {
      networkInfo = await api(`/api/network/check${force ? '?force=1' : ''}`);
    } catch (err) {
      networkInfo = { online: false, error: err.message || String(err) };
    } finally {
      networkChecking = false;
    }
  }

  function urlForDevice(id) {
    const base = secure && info?.httpsPort
      ? `https://${info.primaryIp}:${info.httpsPort}`
      : `${location.protocol}//${location.host}`;
    return `${base}/share/${id}`;
  }

  async function shareCamera() {
    if (busy) return;
    error = '';
    if (!secure) {
      error = 'Camera sharing requires the HTTPS address. Open the secure address first.';
      return;
    }
    if (ownedId && getToken(ownedId)) {
      navigate(`/share/${ownedId}?start=1`);
      return;
    }
    busy = true;
    try {
      const data = await api('/api/cameras', {
        method: 'POST',
        body: JSON.stringify({ name: deviceLabel() })
      });
      setToken(data.camera.id, data.token);
      rememberOwnedCamera({ id: data.camera.id, token: data.token, name: data.camera?.name ?? '' });
      navigate(`/share/${data.camera.id}?start=1`);
    } catch (err) {
      error = err.message || 'Could not create the camera.';
    } finally {
      busy = false;
    }
  }

  async function copyWatchUrl(camera) {
    if (!info) return;
    const url = `http://${info.primaryIp}:${info.httpPort}/c/${camera.id}`;
    const ok = await copyText(url);
    if (ok) {
      copiedId = camera.id;
      setTimeout(() => {
        if (copiedId === camera.id) copiedId = '';
      }, 1600);
    }
  }

  async function installApp() {
    if (!installPrompt) return;
    installPrompt.prompt();
    try {
      await installPrompt.userChoice;
    } catch {
      /* ignore */
    }
    installPrompt = null;
  }

  onMount(() => {
    const onInstallPrompt = (event) => {
      event.preventDefault();
      installPrompt = event;
    };
    window.addEventListener('beforeinstallprompt', onInstallPrompt);

    (async () => {
      try {
        info = await api('/api/info');
      } catch {
        /* continue */
      }
      await refresh();
      loading = false;
      checkNetwork();
    })();

    const timer = setInterval(() => {
      if (!document.hidden) refresh();
    }, 3000);
    const onVisible = () => {
      if (!document.hidden) refresh();
    };
    document.addEventListener('visibilitychange', onVisible);

    return () => {
      clearInterval(timer);
      window.removeEventListener('beforeinstallprompt', onInstallPrompt);
      document.removeEventListener('visibilitychange', onVisible);
    };
  });
</script>

<div class="min-h-screen bg-background">
  <header class="app-topbar sticky top-0 z-30 border-b bg-background/90 backdrop-blur">
    <div class="app-topbar-inner mx-auto flex h-14 max-w-md items-center gap-2 px-4">
      <a class="flex items-center gap-2.5" href="/mobile" data-link>
        <span class="flex size-8 items-center justify-center rounded-lg bg-primary text-primary-foreground shadow-sm">
          <Video class="size-4" />
        </span>
        <span class="flex flex-col leading-tight">
          <span class="text-sm font-semibold tracking-tight">CamNet</span>
          <span class="text-[9px] font-medium uppercase tracking-[0.16em] text-muted-foreground">Mobile camera</span>
        </span>
      </a>
      <div class="flex-1"></div>
      {#if info}
        <Badge variant="outline" class="gap-1 px-2 font-mono text-[10px] font-normal text-muted-foreground">
          <Wifi class="size-2.5" />
          {info.primaryIp}
        </Badge>
      {/if}
      {#if installPrompt}
        <Button variant="outline" size="icon" class="size-8" onclick={installApp} title="Install app">
          <Download class="size-4" />
        </Button>
      {/if}
      <ThemeToggle />
    </div>
  </header>

  <main class="mx-auto max-w-md space-y-4 px-4 py-5 pb-10">
    {#if !secure}
      <Alert class="border-amber-500/40 bg-amber-500/5">
        <ShieldAlert class="size-4 text-amber-600 dark:text-amber-400" />
        <AlertTitle>HTTPS required</AlertTitle>
        <AlertDescription class="space-y-2">
          <span>Camera sharing only works over HTTPS. Open the secure address once.</span>
          {#if httpsHome}
            <Button variant="outline" size="sm" href={httpsHome}>Open HTTPS address</Button>
          {/if}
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
        <AlertDescription class="flex flex-wrap items-center justify-between gap-2">
          <span>{networkInfo.error || 'CamNet cannot reach the internet.'} Local streaming still works.</span>
          <Button variant="outline" size="sm" onclick={() => checkNetwork(true)} disabled={networkChecking}>
            {networkChecking ? 'Checking…' : 'Retry'}
          </Button>
        </AlertDescription>
      </Alert>
    {/if}

    <Card class="overflow-hidden border-primary/20 bg-gradient-to-br from-primary/10 via-card to-card">
      <CardHeader>
        <div class="flex items-start justify-between gap-3">
          <div class="flex items-start gap-3">
            <div class="flex size-11 shrink-0 items-center justify-center rounded-xl bg-primary text-primary-foreground shadow-sm">
              <Camera class="size-5" />
            </div>
            <div class="space-y-1">
              <CardTitle class="text-base">Share this device's camera</CardTitle>
              <CardDescription class="text-xs leading-relaxed">
                Go live on your local network with one tap. No account, no cloud, nothing recorded.
              </CardDescription>
            </div>
          </div>
        </div>
      </CardHeader>
      <CardContent class="space-y-3">
        {#if ownedCamera}
          <div class="flex items-center justify-between gap-2 rounded-lg border bg-background/70 px-3 py-2.5">
            <div class="min-w-0 space-y-0.5">
              <div class="truncate text-sm font-medium">{ownedCamera.name}</div>
              <div class="font-mono text-[11px] text-muted-foreground">/c/{ownedCamera.id}</div>
            </div>
            <Badge variant={ownedCamera.online ? 'default' : 'secondary'} class={ownedCamera.online ? 'bg-emerald-600 text-white' : ''}>
              {ownedCamera.online ? 'Live' : 'Ready'}
            </Badge>
          </div>
        {/if}
        <Button class="h-12 w-full gap-2 text-sm font-semibold shadow-sm" onclick={shareCamera} disabled={busy || loading}>
          {#if busy}
            <LoaderCircle class="size-4 animate-spin" />
            Preparing camera…
          {:else}
            <Video class="size-4" />
            {ownedCamera ? (ownedCamera.online ? 'Open live camera' : 'Start sharing') : 'Share my camera'}
          {/if}
        </Button>
        <p class="text-center text-[11px] leading-relaxed text-muted-foreground">
          Your browser will ask for camera permission. Keep this app open while sharing.
        </p>
      </CardContent>
    </Card>

    <section class="space-y-2.5">
      <div class="flex items-center justify-between gap-2 px-1">
        <div class="flex items-center gap-2">
          <h2 class="text-sm font-semibold tracking-tight">Cameras on this network</h2>
          <Badge variant="secondary" class="h-5 px-1.5 text-[10px]">
            {onlineCount}/{cameras.length}
          </Badge>
        </div>
        <Button variant="ghost" size="sm" class="h-7 gap-1.5 px-2 text-xs" onclick={refresh}>
          <RefreshCw class="size-3.5" />
          Refresh
        </Button>
      </div>

      {#if loading}
        <div class="space-y-2.5">
          {#each Array(2) as _}
            <Card class="gap-0 py-0">
              <CardContent class="flex-row items-center gap-3 p-3">
                <Skeleton class="h-14 w-24 rounded-md" />
                <div class="flex-1 space-y-2">
                  <Skeleton class="h-4 w-32" />
                  <Skeleton class="h-3 w-20" />
                </div>
              </CardContent>
            </Card>
          {/each}
        </div>
      {:else if cameras.length === 0}
        <Card>
          <CardContent class="items-center gap-2 px-4 py-7 text-center">
            <div class="flex size-11 items-center justify-center rounded-xl bg-muted text-muted-foreground">
              <Video class="size-5" />
            </div>
            <div class="space-y-0.5">
              <div class="text-sm font-medium">No cameras yet</div>
              <p class="text-xs text-muted-foreground">Be the first device to share its camera on this network.</p>
            </div>
          </CardContent>
        </Card>
      {:else}
        <div class="space-y-2.5">
          {#each cameras as camera (camera.id)}
            <Card class="gap-0 py-0">
              <CardContent class="flex-row items-center gap-3 p-3">
                <div class="relative h-14 w-24 shrink-0 overflow-hidden rounded-md border bg-muted/50">
                  {#if camera.snapshotTs && !failedThumbs[thumbKey(camera)]}
                    <img
                      class="size-full object-cover"
                      src={snapshotUrl(camera.id, camera.snapshotTs)}
                      alt={`${camera.name} preview`}
                      loading="lazy"
                      onerror={() => (failedThumbs = { ...failedThumbs, [thumbKey(camera)]: true })}
                    />
                  {:else}
                    <div class="flex size-full items-center justify-center text-muted-foreground">
                      <Video class="size-5 opacity-50" />
                    </div>
                  {/if}
                  {#if camera.online}
                    <span class="absolute left-1.5 top-1.5 inline-flex items-center gap-1 rounded bg-emerald-600 px-1.5 py-0.5 text-[9px] font-semibold uppercase tracking-wide text-white">
                      <span class="size-1 animate-pulse rounded-full bg-white"></span>
                      Live
                    </span>
                  {/if}
                </div>
                <div class="min-w-0 flex-1 space-y-0.5">
                  <div class="flex items-center gap-1.5">
                    <span class="truncate text-sm font-medium">{camera.name}</span>
                    {#if camera.id === ownedId}
                      <Badge variant="outline" class="h-4 px-1 text-[9px] font-normal">This device</Badge>
                    {/if}
                  </div>
                  <div class="flex items-center gap-2 text-[11px] text-muted-foreground">
                    <span class="font-mono">/c/{camera.id}</span>
                    {#if camera.online && camera.viewers > 0}
                      <span class="inline-flex items-center gap-0.5"><Users class="size-3" />{camera.viewers}</span>
                    {/if}
                  </div>
                  <div class="text-[11px] text-muted-foreground">
                    {#if camera.online}
                      <span class="text-emerald-600 dark:text-emerald-400">Streaming now</span>
                    {:else}
                      {camera.lastSeen ? `Last seen ${formatRelative(camera.lastSeen)}` : 'Offline'}
                    {/if}
                  </div>
                </div>
                <div class="flex shrink-0 flex-col gap-1.5">
                  {#if camera.id === ownedId && getToken(camera.id)}
                    <Button size="sm" class="h-8 gap-1.5 px-2.5 text-xs" onclick={() => navigate(`/share/${camera.id}?start=1`)}>
                      <Share2 class="size-3.5" />
                      Share
                    </Button>
                  {:else}
                    <Button variant="outline" size="sm" class="h-8 gap-1.5 px-2.5 text-xs" href={`/c/${camera.id}`} target="_blank" rel="noreferrer">
                      <Eye class="size-3.5" />
                      Watch
                    </Button>
                  {/if}
                  <Button variant="ghost" size="sm" class="h-7 gap-1 px-2 text-[11px]" onclick={() => copyWatchUrl(camera)}>
                    {#if copiedId === camera.id}
                      <Check class="size-3" />
                      Copied
                    {:else}
                      <Copy class="size-3" />
                      Link
                    {/if}
                  </Button>
                </div>
              </CardContent>
            </Card>
          {/each}
        </div>
      {/if}
    </section>

    <section class="grid grid-cols-2 gap-2.5">
      <Card size="sm">
        <CardContent class="gap-1">
          <Activity class="size-4 text-primary" />
          <div class="text-[11px] text-muted-foreground">Server</div>
          <div class="text-sm font-medium">{onlineCount} online</div>
        </CardContent>
      </Card>
      <Card size="sm">
        <CardContent class="gap-1">
          <Wifi class="size-4 text-primary" />
          <div class="text-[11px] text-muted-foreground">Network access</div>
          <div class="truncate font-mono text-xs">{info ? `${info.primaryIp}:${info.httpPort}` : '—'}</div>
        </CardContent>
      </Card>
    </section>

    <footer class="flex flex-wrap items-center justify-between gap-2 px-1 pt-1 text-[11px] text-muted-foreground">
      <span>CamNet v{info?.version ?? '—'}</span>
      <a class="underline-offset-4 hover:text-foreground hover:underline" href="/?desktop=1" data-link>
        Desktop dashboard
      </a>
    </footer>
  </main>
</div>
