<script lang="ts">
  import DmxMonitor from './DmxMonitor.svelte';
  import StagePanel from './stage/StagePanel.svelte';
  import type { MonitorViewId } from './monitorView';

  // `bare`: the view alone, without its own bars (a small monitor window).
  let { view = $bindable(), bare = false }: { view: MonitorViewId; bare?: boolean } = $props();
</script>

{#if view === 'dmx'}
  <DmxMonitor {bare} />
{:else if view === 'stage3d'}
  <!-- three.js is fetched only when this view opens -->
  {#await import('./stage/Stage3D.svelte') then m}
    <m.default {bare} onfallback={() => (view = 'stage')} />
  {:catch}
    <p class="muted">The 3D view could not be loaded.</p>
  {/await}
{:else}
  <StagePanel />
{/if}
