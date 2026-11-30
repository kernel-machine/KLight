<script lang="ts">
  // One floating window with two views of the output: the DMX channels and
  // the 2D stage. Drag the title row to move it, the corner to resize it.
  import { pref, setPref } from '../lib/app.svelte';
  import FloatingPanel from './FloatingPanel.svelte';
  import DmxMonitor from './DmxMonitor.svelte';
  import StagePanel from './stage/StagePanel.svelte';

  let { onclose }: { onclose: () => void } = $props();
  type View = 'dmx' | 'stage';
  const saved = pref<View>('monitor.view', 'dmx');
  let view = $state<View>(saved === 'stage' ? 'stage' : 'dmx');
  $effect(() => setPref('monitor.view', view));
  const views: Array<{ id: View; label: string }> = [
    { id: 'dmx', label: 'DMX monitor' },
    { id: 'stage', label: '2D view' },
  ];
</script>

<FloatingPanel title="Monitor" prefKey="monitor.size" resizeLabel="Resize monitor" {onclose} fill defaults={{ w: 640, h: 440 }}>
  {#snippet controls()}
    <div class="tabs" role="tablist" aria-label="Monitor view">
      {#each views as v (v.id)}
        <button role="tab" aria-selected={view === v.id} class:active={view === v.id} onclick={() => (view = v.id)}>{v.label}</button>
      {/each}
    </div>
  {/snippet}
  {#if view === 'dmx'}
    <DmxMonitor />
  {:else}
    <StagePanel />
  {/if}
</FloatingPanel>

<style>
  .tabs { display: flex; gap: 4px; }
</style>
