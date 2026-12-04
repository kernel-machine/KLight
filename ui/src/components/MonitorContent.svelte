<script lang="ts">
  import DmxMonitor from './DmxMonitor.svelte';
  import StagePanel from './stage/StagePanel.svelte';
  import type { MonitorViewId } from './monitorView';

  let { view = $bindable() }: { view: MonitorViewId } = $props();
</script>

{#if view === 'dmx'}
  <DmxMonitor />
{:else if view === 'stage3d'}
  <!-- three.js is fetched only when this view opens -->
  {#await import('./stage/Stage3D.svelte') then m}
    <m.default onfallback={() => (view = 'stage')} />
  {:catch}
    <p class="muted">The 3D view could not be loaded.</p>
  {/await}
{:else}
  <StagePanel />
{/if}
