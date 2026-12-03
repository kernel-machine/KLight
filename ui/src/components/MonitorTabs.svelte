<script lang="ts">
  import { monitorViews, type MonitorViewId } from './monitorView';

  let { view = $bindable() }: { view: MonitorViewId } = $props();
</script>

<div class="tabs" role="tablist" aria-label="Monitor view">
  {#each monitorViews as v (v.id)}
    <button role="tab" aria-selected={view === v.id} class:active={view === v.id} onclick={() => (view = v.id)}>{v.label}</button>
  {/each}
</div>

<style>
  .tabs { display: flex; padding: 3px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--panel); }
  .tabs button { border: none; background: none; padding: 4px 12px; font-weight: 600; color: var(--muted); }
  .tabs button.active { background: var(--panel-2); color: var(--text); box-shadow: 0 0 0 1px var(--border); }
</style>
