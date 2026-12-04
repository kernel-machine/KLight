<script lang="ts">
  // Which output a visualizer shows while this client works in a sandbox:
  // the sandbox, or what goes on stage (SPEC §8.5). Nothing without a sandbox.
  import { app, client } from '../lib/app.svelte';

  // `follower`: a window of its own that follows the sandbox of whoever has it open.
  let { follower = false }: { follower?: boolean } = $props();
  const live = $derived(app.s.liveView);
</script>

{#if follower ? app.sandbox.open : app.sandbox.mine}
  <div class="view" role="group" aria-label="What the visualizers show">
    <button class:active={!live} aria-pressed={!live} onclick={() => client.setLiveView(false)} title="What you are editing">Sandbox</button>
    <button class:active={live} aria-pressed={live} onclick={() => client.setLiveView(true)} title="What goes on stage">Live</button>
  </div>
{/if}

<style>
  .view { display: inline-flex; padding: 2px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--panel); }
  .view button { border: none; background: none; padding: 3px 10px; font-weight: 600; color: var(--muted); }
  .view button.active { background: var(--panel-2); color: var(--text); box-shadow: 0 0 0 1px var(--border); }
</style>
