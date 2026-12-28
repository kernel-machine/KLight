<script lang="ts">
  import { app, client, goto, pref, run, setPref } from './lib/app.svelte';
  import { KeyForwarder } from './lib/keyboard';
  import Icon from './components/Icon.svelte';
  import StatusBar from './components/StatusBar.svelte';
  import MasterBar from './components/MasterBar.svelte';
  import Monitor from './components/Monitor.svelte';
  import { inDesktop, onShowRequested, openMonitorWindow } from './lib/desktop';
  import Notices from './components/Notices.svelte';
  import SandboxBanner from './components/SandboxBanner.svelte';
  import CrashBanner from './components/CrashBanner.svelte';
  import ShowManager from './components/ShowManager.svelte';
  import DialogHost from './components/DialogHost.svelte';
  import Fixtures from './screens/Fixtures.svelte';
  import Fx from './screens/Fx.svelte';
  import VirtualConsole from './screens/VirtualConsole.svelte';
  import SimpleDesk from './screens/SimpleDesk.svelte';
  import Devices from './screens/Devices.svelte';
  import Settings from './screens/Settings.svelte';

  const tabs = [
    { id: 'fixtures', label: 'Fixtures' },
    { id: 'fx', label: 'FX' },
    { id: 'vc', label: 'Virtual Console' },
    { id: 'desk', label: 'Simple Desk' },
    { id: 'devices', label: 'Devices' },
    { id: 'settings', label: 'Settings' },
  ] as const;

  let monitor = $state(false);
  // In the desktop app the monitor is a window of its own: the button opens
  // it or brings it to the front, and the window is closed like any other
  // (so the button is not a toggle there and never shows as active).
  // Anywhere else, or if the app refuses, it is the floating panel.
  const desktop = inDesktop();
  async function toggleMonitor() {
    if (!monitor && (await openMonitorWindow())) return;
    monitor = !monitor;
  }
  let showManager = $state(false);
  // A show file opened with the app: the show manager switches to it.
  // A new object per request, so the same file opened twice is asked twice.
  let requestedShow = $state<{ path: string } | undefined>(undefined);
  $effect(() =>
    onShowRequested((path) => {
      requestedShow = { path };
      showManager = true;
    }),
  );
  let theme = $state(pref<'dark' | 'light'>('theme', 'dark'));

  // Changes to the show, whoever made them, can be taken back while editing.
  const editing = $derived(
    app.s.connection === 'connected' && app.s.permission === 'full' && app.s.runtime?.state.mode === 'Design',
  );

  // Keys bound to widgets act in Show mode, wherever the operator is.
  const playing = $derived(app.s.connection === 'connected' && app.s.permission !== 'read_only' && app.s.runtime?.state.mode === 'Show');
  const keys = new KeyForwarder(
    (code, mods, down) => client.keyIn(code, mods, down),
    () => app.s.show?.input_mappings ?? [],
    () => playing,
  );
  function onkeydown(e: KeyboardEvent) {
    if (keys.keydown(e)) e.preventDefault();
  }
  function onkeyup(e: KeyboardEvent) {
    if (keys.keyup(e)) e.preventDefault();
  }
  // Nothing stays held when keys stop acting or the window loses the focus.
  $effect(() => {
    if (!playing) keys.releaseAll();
  });

  $effect(() => setPref('tab', app.tab));
  $effect(() => {
    document.documentElement.dataset.theme = theme;
    setPref('theme', theme);
  });
</script>

<svelte:window {onkeydown} {onkeyup} onblur={() => keys.releaseAll()} />

<div class="shell">
  <header>
    <img class="brand" src={theme === 'dark' ? '/logo-dark.svg' : '/logo-light.svg'} alt="KLight" />
    <nav aria-label="Screens">
      {#each tabs as t (t.id)}
        <button class:active={app.tab === t.id} aria-current={app.tab === t.id ? 'page' : undefined} onclick={() => goto(t.id)}>{t.label}</button>
      {/each}
    </nav>
    <div class="row tools">
      <button disabled={!editing || !app.s.runtime?.undo_depth} title="Undo the last change to the show" onclick={() => run({ type: 'undo' })}><Icon name="undo" /> <span class="word">Undo</span></button>
      <button disabled={!editing || !app.s.runtime?.redo_depth} title="Redo the change just undone" onclick={() => run({ type: 'redo' })}><Icon name="redo" /> <span class="word">Redo</span></button>
      <button onclick={() => (showManager = true)}>Show…</button>
      <button onclick={toggleMonitor} class:active={monitor} title={desktop ? 'Open the monitor window (DMX channels, 2D and 3D views), or bring it to the front' : 'DMX channels and the 2D and 3D stage views'}>Monitor</button>
      <button onclick={() => (theme = theme === 'dark' ? 'light' : 'dark')} title="Theme" aria-label={theme === 'dark' ? 'Use the light theme' : 'Use the dark theme'}><Icon name="theme" size={16} /></button>
    </div>
  </header>
  <!-- A grid row of its own, empty (no height) when there is nothing to say. -->
  <div><SandboxBanner /><CrashBanner /></div>
  <div class="body">
  <main>
    {#if !app.s.show}
      <div class="panel waiting">
        <img class="logo" src={theme === 'dark' ? '/logo-dark.svg' : '/logo-light.svg'} alt="KLight" />
        {#if app.s.connection === 'connected'}Loading show…{:else}Connecting to the engine…{/if}
      </div>
    {:else if app.tab === 'fixtures'}
      <Fixtures />
    {:else if app.tab === 'fx'}
      <Fx />
    {:else if app.tab === 'vc'}
      <VirtualConsole />
    {:else if app.tab === 'desk'}
      <SimpleDesk />
    {:else if app.tab === 'devices'}
      <Devices />
    {:else}
      <Settings />
    {/if}
    {#if monitor && app.s.show}
      <Monitor onclose={() => (monitor = false)} />
    {/if}
  </main>
  <MasterBar />
  </div>
  <StatusBar />
  <Notices />
  {#if showManager}
    <ShowManager open={requestedShow} onclose={() => { showManager = false; requestedShow = undefined; }} />
  {/if}
  <DialogHost />
</div>

<style>
  .shell { display: grid; grid-template-rows: auto auto 1fr auto; height: 100%; }
  .body { display: flex; min-height: 0; }
  header { display: flex; align-items: center; gap: 16px; padding: 8px 12px; background: var(--chassis); border-bottom: 1px solid var(--border); flex-wrap: wrap; }
  .brand { height: 44px; width: auto; margin: -4px 0; }
  nav { display: flex; gap: 2px; flex: 1; flex-wrap: wrap; }
  /* Places, not actions: only the one you are in has a surface. */
  nav button:not(.active) { background: none; border-color: transparent; color: var(--muted); }
  @media (hover: hover) { nav button:not(.active):hover { color: var(--text); background: var(--panel-2); } }
  .tools button { display: inline-flex; align-items: center; gap: 6px; }
  /* On a tablet the screens stay on one line; Undo and Redo keep their name
     for screen readers and in the tooltip. */
  @media (max-width: 1180px) {
    header { gap: 10px; }
    .brand { height: 36px; }
    nav button { padding: 6px 10px; }
    .word { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  }
  main { flex: 1; min-width: 0; overflow: auto; padding: 12px; position: relative; }
  .logo { display: block; width: min(320px, 70%); height: auto; margin: 0 auto 16px; }
  .waiting { text-align: center; padding: 40px; color: var(--muted); }
</style>
