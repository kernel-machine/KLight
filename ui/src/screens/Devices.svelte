<script lang="ts">
  import { app, goto, notify, run } from '../lib/app.svelte';
  import ControllerCard from '../components/devices/ControllerCard.svelte';
  import MappingList from '../components/devices/MappingList.svelte';
  import OutputsPanel from '../components/devices/OutputsPanel.svelte';
  import TempoSource from '../components/devices/TempoSource.svelte';
  import { controllerRows, newDevice, OS2L_PORT } from '../lib/inputs';
  import { useActivity } from '../lib/activity.svelte';
  import { describeInputMessage as describeMsg } from '../lib/show';
  import { learnMapping } from '../lib/learn';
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
  const activity = useActivity(() => status?.inputs ?? []);

  function lastOf(row: (typeof rows)[number]) {
    const m = row.detected?.last_message;
    if (!m) return null;
    const key = JSON.stringify(m);
    return { text: describeMsg(m), mapped: show.input_mappings.some((x) => x.device === row.name && JSON.stringify(x.message) === key) };
  }

  function saveDevices(devices: InputDeviceConfig[]) {
    run({ type: 'set_input_devices', devices });
  }

  // ---- MIDI learn: one at a time, for a global target or to re-learn a row.
  const GLOBALS: Array<{ target: InputTarget; label: string }> = [
    { target: { type: 'grand_master' }, label: 'Grand master' },
    { target: { type: 'blackout' }, label: 'Blackout' },
    { target: { type: 'tap_tempo' }, label: 'Tap tempo' },
    { target: { type: 'resume_sync' }, label: 'Resume sync' },
  ];
  /** What is being learned: a global target (its type) or a mapping (its id). */
  let learningFor = $state<string | null>(null);
  let learnAbort: AbortController | null = null;

  async function learn(key: string, target: InputTarget, replace?: number) {
    if (learningFor !== null) return;
    learningFor = key;
    learnAbort = new AbortController();
    try {
      await learnMapping(target, { signal: learnAbort.signal, replace });
    } finally {
      learningFor = null;
      learnAbort = null;
    }
  }
  const relearn = (m: InputMapping) => learn(`mapping:${m.id}`, m.target, m.id);

  /** Opens the console with Map mode on, if it can be (Design mode, full permission). */
  function openConsole() {
    goto('vc');
    if (app.s.runtime?.state.mode === 'Design' && app.s.permission === 'full') app.mapMode = true;
    else notify('Switch to Design mode to map widgets', 'info');
  }

  // Leaving the screen ends a pending learn.
  $effect(() => () => learnAbort?.abort());

  let newOscName = $state('OSC');
  let newOscPort = $state(9000);
  let newOs2lName = $state('VirtualDJ');
  let newOs2lPort = $state(OS2L_PORT);
</script>

<div class="devices">
  <section class="panel">
    <h2>Inputs</h2>
    <TempoSource />
    {#each rows as row (row.name)}
      <ControllerCard {row} devices={show.input_devices} {profiles} lit={activity.lit(row.name)} last={lastOf(row)} save={saveDevices} />
    {:else}<span class="muted">No MIDI, OSC or OS2L devices.</span>{/each}
    <details class="add">
      <summary>Add an OSC listener</summary>
      <div class="row">
        <input bind:value={newOscName} aria-label="OSC listener name" style="width:120px" />
        <input type="number" bind:value={newOscPort} aria-label="OSC port" style="width:90px" />
        <button disabled={show.input_devices.some((d) => d.name === newOscName)} onclick={() => saveDevices([...show.input_devices, newDevice(newOscName, 'osc', newOscPort)])}>Add</button>
      </div>
    </details>
    <details class="add">
      <summary>Add VirtualDJ or other DJ software (OS2L)</summary>
      <div class="row">
        <input bind:value={newOs2lName} aria-label="OS2L input name" style="width:120px" />
        <input type="number" bind:value={newOs2lPort} aria-label="OS2L port" style="width:90px" />
        <button disabled={show.input_devices.some((d) => d.name === newOs2lName)} onclick={() => saveDevices([...show.input_devices, newDevice(newOs2lName, 'os2l', newOs2lPort)])}>Add</button>
      </div>
    </details>
    <h3>Map a control</h3>
    <div class="box">
      <div class="row">
        <span class="muted">Press Learn, then move a control on the controller:</span>
      </div>
      <div class="row">
        {#each GLOBALS as g (g.target.type)}
          {#if learningFor === g.target.type}
            <span class="muted">Waiting for {g.label}…</span>
            <button onclick={() => learnAbort?.abort()}>Cancel</button>
          {:else}
            <button disabled={learningFor !== null} onclick={() => learn(g.target.type, g.target)}>{g.label}</button>
          {/if}
        {/each}
        <span class="grow"></span>
        <button title="Widgets are mapped from the Virtual Console" onclick={openConsole}>Map widgets in the Virtual Console →</button>
      </div>
    </div>
    <MappingList {rows} moved={activity.moved} {learningFor} {relearn} cancelLearn={() => learnAbort?.abort()} />
  </section>

  <OutputsPanel />
</div>

<style>
  .devices { display: grid; grid-template-columns: 3fr 2fr; gap: 12px; align-items: start; }
  @media (max-width: 900px) { .devices { grid-template-columns: 1fr; } }
  .box { border: 1px solid var(--border); border-radius: 6px; padding: 6px 8px; margin-bottom: 8px; }
  .add { margin: 4px 0 8px; }
  .add summary { cursor: pointer; }
</style>
