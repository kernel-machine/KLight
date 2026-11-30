<script lang="ts">
  import { app, client, run, notify } from '../lib/app.svelte';
  import ControllerCard from '../components/devices/ControllerCard.svelte';
  import { controllerRows } from '../lib/inputs';
  import { useActivity } from '../lib/activity.svelte';
  import OutputsPanel from '../components/devices/OutputsPanel.svelte';
  import { LearnCancelled } from '../lib/client';
  import { describeInputMessage as describeMsg, describeInputTarget, mappingConflicts, nextId } from '../lib/show';
  import type { InputDeviceConfig, InputMapping, InputProfileInfo, InputTarget, Widget } from '../lib/protocol';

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

  let learning = $state(false);
  let learnTarget = $state<string>('grand_master');

  function saveDevices(devices: InputDeviceConfig[]) {
    run({ type: 'set_input_devices', devices });
  }

  function targetFromKey(key: string): InputTarget {
    if (key.startsWith('w:')) return { type: 'widget', id: Number(key.slice(2)) };
    if (key.startsWith('r:')) return { type: 'fader_release', fader: Number(key.slice(2)) };
    return { type: key } as InputTarget;
  }

  const describeTarget = (t: InputTarget) => describeInputTarget(show, t);

  function allWidgets() {
    const out: Widget[] = [];
    show.virtual_console.widgets.forEach(function walk(w) {
      out.push(w);
      w.children.forEach(walk);
    });
    return out;
  }

  let learnAbort: AbortController | null = null;

  async function learn() {
    learning = true;
    learnAbort = new AbortController();
    notify('Move a control on the controller…', 'info');
    try {
      const l = await client.learn({ signal: learnAbort.signal });
      const target = targetFromKey(learnTarget);
      const latest = app.s.show ?? show;
      const { same, others } = mappingConflicts(latest.input_mappings, l.device, l.message, target, latest.virtual_console);
      if (same) {
        notify(`${describeMsg(l.message)} is already mapped to ${describeTarget(target)}`, 'warning');
        return;
      }
      if (others.length) {
        const used = others.map((m) => describeTarget(m.target)).join(', ');
        const ok = window.confirm(
          `${describeMsg(l.message)} on ${l.device} is already mapped to ${used}.\n\nMap it to ${describeTarget(target)} too? The control will drive both, and its LED shows the first mapping only.`,
        );
        if (!ok) return;
      }
      const mapping: InputMapping = { id: nextId(latest.input_mappings), device: l.device, message: l.message, target };
      await run({ type: 'set_input_mappings', mappings: [...latest.input_mappings, mapping] });
      notify(`Mapped ${describeMsg(l.message)} on ${l.device}`, 'info');
    } catch (e) {
      if (!(e instanceof LearnCancelled)) throw e;
      if (e.reason !== 'cancelled') notify(`MIDI learn stopped: ${e.message}`, 'warning');
    } finally {
      learning = false;
      learnAbort = null;
    }
  }

  // Leaving the screen ends a pending learn.
  $effect(() => () => learnAbort?.abort());

  let newOscName = $state('OSC');
  let newOscPort = $state(9000);
</script>

<div class="devices">
  <section class="panel">
    <h2>Inputs</h2>
    {#each rows as row (row.name)}
      <ControllerCard {row} devices={show.input_devices} {profiles} lit={activity.lit(row.name)} save={saveDevices} />
    {:else}<span class="muted">No MIDI/OSC devices.</span>{/each}
    <div class="row">
      <input bind:value={newOscName} style="width:120px" /> <input type="number" bind:value={newOscPort} style="width:90px" />
      <button onclick={() => saveDevices([...show.input_devices, { name: newOscName, kind: { type: 'osc', port: newOscPort }, profile: null, feedback_active: null, feedback_inactive: null }])}>+ OSC listener</button>
    </div>
    <h3>Mappings</h3>
    <table>
      <tbody>
        {#each show.input_mappings as m (m.id)}
          <tr><td>{m.device}</td><td>{describeMsg(m.message)}</td><td>→ {describeTarget(m.target)}</td>
            <td><button onclick={() => run({ type: 'set_input_mappings', mappings: show.input_mappings.filter((x) => x.id !== m.id) })}>×</button></td></tr>
        {/each}
      </tbody>
    </table>
    <div class="row" style="margin-top:8px">
      <select bind:value={learnTarget}>
        <option value="grand_master">Grand master</option>
        <option value="blackout">Blackout</option>
        <option value="tap_tempo">Tap tempo</option>
        {#each allWidgets() as w (w.id)}<option value={`w:${w.id}`}>{describeTarget({ type: 'widget', id: w.id })}</option>
          {#if w.kind.type === 'slider' && w.kind.mode === 'Channel'}<option value={`r:${w.id}`}>{describeTarget({ type: 'fader_release', fader: w.id })}</option>{/if}{/each}
      </select>
      {#if learning}
        <span class="muted">Waiting for input…</span>
        <button onclick={() => learnAbort?.abort()}>Cancel</button>
      {:else}
        <button class="primary" onclick={learn}>MIDI learn</button>
      {/if}
    </div>
  </section>

  <OutputsPanel />
</div>

<style>
  .devices { display: grid; grid-template-columns: 3fr 2fr; gap: 12px; align-items: start; }
  @media (max-width: 900px) { .devices { grid-template-columns: 1fr; } }
</style>
