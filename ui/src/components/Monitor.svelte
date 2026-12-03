<script lang="ts">
  // One floating window with two views of the output: the DMX channels and
  // the 2D stage. Drag the title row to move it, the corner to resize it.
  import { pref, setPref } from '../lib/app.svelte';
  import FloatingPanel from './FloatingPanel.svelte';
  import DmxMonitor from './DmxMonitor.svelte';
  import StagePanel from './stage/StagePanel.svelte';
  import ViewBadge from './ViewBadge.svelte';

  let { onclose }: { onclose: () => void } = $props();
  type View = 'dmx' | 'stage' | 'stage3d';
  const saved = pref<View>('monitor.view', 'dmx');
  let view = $state<View>(saved === 'stage' || saved === 'stage3d' ? saved : 'dmx');
  $effect(() => setPref('monitor.view', view));
  const views: Array<{ id: View; label: string }> = [
    { id: 'dmx', label: 'DMX monitor' },
    { id: 'stage', label: '2D view' },
    { id: 'stage3d', label: '3D view' },
  ];
</script>

<FloatingPanel title="Monitor" prefKey="monitor.size" resizeLabel="Resize monitor" {onclose} fill defaults={{ w: 640, h: 440 }}>
  {#snippet controls()}
    <div class="tabs" role="tablist" aria-label="Monitor view">
      {#each views as v (v.id)}
        <button role="tab" aria-selected={view === v.id} class:active={view === v.id} onclick={() => (view = v.id)}>{v.label}</button>
      {/each}
    </div>
    <ViewBadge />
  {/snippet}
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
</FloatingPanel>

<style>
  .tabs { display: flex; padding: 3px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--panel); }
  .tabs button { border: none; background: none; padding: 4px 12px; font-weight: 600; color: var(--muted); }
  .tabs button.active { background: var(--panel-2); color: var(--text); box-shadow: 0 0 0 1px var(--border); }
</style>
