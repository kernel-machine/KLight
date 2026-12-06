<script lang="ts">
  // The 512 addresses of a universe, as in the DMX monitor, with the fixtures
  // patched on them: drag a fixture (or click it, then click a cell) to give
  // it another address. Dropped on free channels it moves; dropped on one
  // fixture the two swap. What a drop does, or why it cannot, comes from the
  // core (`readdressPlan`), so the preview is exactly what the engine applies.
  import { app, run } from '../../lib/app.svelte';
  import { channelMap, footprint, GROUP_COLORS, readdressPlan } from '../../lib/show';
  import type { AddressMove } from '../../lib/protocol';

  let { universe = $bindable() }: { universe: number } = $props();
  const show = $derived(app.s.show!);
  // A universe removed meanwhile (undo, another client): show the first one.
  $effect(() => {
    if (!show.universes.some((u) => u.id === universe)) universe = show.universes[0]?.id ?? 1;
  });
  const map = $derived(channelMap(show, universe));
  const band = (i: number) => GROUP_COLORS[i % GROUP_COLORS.length];

  /** Where each fixture of the universe starts and how many channels it has
   *  (its footprint: an overlapping fixture may hide some of them in the map). */
  const fixtures = $derived.by(() => {
    const out = new Map<number, { name: string; index: number; first: number; size: number }>();
    for (const c of map) {
      if (!c || out.has(c.fixture)) continue;
      const f = show.fixtures.find((x) => x.id === c.fixture);
      if (f) out.set(c.fixture, { name: f.name, index: c.fixture_index, first: f.address, size: footprint(show, f) });
    }
    return out;
  });

  /** The fixture being moved, and which of its channels was grabbed. */
  let held = $state<{ fixture: number; offset: number; dragging: boolean } | null>(null);
  let over = $state<number | null>(null);
  let message = $state<string | null>(null);

  const target = $derived(held && over !== null ? over - held.offset : null);
  const plan = $derived(held && target !== null ? readdressPlan(show, held.fixture, target) : null);
  const moves = $derived(plan && 'moves' in plan ? plan.moves : []);
  const refused = $derived(plan && 'error' in plan ? plan.error : null);

  /** Where each moved fixture lands, by address (1-based). */
  const landing = $derived.by(() => {
    const out = new Map<number, { fixture: number; start: boolean }>();
    for (const m of moves) {
      const size = fixtures.get(m.fixture)?.size ?? 0;
      for (let k = 0; k < size; k++) out.set(m.address + k, { fixture: m.fixture, start: k === 0 });
    }
    return out;
  });
  /** The channels a refused drop would take, to show them in red. */
  const blocked = $derived.by(() => {
    const out = new Set<number>();
    if (!refused || !held || target === null) return out;
    const size = fixtures.get(held.fixture)?.size ?? 0;
    for (let k = 0; k < size; k++) if (target + k >= 1 && target + k <= 512) out.add(target + k);
    return out;
  });
  const moving = $derived(new Set(moves.map((m: AddressMove) => m.fixture)));

  function grab(address: number, dragging: boolean) {
    const c = map[address - 1];
    if (!c) return;
    held = { fixture: c.fixture, offset: c.offset, dragging };
    over = dragging ? address : null;
    message = null;
  }

  async function drop(address: number) {
    if (!held) return;
    const p = readdressPlan(show, held.fixture, address - held.offset);
    held = null;
    over = null;
    if ('error' in p) message = p.error;
    else if (p.moves.length) await run({ type: 'readdress_fixtures', moves: p.moves });
  }

  function click(address: number) {
    if (held && !held.dragging) {
      if (map[address - 1]?.fixture === held.fixture && address - held.offset === fixtures.get(held.fixture)?.first) held = null;
      else drop(address);
    } else grab(address, false);
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape') { held = null; over = null; } }} />

<section class="panel col patch">
  <div class="row bar">
    <h2>Addresses</h2>
    <select bind:value={universe} aria-label="Patch universe">
      {#each show.universes as u (u.id)}
        <option value={u.id}>{u.id}: {u.name}</option>
      {/each}
    </select>
    <span class="muted small">Drag a fixture to another address: on free channels it moves, on another fixture the two swap.</span>
  </div>
  <div class="status" role={refused || message ? 'alert' : 'status'} class:bad={refused || message}>
    {#if refused}{refused}
    {:else if message}{message}
    {:else if moves.length === 2}Swap {fixtures.get(moves[0]!.fixture)?.name} and {fixtures.get(moves[1]!.fixture)?.name}.
    {:else if moves.length === 1}{fixtures.get(moves[0]!.fixture)?.name} → {moves[0]!.address}.
    {:else if held && !held.dragging}Click where {fixtures.get(held.fixture)?.name} should start (Esc to cancel).
    {:else}&nbsp;{/if}
  </div>
  <div class="cells" role="grid" aria-label="Patch grid">
    {#each map as c, i (i)}
      {@const address = i + 1}
      {@const land = landing.get(address)}
      {@const lf = land ? fixtures.get(land.fixture) : undefined}
      <div
        class="cell"
        class:patched={c}
        class:start={c?.offset === 0}
        class:leaving={c && moving.has(c.fixture) && !land}
        class:held={c && held?.fixture === c.fixture}
        class:land={land}
        class:landstart={land?.start}
        class:blocked={blocked.has(address)}
        style="--band:{c ? band(c.fixture_index) : 'transparent'}; --land:{lf ? band(lf.index) : 'transparent'}; --span:{land ? (lf?.size ?? 1) : c ? (fixtures.get(c.fixture)?.size ?? 1) : 1}"
        role="gridcell"
        tabindex="-1"
        data-address={address}
        aria-label={c ? `${c.fixture_name} channel ${c.offset + 1}` : `Address ${address}`}
        title="{address}: {c ? `${c.fixture_name} — ${c.channel_name}` : 'free'}"
        draggable={c ? 'true' : 'false'}
        ondragstart={(e) => { grab(address, true); e.dataTransfer?.setData('text/plain', String(address)); }}
        ondragend={() => { held = null; over = null; }}
        ondragover={(e) => { if (held) { e.preventDefault(); over = address; } }}
        ondrop={(e) => { e.preventDefault(); drop(address); }}
        onmouseenter={() => { if (held && !held.dragging) over = address; }}
        onclick={() => click(address)}
        onkeydown={(e) => { if (e.key === 'Enter') click(address); }}
      >
        <!-- The same elements whatever the preview shows: a drop on a node
             replaced during the drag would never arrive. -->
        <span class="addr">{address}</span>
        <span class="name">{land ? (land.start ? lf?.name : '') : c?.offset === 0 ? c.fixture_name : ''}</span>
        <span class="ch">{land ? '' : (c?.channel_name ?? '')}</span>
      </div>
    {/each}
  </div>
</section>

<style>
  .patch { min-width: 0; }
  .bar { gap: 10px; flex-wrap: wrap; }
  .bar h2 { margin: 0; }
  .small { font-size: 12px; }
  .status { min-height: 20px; font-size: 13px; color: var(--muted); }
  .status.bad { color: var(--danger, #e5534b); font-weight: 600; }
  .cells { display: grid; grid-template-columns: repeat(auto-fill, minmax(58px, 1fr)); gap: 3px; user-select: none; }
  .cell { position: relative; min-height: 44px; background: var(--panel-2); border-radius: 3px; padding: 2px 4px; display: flex; flex-direction: column; border-top: 4px solid var(--band); overflow: hidden; font-variant-numeric: tabular-nums; }
  .cell.patched { background: color-mix(in srgb, var(--band) 18%, var(--panel-2)); cursor: grab; }
  .cell.start { box-shadow: inset 3px 0 0 var(--band); }
  .cell.held { outline: 2px solid var(--warn); outline-offset: -2px; }
  .cell.leaving { opacity: 0.35; }
  .cell.land { background: color-mix(in srgb, var(--land) 45%, var(--panel-2)); border-top-color: var(--land); outline: 2px dashed var(--land); outline-offset: -2px; opacity: 1; }
  .cell.blocked { background: color-mix(in srgb, var(--danger, #e5534b) 40%, var(--panel-2)); outline: 2px solid var(--danger, #e5534b); outline-offset: -2px; }
  .addr { font-size: 10px; color: var(--muted); }
  /* The name of a fixture runs over its own channels (never into the next fixture);
     the grid clips it at the end of a row. */
  .cells { overflow: hidden; }
  .cell.start, .cell.land { overflow: visible; z-index: 1; }
  .cell.start, .cell.landstart { z-index: 2; }
  .name { pointer-events: none; font-size: 10px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-height: 12px; width: calc(var(--span) * (100% + 11px) - 11px); }
  .ch { font-size: 9px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
</style>
