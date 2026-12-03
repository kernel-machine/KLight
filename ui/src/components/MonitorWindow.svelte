<script lang="ts">
  // The monitor as a window of its own (desktop app, `/monitor`): the
  // same views as the floating panel, filling the window, which the operator
  // can move to another screen and keep above everything else.
  import { onMount } from 'svelte';
  import { app, client, pref, setPref } from '../lib/app.svelte';
  import { inDesktop, setMonitorAlwaysOnTop } from '../lib/desktop';
  import MonitorTabs from './MonitorTabs.svelte';
  import MonitorContent from './MonitorContent.svelte';
  import ViewBadge from './ViewBadge.svelte';
  import { MONITOR_VIEW_PREF, monitorNotice, onTopOutcome, themeChange, validMonitorView, type MonitorViewId } from './monitorView';

  let view = $state<MonitorViewId>(validMonitorView(pref<MonitorViewId>(MONITOR_VIEW_PREF, 'dmx')));
  $effect(() => setPref(MONITOR_VIEW_PREF, view));

  // Kept between sessions (this browser's storage is the app's), but only
  // once the system accepted it.
  let onTop = $state(pref<boolean>('monitor.alwaysOnTop', false));
  let onTopFailed = $state(false);
  const desktop = inDesktop();
  async function setOnTop(wanted: boolean) {
    onTop = wanted;
    const ok = await setMonitorAlwaysOnTop(wanted);
    if (wanted !== onTop) return; // changed again meanwhile
    const outcome = onTopOutcome(wanted, ok);
    onTop = outcome.onTop;
    onTopFailed = outcome.failed;
    setPref('monitor.alwaysOnTop', onTop);
  }

  // The theme follows the main window's ◐ button (same storage, `storage` event).
  let theme = $state(pref<'dark' | 'light'>('theme', 'dark'));
  $effect(() => {
    document.documentElement.dataset.theme = theme;
  });
  onMount(() => {
    document.title = 'KLight Monitor';
    client.followSandbox();
    if (desktop && onTop) void setOnTop(true);
    const follow = (e: StorageEvent) => {
      const t = themeChange(e);
      if (t) theme = t;
    };
    window.addEventListener('storage', follow);
    return () => window.removeEventListener('storage', follow);
  });

  const notice = $derived(monitorNotice(app.s.connection, !!app.s.show));
</script>

<div class="window">
  <div class="row head">
    <MonitorTabs bind:view />
    <ViewBadge follower />
    <span class="spacer"></span>
    {#if desktop}
      <label class="top" title="Keep this window above all the others">
        <input type="checkbox" checked={onTop} onchange={(e) => setOnTop(e.currentTarget.checked)} />
        Always on top
      </label>
      {#if onTopFailed}
        <span class="muted" title="The system did not accept it (some Linux desktops do not allow it)">not available</span>
      {/if}
    {/if}
  </div>
  {#if notice?.stale}
    <div class="stale" role="alert">{notice.text}</div>
  {/if}
  <div class="content" class:frozen={notice?.stale}>
    {#if app.s.show}
      <MonitorContent bind:view />
    {:else}
      <p class="muted">{notice?.text}</p>
    {/if}
  </div>
</div>

<style>
  .window { display: flex; flex-direction: column; height: 100vh; box-sizing: border-box; padding: 8px; gap: 8px; background: var(--bg); color: var(--text); }
  .head { flex: none; }
  .spacer { flex: 1; }
  .top { display: flex; align-items: center; gap: 6px; font-weight: 600; cursor: pointer; }
  .stale { flex: none; padding: 6px 10px; border-radius: var(--radius); background: var(--danger); color: #fff; font-weight: 600; }
  /* Like the floating panel: the views do their own scrolling. */
  .content { flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .content.frozen { opacity: 0.45; }
</style>
