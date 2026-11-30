<script lang="ts">
  import { app, client, run, notify } from '../lib/app.svelte';
  import OutputsPanel from '../components/devices/OutputsPanel.svelte';
  import { LearnCancelled } from '../lib/client';
  import { describeInputMessage as describeMsg, describeInputTarget, mappingConflicts, nextId } from '../lib/show';
  import type { InputDeviceConfig, InputMapping, InputProfileInfo, InputTarget, LedBehavior, Widget } from '../lib/protocol';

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
  const profileOf = (d: InputDeviceConfig) => profiles.find((p) => p.id === d.profile);

  /** Menu value of an LED behaviour: '' = profile default, 'off', or 'c<channel>'. */
  const lookKey = (b: LedBehavior | null | undefined) => (!b ? '' : b.type === 'off' ? 'off' : `c${b.channel}`);
  const lookFromKey = (key: string): LedBehavior | null =>
    key === '' ? null : key === 'off' ? { type: 'off' } : { type: 'channel', channel: Number(key.slice(1)) };
  function setLook(i: number, field: 'feedback_active' | 'feedback_inactive', key: string) {
    saveDevices(show.input_devices.map((x, j) => (j === i ? { ...x, [field]: lookFromKey(key) } : x)));
  }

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
    <h3>Detected controllers</h3>
    {#each status?.inputs ?? [] as i (i.name)}
      <div class="row"><span class="badge {i.connected ? 'ok' : 'danger'}">{i.kind}</span> {i.name}</div>
    {:else}<span class="muted">No MIDI/OSC devices.</span>{/each}
    <h3>Configured devices (feedback profile, OSC)</h3>
    {#each show.input_devices as d, i (i)}
      <div class="row">
        <b>{d.name}</b> <span class="muted">{d.kind.type === 'osc' ? `OSC :${d.kind.port}` : 'MIDI'}</span>
        <select aria-label="Controller profile" value={d.profile ?? ''} onchange={(e) => saveDevices(show.input_devices.map((x, j) => (j === i ? { ...x, profile: e.currentTarget.value || null, feedback_active: null, feedback_inactive: null } : x)))}>
          <option value="">— no LED feedback —</option>
          {#each profiles as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
          {#if d.profile && !profileOf(d)}<option value={d.profile}>{d.profile} (not found)</option>{/if}
        </select>
        <button onclick={() => saveDevices(show.input_devices.filter((_, j) => j !== i))}>×</button>
      </div>
      {@const prof = profileOf(d)}
      {#if prof && prof.behaviors.length}
        <div class="row look">
          <label>When on (function running)
            <select value={lookKey(d.feedback_active)} onchange={(e) => setLook(i, 'feedback_active', e.currentTarget.value)}>
              <option value="">Default{prof.behaviors.find((b) => b.channel === prof.default_active) ? ` (${prof.behaviors.find((b) => b.channel === prof.default_active)?.label})` : ''}</option>
              {#each prof.behaviors as b (b.channel)}<option value={`c${b.channel}`}>{b.label}</option>{/each}
            </select>
          </label>
          <label>When off
            <select value={lookKey(d.feedback_inactive)} onchange={(e) => setLook(i, 'feedback_inactive', e.currentTarget.value)}>
              <option value="">Off</option>
              {#each prof.behaviors as b (b.channel)}<option value={`c${b.channel}`}>{b.label}</option>{/each}
            </select>
          </label>
        </div>
      {/if}
    {/each}
    <div class="row">
      {#each (status?.inputs ?? []).filter((i) => i.kind === 'midi' && !show.input_devices.some((d) => d.name === i.name)) as i (i.name)}
        <button onclick={() => saveDevices([...show.input_devices, { name: i.name, kind: { type: 'midi' }, profile: null, feedback_active: null, feedback_inactive: null }])}>+ {i.name}</button>
      {/each}
    </div>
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
