<script>
  import { parseRoute, route, installRouter } from './lib/router.svelte.js';
  import { initTheme } from './lib/theme.svelte.js';
  import Home from './routes/Home.svelte';
  import Share from './routes/Share.svelte';
  import Mobile from './routes/Mobile.svelte';
  import Watch from './routes/Watch.svelte';
  import { Button } from '$lib/components/ui/button/index.js';
  import { Card, CardContent } from '$lib/components/ui/card/index.js';
  import { Video } from '@lucide/svelte';

  $effect(() => installRouter());
  $effect(() => initTheme());

  const parsed = $derived(parseRoute(route.path));
</script>

{#if parsed.name === 'watch'}
  {#key parsed.id}
    <Watch id={parsed.id} />
  {/key}
{:else if parsed.name === 'share'}
  {#key parsed.id}
    <Share id={parsed.id} />
  {/key}
{:else if parsed.name === 'mobile'}
  <Mobile />
{:else if parsed.name === 'home'}
  <Home />
{:else}
  <div class="grid min-h-screen place-items-center p-6">
    <Card class="w-full max-w-sm">
      <CardContent class="items-center gap-4 px-6 py-8 text-center">
        <div class="flex size-12 items-center justify-center rounded-xl bg-muted text-muted-foreground">
          <Video class="size-6" />
        </div>
        <div class="space-y-1">
          <h1 class="text-lg font-semibold">Page not found</h1>
          <p class="text-sm text-muted-foreground">The path you are looking for does not exist.</p>
        </div>
        <Button href="/" data-link>Back to home</Button>
      </CardContent>
    </Card>
  </div>
{/if}
