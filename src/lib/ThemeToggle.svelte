<script>
  import { Moon, Sun } from '@lucide/svelte';
  import { Button } from '$lib/components/ui/button/index.js';
  import { theme, toggleTheme } from './theme.svelte.js';

  const label = $derived(
    theme.resolved === 'dark' ? 'Switch to light mode' : 'Switch to dark mode'
  );
</script>

<Button
  variant="ghost"
  size="icon"
  class="size-9 shrink-0 text-muted-foreground hover:text-foreground"
  onclick={toggleTheme}
  title={label}
  aria-label={label}
>
  {#if theme.resolved === 'dark'}
    <Sun class="size-4" />
  {:else}
    <Moon class="size-4" />
  {/if}
</Button>
