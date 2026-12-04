<script lang="ts">
  // One floating window with two views of the output: the DMX channels and
  // the 2D stage. Drag the title row to move it, the corner to resize it.
  // (The desktop app shows the same views in a window of its own: see
  // MonitorWindow.svelte.)
  import { pref, setPref } from '../lib/app.svelte';
  import FloatingPanel from './FloatingPanel.svelte';
  import MonitorTabs from './MonitorTabs.svelte';
  import MonitorContent from './MonitorContent.svelte';
  import ViewBadge from './ViewBadge.svelte';
  import { MONITOR_VIEW_PREF, validMonitorView, type MonitorViewId } from './monitorView';

  let { onclose }: { onclose: () => void } = $props();
  let view = $state<MonitorViewId>(validMonitorView(pref<MonitorViewId>(MONITOR_VIEW_PREF, 'dmx')));
  $effect(() => setPref(MONITOR_VIEW_PREF, view));
</script>

<FloatingPanel title="Monitor" prefKey="monitor.size" resizeLabel="Resize monitor" {onclose} fill defaults={{ w: 640, h: 440 }}>
  {#snippet controls()}
    <MonitorTabs bind:view />
    <ViewBadge />
  {/snippet}
  <MonitorContent bind:view />
</FloatingPanel>
