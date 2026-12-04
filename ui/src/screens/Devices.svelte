<script lang="ts">
  import { app, goto, notify, run } from '../lib/app.svelte';
  import AddInputDialog from '../components/devices/AddInputDialog.svelte';
  import ControllerCard from '../components/devices/ControllerCard.svelte';
  import LearnMenu from '../components/devices/LearnMenu.svelte';
  import MappingList from '../components/devices/MappingList.svelte';
  import OutputsPanel from '../components/devices/OutputsPanel.svelte';
  import TempoSource from '../components/devices/TempoSource.svelte';
  import { controllerRows } from '../lib/inputs';
  import { keyboardDevice } from '../lib/core';
  import { useActivity } from '../lib/activity.svelte';
  import { describeInputMessage as describeMsg, describeInputTarget } from '../lib/show';
  import { learnKey, learnMapping } from '../lib/learn';
  import type { InputDeviceConfig, InputMapping, InputProfileInfo, InputTarget } from '../lib/protocol';

  const show = $derived(app.s.show!);
  const status = $derived(app.s.status);
  let profiles = $state<InputProfileInfo[]>([]);
  async function loadProfiles() {
    try {
      const r = await fetch('/api/input-profiles');
      profiles = r.ok ? await r.json() : [];
    } catch {
      profiles = [];
    }
  }
  $effect(() => {
    loadProfiles();
  });
  const rows = $derived(controllerRows(status?.inputs ?? [], show.input_devices, show.input_mappings));
  // The keyboard of the browser is no controller: it has its mappings, but no card or setup.
  const cards = $derived(rows.filter((r) => r.name !== keyboardDevice()));
  const activity = useActivity(() => status?.inputs ?? []);

  function lastOf(row: (typeof rows)[number]) {
    const m = row.detected?.last_message;
    if (!m) return null;
    const key = JSON.stringify(m);
    return { text: describeMsg(m), mapped: show.input_mappings.some((x) => x.device === row.name && JSON.stringify(x.message) === key) };
  }

  function saveDevices(devices: InputDeviceConfig[]): Promise<boolean> {
    return run({ type: 'set_input_devices', devices });
  }

  // ---- MIDI learn: one at a time, for a global target or to re-learn a row.
  /** `level`: a fader, which a key cannot move (SPEC §10.4 binds keys to buttons). */
  const GLOBALS: Array<{ target: InputTarget; label: string; level?: boolean }> = [
    { target: { type: 'grand_master' }, label: 'Grand master', level: true },
    { target: { type: 'blackout' }, label: 'Blackout' },
    { target: { type: 'tap_tempo' }, label: 'Tap tempo' },
    { target: { type: 'resume_sync' }, label: 'Resume sync' },
  ];
  /** What is being learned: a global target (its type) or a mapping (its id). */
  let learningFor = $state<string | null>(null);
  /** What the banner names while a learn is running. */
  let learningLabel = $state('');
  let learningHow = $state<'midi' | 'key'>('midi');
  let learnAbort: AbortController | null = null;

  async function learn(key: string, target: InputTarget, label: string, replace?: number, how: 'midi' | 'key' = 'midi') {
    if (learningFor !== null) return;
    learningFor = key;
    learningLabel = label;
    learningHow = how;
    learnAbort = new AbortController();
    try {
      await (how === 'key' ? learnKey : learnMapping)(target, { signal: learnAbort.signal, replace });
    } finally {
      learningFor = null;
      learnAbort = null;
    }
  }
  const relearn = (m: InputMapping) =>
    learn(`mapping:${m.id}`, m.target, `a new control for ${describeInputTarget(show, m.target)} (now ${m.device} · ${describeMsg(m.message)})`, m.id, m.device === keyboardDevice() ? 'key' : 'midi');
  function learnGlobal(key: string, how: 'midi' | 'key' = 'midi') {
    const g = GLOBALS.find((x) => x.target.type === key);
    if (g) learn(key, g.target, g.label, undefined, how);
  }

  /** Opens the console with Map mode on, if it can be (Design mode, full permission). */
  function openConsole() {
    goto('vc');
    if (app.s.runtime?.state.mode === 'Design' && app.s.permission === 'full') app.mapMode = true;
    else notify('Switch to Design mode to map widgets', 'info');
  }

  // Leaving the screen ends a pending learn.
  $effect(() => () => learnAbort?.abort());

  let addOpen = $state(false);
</script>

{#if learningFor !== null}
  <div class="banner" role="status">
    <i class="pulse"></i>
    <span class="grow">Learning <b>{learningLabel}</b> — {learningHow === 'key' ? 'press a key' : 'move a control on a controller'}</span>
    <button onclick={() => learnAbort?.abort()}>Cancel</button>
  </div>
{/if}

<div class="devices">
  <section class="panel">
    <div class="head">
      <h2 class="grow">Inputs</h2>
      <button onclick={() => (addOpen = true)}>+ Add input</button>
      <LearnMenu
        targets={GLOBALS.map((g) => ({ key: g.target.type, label: g.label }))}
        keyTargets={GLOBALS.filter((g) => !g.level).map((g) => ({ key: g.target.type, label: g.label }))}
        busy={learningFor !== null}
        onlearn={(k) => learnGlobal(k)}
        onlearnkey={(k) => learnGlobal(k, 'key')}
        onconsole={openConsole}
      />
    </div>
    <TempoSource />
    <h3>Controllers</h3>
    <div class="list">
      {#each cards as row (row.name)}
        <ControllerCard {row} devices={show.input_devices} {profiles} lit={activity.lit(row.name)} last={lastOf(row)} save={saveDevices} reloadProfiles={loadProfiles} />
      {:else}<span class="muted empty">No MIDI or OS2L devices.</span>{/each}
    </div>
    <MappingList {rows} moved={activity.moved} {learningFor} {relearn} cancelLearn={() => learnAbort?.abort()} />
  </section>

  <OutputsPanel />
</div>

{#if addOpen}
  <AddInputDialog devices={show.input_devices} onadd={(device) => saveDevices([...show.input_devices, device])} onclose={() => (addOpen = false)} />
{/if}

<style>
  .devices { display: grid; grid-template-columns: 3fr 2fr; gap: 12px; align-items: start; }
  @media (max-width: 900px) { .devices { grid-template-columns: 1fr; } }
  .head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; margin-bottom: 12px; }
  .head h2 { margin: 0; }
  h3 { margin: 16px 0 6px; font-size: 13px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--muted); }
  .list { border: 1px solid var(--border); border-radius: 6px; }
  .empty { display: block; padding: 8px 12px; }
  .banner { display: flex; align-items: center; gap: 12px; margin-bottom: 12px; padding: 10px 14px; border: 1px solid var(--accent); border-radius: 6px; background: color-mix(in srgb, var(--accent) 14%, var(--panel)); }
  .pulse { width: 10px; height: 10px; border-radius: 50%; background: var(--accent); box-shadow: 0 0 8px var(--accent); }
</style>
