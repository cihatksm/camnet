<script>
  import { onMount } from 'svelte';
  import { LoaderCircle } from '@lucide/svelte';
  import { ViewerClient } from '../lib/viewer.js';

  let { id } = $props();

  const params = new URLSearchParams(location.search);
  const modeParam = params.get('mode');
  const preferred = modeParam === 'ws' || modeParam === 'mjpeg' ? 'ws' : modeParam === 'webrtc' ? 'webrtc' : 'auto';
  const fit = params.get('fit') === 'cover' ? 'cover' : 'contain';
  const muted = params.get('mute') !== '0';
  const hud = params.get('hud') !== '0';

  let videoEl = $state(null);
  let canvasEl = $state(null);
  let client = null;

  let status = $state('connecting');
  let detail = $state('');
  let camName = $state('');
  let usingMode = $state(preferred === 'ws' ? 'ws' : 'webrtc');
  let fallback = $state(false);
  let hudFaded = $state(false);
  let resolution = $state('');

  let drawing = false;

  onMount(() => {
    document.body.classList.add('obs-mode');

    client = new ViewerClient({
      id,
      mode: preferred,
      onEvent: handleEvent,
      onStream: handleStream,
      onFrame: handleFrame,
      onStatus: (s) => {
        if (s?.width && s?.height) resolution = `${s.width}×${s.height}`;
      }
    });
    client.connect();

    const fadeTimer = setTimeout(() => {
      hudFaded = true;
    }, 6000);

    // Fallback check for CEF versions without requestVideoFrameCallback.
    const liveTimer = setInterval(() => {
      if (client?.live) return;
      if (usingMode !== 'webrtc') return;
      const video = videoEl;
      if (video?.srcObject && video.currentTime > 0.05) client?.markLive();
    }, 700);

    return () => {
      clearTimeout(fadeTimer);
      clearInterval(liveTimer);
      client?.destroy();
      client = null;
      document.body.classList.remove('obs-mode');
    };
  });

  function handleStream(stream) {
    const video = videoEl;
    if (!video) return;
    video.srcObject = stream;
    video.play().catch(() => {});
    if (typeof video.requestVideoFrameCallback === 'function') {
      const onFrame = () => client?.markLive();
      try {
        video.requestVideoFrameCallback(onFrame);
      } catch {
        /* ignore */
      }
    }
  }

  function handleEvent({ type, payload }) {
    switch (type) {
      case 'hello':
        camName = payload?.camera?.name ?? '';
        if (payload?.status?.width) resolution = `${payload.status.width}×${payload.status.height}`;
        break;
      case 'online':
        if (!client?.live) status = 'connecting';
        break;
      case 'waiting':
        status = 'waiting';
        if (videoEl) videoEl.srcObject = null;
        break;
      case 'live':
        status = 'live';
        usingMode = payload?.mode ?? usingMode;
        break;
      case 'connected':
        break;
      case 'mode':
        usingMode = payload;
        if (payload === 'ws') {
          if (videoEl) videoEl.srcObject = null;
        } else {
          status = client?.live ? 'live' : 'connecting';
        }
        break;
      case 'fallback':
        fallback = true;
        break;
      case 'webrtc-error':
        if (!client?.live) status = 'connecting';
        break;
      case 'fatal':
        status = 'error';
        detail = payload?.message ?? 'Stream not found.';
        break;
      case 'error':
        detail = payload ?? '';
        break;
      case 'frame':
        break;
      default:
        break;
    }
  }

  async function handleFrame(blob) {
    if (drawing) return;
    const canvas = canvasEl;
    if (!canvas) return;
    drawing = true;
    try {
      const bitmap = await createImageBitmap(blob);
      const width = canvas.clientWidth || window.innerWidth || 1280;
      const height = canvas.clientHeight || window.innerHeight || 720;
      const dpr = Math.min(2, window.devicePixelRatio || 1);
      const cw = Math.max(2, Math.round(width * dpr));
      const ch = Math.max(2, Math.round(height * dpr));
      if (canvas.width !== cw || canvas.height !== ch) {
        canvas.width = cw;
        canvas.height = ch;
      }
      const ctx = canvas.getContext('2d', { alpha: false });
      ctx.fillStyle = '#000';
      ctx.fillRect(0, 0, cw, ch);

      const scale =
        fit === 'cover'
          ? Math.max(cw / bitmap.width, ch / bitmap.height)
          : Math.min(cw / bitmap.width, ch / bitmap.height);
      const dw = bitmap.width * scale;
      const dh = bitmap.height * scale;
      ctx.drawImage(bitmap, (cw - dw) / 2, (ch - dh) / 2, dw, dh);
      bitmap.close?.();

      if (status !== 'live') {
        status = 'live';
        usingMode = 'ws';
      }
      client?.markLive();
    } catch {
      /* corrupt frame: skip */
    } finally {
      drawing = false;
    }
  }
</script>

<main class="fixed inset-0 cursor-default select-none overflow-hidden bg-black">
  <video
    bind:this={videoEl}
    class="absolute inset-0 z-[2] block size-full {fit === 'cover' ? 'object-cover' : 'object-contain'} {usingMode === 'ws' ? 'hidden' : ''}"
    autoplay
    playsinline
    muted={muted}
    onplaying={() => client?.markLive()}
  >
    <track kind="captions" />
  </video>

  <canvas
    bind:this={canvasEl}
    class="absolute inset-0 z-[1] block size-full {usingMode !== 'ws' ? 'hidden' : ''}"
  ></canvas>

  {#if status !== 'live'}
    <div class="pointer-events-none absolute inset-0 z-[3] flex items-center justify-center gap-2.5 px-4 font-sans text-sm text-white/70">
      {#if status === 'waiting'}
        <span class="size-2.5 rounded-full bg-amber-400"></span>
        <span>Waiting for stream…</span>
      {:else if status === 'error'}
        <span class="max-w-[70vw] text-center text-red-300">{detail || 'Stream not found.'}</span>
      {:else}
        <LoaderCircle class="size-4 animate-spin text-white/70" />
        <span>Connecting…</span>
      {/if}
    </div>
  {/if}

  {#if hud}
    <div
      class="pointer-events-none absolute left-3.5 top-3.5 z-[4] inline-flex max-w-[calc(100vw-1.75rem)] items-center gap-2.5 rounded-lg border border-white/10 bg-black/55 px-3 py-1.5 font-sans text-xs text-slate-200 backdrop-blur-md transition-opacity duration-700 {hudFaded && status === 'live' ? 'opacity-0' : 'opacity-100'}"
    >
      <span class="size-2 rounded-full {status === 'live' ? 'bg-emerald-400' : 'bg-slate-500'}"></span>
      <span class="max-w-[40vw] truncate font-medium">{camName || id}</span>
      {#if resolution}
        <span class="font-mono text-[10.5px] text-slate-400">{resolution}</span>
      {/if}
      <span class="rounded border border-sky-400/25 bg-sky-400/10 px-1.5 py-0.5 font-mono text-[9.5px] uppercase tracking-wider text-sky-300">
        {usingMode === 'ws' ? 'MJPEG' : 'WebRTC'}
      </span>
      {#if fallback && status === 'live'}
        <span class="rounded border border-amber-400/30 bg-amber-400/10 px-1.5 py-0.5 text-[9.5px] uppercase tracking-wider text-amber-300">
          backup mode
        </span>
      {/if}
    </div>
  {/if}
</main>
