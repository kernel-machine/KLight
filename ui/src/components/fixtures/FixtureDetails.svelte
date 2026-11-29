<script lang="ts">
  // Settings of one fixture: only what applies to its type is shown.
  import { app, run } from '../../lib/app.svelte';
  import { conflictsWith, definitionOf, footprint, groupColor, groupsOf, hasColorMixing, hasPosition, modeOf } from '../../lib/show';
  import type { AreaCalibration, AreaEdge, AreaId, Orientation, PatchedFixture, PositionLimits } from '../../lib/protocol';
  import { calibrationWithWidth } from '../../lib/core';
  import ChannelIcon from '../ChannelIcon.svelte';

  let { id, onclose }: { id: number; onclose: () => void } = $props();
  const show = $derived(app.s.show!);
  const f = $derived(show.fixtures.find((x) => x.id === id));
  const def = $derived(f ? definitionOf(show, f) : undefined);
  const mode = $derived(f ? modeOf(show, f) : undefined);
  const moving = $derived(f ? hasPosition(show, f) : false);
  const colorMixing = $derived(f ? hasColorMixing(show, f) : false);

  function patch(changes: Partial<PatchedFixture>, force = false) {
    if (f) run({ type: 'patch_fixture', fixture: { ...f, ...changes }, force });
  }
  function orient(key: keyof Orientation, value: boolean) {
    if (f) patch({ orientation: { ...f.orientation, [key]: value } }, true);
  }
  // Where the lights may point, in degrees as the scenes give them. Switched
  // on, it starts as the whole range of the light. Edits made one after the
  // other are each built on the one before, not on the engine's version, which
  // may not have come back yet.
  const range = $derived(mode ? (mode.physical ?? def?.physical) : undefined);
  let sent: PositionLimits | null = null;
  $effect(() => {
    void id;
    sent = null;
  });
  async function sendLimits(next: PositionLimits | null) {
    if (!f) return;
    sent = next;
    await run({ type: 'patch_fixture', fixture: { ...f, position_limits: next }, force: true });
    if (sent === next) sent = null;
  }
  function limitPosition(on: boolean) {
    if (!on) return sendLimits(null);
    const pan = (range?.pan_max_deg ?? 0) / 2;
    const tilt = (range?.tilt_max_deg ?? 0) / 2;
    return sendLimits({ pan_min: -pan, pan_max: pan, tilt_min: -tilt, tilt_max: tilt });
  }
  /** One bound changed; the other one of its axis follows if they would cross. */
  function setLimit(key: keyof PositionLimits, raw: string) {
    const value = Number(raw);
    const l = sent ?? f?.position_limits;
    if (!l || raw.trim() === '' || !Number.isFinite(value)) return;
    const next = { ...l, [key]: value };
    if (next.pan_min > next.pan_max) {
      if (key === 'pan_min') next.pan_max = value;
      else next.pan_min = value;
    }
    if (next.tilt_min > next.tilt_max) {
      if (key === 'tilt_min') next.tilt_max = value;
      else next.tilt_min = value;
    }
    return sendLimits(next);
  }
  const LIMIT_FIELDS: Array<[keyof PositionLimits, string]> = [
    ['pan_min', 'Pan min'],
    ['pan_max', 'Pan max'],
    ['tilt_min', 'Tilt min'],
    ['tilt_max', 'Tilt max'],
  ];

  // Areas of the room: where each one is for this fixture. Typed values build
  // on the last one sent, like the limits above.
  const areas = $derived(show.areas ?? []);
  const sentAreas = new Map<AreaId, AreaCalibration>();
  $effect(() => {
    void id;
    sentAreas.clear();
  });
  const calibrationOf = (area: AreaId) => sentAreas.get(area) ?? f?.areas.find((a) => a.area === area)?.calibration ?? null;
  async function sendCalibration(area: AreaId, calibration: AreaCalibration | null) {
    if (!f) return;
    if (calibration) sentAreas.set(area, calibration);
    else sentAreas.delete(area);
    await run({ type: 'set_area_calibration', fixture: f.id, area, calibration });
    if (sentAreas.get(area) === calibration) sentAreas.delete(area);
  }
  // The form shows the whole width and height; the engine keeps half of each.
  const AREA_FIELDS: Array<[string, string]> = [
    ['center_pan', 'center pan'],
    ['center_tilt', 'center tilt'],
    ['half_pan', 'width pan'],
    ['half_tilt', 'width tilt'],
  ];
  const shown = (c: AreaCalibration, key: string) => (key.startsWith('half') ? Math.abs(c[key as 'half_pan' | 'half_tilt']) * 2 : c[key as 'center_pan' | 'center_tilt']);
  function setCalibration(area: AreaId, key: string, raw: string) {
    const value = Number(raw);
    const c = calibrationOf(area);
    if (!c || raw.trim() === '' || !Number.isFinite(value)) return;
    if (key.startsWith('half')) {
      // The core keeps the direction of the axis (the sign of its half).
      const next = calibrationWithWidth(c, key === 'half_pan', value);
      return next ? sendCalibration(area, next) : undefined;
    }
    return sendCalibration(area, { ...c, [key]: value });
  }
  const EDGES: Array<[AreaEdge, string]> = [
    ['Left', 'Left'],
    ['Right', 'Right'],
    ['Bottom', 'Bottom'],
    ['Top', 'Top'],
  ];
  let newArea = $state('');
  async function addArea() {
    const name = newArea.trim();
    if (!name) return;
    if (await run({ type: 'add_area', name })) newArea = '';
  }

  function changeMode(name: string) {
    if (!f || !def) return;
    const size = def.modes.find((m) => m.name === name)?.channels.length ?? 0;
    const clash = conflictsWith(show, f.universe, f.address, size, f.id);
    if (clash.length && !window.confirm(`The new mode overlaps fixtures ${clash.join(', ')}. Patch anyway?`)) return;
    patch({ mode: name }, clash.length > 0);
  }
</script>

{#if f && def && mode}
  <section class="panel col">
    <div class="row head">
      <h2>{f.name}</h2>
      <span class="muted">{def.manufacturer} — {def.model}</span>
      <span class="spacer"></span>
      <button onclick={onclose} aria-label="Close">×</button>
    </div>
    <div class="grid">
      <label>Name <input value={f.name} onchange={(e) => patch({ name: e.currentTarget.value })} /></label>
      <label>Mode
        <select value={f.mode} onchange={(e) => changeMode(e.currentTarget.value)}>
          {#each def.modes as m (m.name)}<option value={m.name}>{m.name} ({m.channels.length} ch)</option>{/each}
        </select>
      </label>
      <label>Universe
        <select value={f.universe} onchange={(e) => patch({ universe: Number(e.currentTarget.value) })}>
          {#each show.universes as u (u.id)}<option value={u.id}>{u.id}: {u.name}</option>{/each}
        </select>
      </label>
      <label>Address <input type="number" min="1" max="512" value={f.address} onchange={(e) => patch({ address: Number(e.currentTarget.value) })} /></label>
    </div>
    <div class="muted">Channels {f.address}–{f.address + footprint(show, f) - 1} · {Math.max(1, mode.heads.length)} head{mode.heads.length > 1 ? 's' : ''}</div>

    {#if groupsOf(show, f.id).length}
      <div class="row">
        {#each groupsOf(show, f.id) as g (g.id)}<span class="badge" style="border-color:{groupColor(show, g.id)}; color:{groupColor(show, g.id)}">{g.name}</span>{/each}
      </div>
    {/if}

    {#if moving}
      <h3>Orientation</h3>
      <div class="row">
        <label class="row"><input type="checkbox" checked={f.orientation.invert_pan} onchange={(e) => orient('invert_pan', e.currentTarget.checked)} /> Invert pan</label>
        <label class="row"><input type="checkbox" checked={f.orientation.invert_tilt} onchange={(e) => orient('invert_tilt', e.currentTarget.checked)} /> Invert tilt</label>
        <label class="row"><input type="checkbox" checked={f.orientation.swap_pan_tilt} onchange={(e) => orient('swap_pan_tilt', e.currentTarget.checked)} /> Swap pan/tilt</label>
        <label class="row"><input type="checkbox" checked={f.orientation.upside_down} onchange={(e) => orient('upside_down', e.currentTarget.checked)} /> Upside down</label>
      </div>
      <div class="muted small">Range: pan {(mode.physical ?? def.physical).pan_max_deg}°, tilt {(mode.physical ?? def.physical).tilt_max_deg}°</div>

      <h3>Position limits</h3>
      <label class="row"><input type="checkbox" checked={f.position_limits !== null} onchange={(e) => limitPosition(e.currentTarget.checked)} /> Limit the position</label>
      {#if f.position_limits}
        {@const limits = f.position_limits}
        <div class="grid limits">
          {#each LIMIT_FIELDS as [key, label] (key)}
            <label>{label} (°) <input type="number" step="1" aria-label={label} value={limits[key]} onchange={(e) => setLimit(key, e.currentTarget.value)} /></label>
          {/each}
        </div>
      {/if}
      <div class="muted small">The lights never go beyond these, whatever plays. Use them to keep the beams away from the audience or the truss.</div>

      <h3>Areas</h3>
      <div class="muted small">Point the light at each edge of an area (with the Simple Desk or the programmer) and press the matching button. Movements written on the area then fit it in any venue.</div>
      {#each areas as area (area.id)}
        {@const cal = calibrationOf(area.id)}
        <div class="area" role="group" aria-label={`Area ${area.name}`}>
          <div class="row">
            <input class="name" aria-label={`Name of ${area.name}`} value={area.name} onchange={(e) => run({ type: 'rename_area', area: area.id, name: e.currentTarget.value })} />
            <span class="muted small">{cal ? 'calibrated' : 'not calibrated'}</span>
            <span class="spacer"></span>
            {#if cal}<button onclick={() => sendCalibration(area.id, null)}>Clear</button>{/if}
            <button class="danger" aria-label={`Delete area ${area.name}`} onclick={() => run({ type: 'delete_area', area: area.id })}>Delete</button>
          </div>
          <div class="row" role="group" aria-label={`Aim at an edge of ${area.name}`}>
            {#each EDGES as [edge, label] (edge)}
              <button aria-label={`${area.name}: ${label} edge`} onclick={() => run({ type: 'calibrate_area_edge', fixtures: [f.id], area: area.id, edge })}>{label}</button>
            {/each}
          </div>
          {#if cal}
            <div class="grid limits">
              {#each AREA_FIELDS as [key, label] (key)}
                <label>{label} (°) <input type="number" step="1" aria-label={`${area.name} ${label}`} value={Math.round(shown(cal, key) * 100) / 100} onchange={(e) => setCalibration(area.id, key, e.currentTarget.value)} /></label>
              {/each}
            </div>
            {#if cal.half_pan < 0 || cal.half_tilt < 0}
              <div class="muted" style="font-size:0.85em">Inverted: {[cal.half_pan < 0 ? 'pan' : '', cal.half_tilt < 0 ? 'tilt' : ''].filter(Boolean).join(' and ')} run the other way here than on the room.</div>
            {/if}
          {/if}
        </div>
      {/each}
      <div class="row">
        <input aria-label="New area" placeholder="New area (Dance floor, Bar…)" bind:value={newArea} onkeydown={(e) => e.key === 'Enter' && addArea()} />
        <button onclick={addArea} disabled={!newArea.trim()}>Add area</button>
      </div>
    {/if}

    {#if colorMixing}
      <h3>Color calibration</h3>
      <div class="row">
        <span class="muted small">{f.calibration ? 'Custom correction matrix' : 'None (factory colors)'}</span>
        {#if f.calibration}<button onclick={() => patch({ calibration: null }, true)}>Reset</button>{/if}
      </div>
    {/if}

    <h3>Channels</h3>
    <table class="channels">
      <tbody>
        {#each mode.channels as ci, i (i)}
          {@const ch = def.channels[ci]}
          <tr><td class="muted">{f.address + i}</td><td><span class="chan">{#if ch}<ChannelIcon attribute={ch.attribute} />{/if}{ch?.name}</span></td><td class="muted">{ch?.attribute}</td></tr>
        {/each}
      </tbody>
    </table>
    <div class="row">
      <button class="danger" onclick={() => { run({ type: 'unpatch_fixture', id: f.id }); onclose(); }}>Remove fixture</button>
    </div>
  </section>
{/if}

<style>
  .head h2 { margin: 0; }
  .spacer { flex: 1; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); gap: 8px; }
  .grid label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
  .grid input, .grid select { color: var(--text); }
  .small { font-size: 12px; }
  .area { display: flex; flex-direction: column; gap: 6px; padding: 8px; border: 1px solid var(--border, #333); border-radius: 6px; }
  .area .name { flex: 1; min-width: 0; }
  .chan { display: inline-flex; align-items: center; gap: 8px; }
  .channels td { padding: 3px 8px; font-size: 13px; }
</style>
