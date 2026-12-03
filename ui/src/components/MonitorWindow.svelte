<script lang="ts">
  // The monitor as a window of its own (desktop app, `?view=monitor`): the
  // same views as the floating panel, filling the window, which the operator
  // can move to another screen and keep above everything else.
  import { app, pref, setPref } from '../lib/app.svelte';
  import { inDesktop, setMonitorAlwaysOnTop } from '../lib/desktop';
  import MonitorTabs from './MonitorTabs.svelte';
  import MonitorContent from './MonitorContent.svelte';
  import { MONITOR_VIEW_PREF, validMonitorView, type MonitorViewId } from './monitorView';

  let view = $state<MonitorViewId>(validMonitorView(pref<MonitorViewId>(MONITOR_VIEW_PREF, 'dmx')));
  $effect(() => setPref(MONITOR_VIEW_PREF, view));

  // Kept between sessions (this browser's storage is the app's).
  let onTop = $state(pref<boolean>('monitor.alwaysOnTop', false));
  let onTopFailed = $state(false);
  const desktop = inDesktop();
  $effect(() => {
    setPref('monitor.alwaysOnTop', onTop);
    if (!desktop) return;
    const wanted = onTop;
    setMonitorAlwaysOnTop(wanted).then((ok) => {
      if (wanted === onTop) onTopFailed = !ok;
    });
  });

  $effect(() => {
    document.documentElement.dataset.theme = pref<'dark' | 'light'>('theme', 'dark');
    document.title = 'KLight Monitor';
  });
</script>

<div class="window">
  <div class="row head">
    <MonitorTabs bind:view />
    <span class="spacer"></span>
    {#if desktop}
      <label class="top" title="Keep this window above all the others">
        <input type="checkbox" bind:checked={onTop} />
        Always on top
      </label>
      {#if onTopFailed}
        <span class="muted" title="The system did not accept it (some Linux desktops do not allow it)">not available</span>
      {/if}
    {/if}
  </div>
  <div class="content">
    {#if app.s.show}
      <MonitorContent bind:view />
    {:else}
      <p class="muted">{app.s.connection === 'connected' ? 'Loading show…' : 'Connecting to the engine…'}</p>
    {/if}
  </div>
</div>

<style>
  .window { display: flex; flex-direction: column; height: 100vh; box-sizing: border-box; padding: 8px; gap: 8px; background: var(--bg); color: var(--text); }
  .head { flex: none; }
  .spacer { flex: 1; }
  .top { display: flex; align-items: center; gap: 6px; font-weight: 600; cursor: pointer; }
  /* Like the floating panel: the views do their own scrolling. */
  .content { flex: 1; min-height: 0; display: flex; flex-direction: column; }
</style>
