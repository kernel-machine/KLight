<script lang="ts">
  // Groups: a matrix where heads are dragged to set position and order
  // (order = row by row). Click a head then a cell also works (touch).
  import Icon from '../Icon.svelte';
  import { app, run } from '../../lib/app.svelte';
  import { groupColor, groupWithFixtures, headCount, moveInGrid } from '../../lib/show';
  import { arrangeGroup, gridError, resizeGrid } from '../../lib/core';
  import type { FixtureGroup } from '../../lib/protocol';

  let { selected, groupId, onclose }: { selected: Set<number>; groupId: number; onclose: () => void } = $props();
  const show = $derived(app.s.show!);
  let dragging = $state<number | null>(null);
  let picked = $state<number | null>(null);
  /** Why the last grid change or arrange was refused (a grid too small for the group). */
  let gridProblem = $state<string | null>(null);
  /** Largest grid side the inputs accept. */
  const MAX_SIDE = 64;

  const raw = $derived(show.groups.find((g) => g.id === groupId));
  /** Group with every member inside the grid (older shows may lack positions). */
  const group = $derived.by(() => {
    if (!raw) return undefined;
    const w = raw.grid_width || raw.members.length || 1;
    const h = raw.grid_height || 1;
    const ok = raw.members.every((m) => m.grid && m.grid.x < w && m.grid.y < h);
    return ok && raw.grid_width ? raw : resizeGrid(raw, w, h);
  });
  const color = $derived(group ? groupColor(show, group.id) : 'var(--accent)');

  function save(g: FixtureGroup) {
    gridProblem = null;
    run({ type: 'set_group', group: g });
  }

  /**
   * Sets one side of the grid from its input, or refuses (and says why) a side outside
   * 1–64 or a grid with fewer cells than heads, putting the input back.
   * The range is checked here: the core takes the sides as u16 and would wrap 65540 to 4.
   */
  function resize(input: HTMLInputElement, side: 'width' | 'height') {
    if (!group) return;
    const n = input.valueAsNumber;
    const width = side === 'width' ? n : group.grid_width;
    const height = side === 'height' ? n : group.grid_height;
    const problem = !Number.isInteger(n) || n < 1 || n > MAX_SIDE
      ? `The grid ${side} must be a whole number from 1 to ${MAX_SIDE}`
      : gridError(group.members.length, width, height);
    if (problem) {
      gridProblem = problem;
      input.value = String(side === 'width' ? group.grid_width : group.grid_height);
      return;
    }
    save(resizeGrid(group, width, height));
  }

  /** Places every head row by row in patch order (universe, address, head). */
  function arrange() {
    if (!group) return;
    const r = arrangeGroup(show, group, group.grid_width, group.grid_height);
    if ('error' in r) gridProblem = r.error;
    else save(r.group);
  }

  function drop(x: number, y: number) {
    const from = dragging ?? picked;
    dragging = null;
    picked = null;
    if (group && from !== null) save(moveInGrid(group, from, { x, y }));
  }

  function memberAt(x: number, y: number) {
    return group?.members.findIndex((m) => m.grid?.x === x && m.grid?.y === y) ?? -1;
  }

  function label(i: number) {
    const m = group?.members[i];
    if (!m) return '';
    const f = show.fixtures.find((x) => x.id === m.fixture);
    const heads = f ? headCount(show, f) : 1;
    return `${f?.name ?? m.fixture}${heads > 1 ? ` #${m.head + 1}` : ''}`;
  }

  /** Fixture name and, for a fixture with several heads, which head: shown on their own lines. */
  function parts(i: number) {
    const m = group?.members[i];
    if (!m) return { name: '', head: '' };
    const f = show.fixtures.find((x) => x.id === m.fixture);
    const heads = f ? headCount(show, f) : 1;
    return { name: f?.name ?? String(m.fixture), head: heads > 1 ? `Head ${m.head + 1}/${heads}` : '' };
  }

  function addSelected() {
    if (!group) return;
    const next = groupWithFixtures(show, group, [...selected]);
    if (next !== group) save(next);
  }

  function removeMember(i: number) {
    if (group) save({ ...group, members: group.members.filter((_, j) => j !== i) });
  }
</script>

{#if group}
<section class="panel col">
  <div class="row">
    <h2>Group: {group.name}</h2>
    <span class="spacer"></span>
    <button onclick={onclose}>Close</button>
  </div>

    <div class="row">
      <input value={group.name} aria-label="Group name" onchange={(e) => save({ ...group, name: e.currentTarget.value })} />
      <label class="row">Grid
        <input type="number" min="1" max={MAX_SIDE} value={group.grid_width} aria-label="Grid width" style="width:64px" onchange={(e) => resize(e.currentTarget, 'width')} />
        ×
        <input type="number" min="1" max={MAX_SIDE} value={group.grid_height} aria-label="Grid height" style="width:64px" onchange={(e) => resize(e.currentTarget, 'height')} />
      </label>
      <button title="Place the heads row by row in patch order (universe, address, head)" onclick={arrange}>Arrange</button>
      <button disabled={!selected.size} onclick={addSelected}>Add selected</button>
      <button class="danger" onclick={async () => { if (await run({ type: 'remove_group', id: group.id })) onclose(); }}>Delete group</button>
    </div>
    {#if gridProblem}<p class="problem small" role="alert">{gridProblem}</p>{/if}
    <p class="muted small">Drag heads to reorder them: the order (number) follows the grid row by row and drives chases, fans and effect phase.</p>
    <div class="matrix" style="--w:{group.grid_width}; --gc:{color}" role="grid" aria-label="Group matrix">
      {#each Array.from({ length: group.grid_width * group.grid_height }, (_, k) => k) as k (k)}
        {@const x = k % group.grid_width}
        {@const y = Math.floor(k / group.grid_width)}
        {@const i = memberAt(x, y)}
        <div
          class="cell"
          class:target={dragging !== null || picked !== null}
          role="gridcell"
          tabindex="-1"
          ondragover={(e) => e.preventDefault()}
          ondrop={(e) => { e.preventDefault(); drop(x, y); }}
          onclick={() => { if (picked !== null && picked !== i) drop(x, y); }}
          onkeydown={() => {}}
        >
          {#if i >= 0}
            {@const p = parts(i)}
            <div
              class="tile"
              class:picked={picked === i}
              draggable="true"
              role="button"
              tabindex="0"
              aria-label="Head {label(i)}"
              ondragstart={(e) => { dragging = i; e.dataTransfer?.setData('text/plain', String(i)); }}
              ondragend={() => (dragging = null)}
              onclick={(e) => { e.stopPropagation(); picked = picked === i ? null : i; }}
              onkeydown={(e) => { if (e.key === 'Enter') picked = picked === i ? null : i; }}
            >
              <span class="order">{i + 1}</span>
              <span class="name" title={label(i)}>{p.name}</span>
              {#if p.head}<span class="head">{p.head}</span>{/if}
              <button class="rm" aria-label="Remove {label(i)}" onclick={(e) => { e.stopPropagation(); removeMember(i); }}><Icon name="x" /></button>
            </div>
          {/if}
        </div>
      {/each}
    </div>
</section>
{/if}

<style>
  .spacer { flex: 1; }
  .small { font-size: 12px; margin: 0; }
  .problem { color: var(--danger-text); font-weight: 600; }
  .matrix { display: grid; grid-template-columns: repeat(var(--w), minmax(104px, 1fr)); gap: 6px; overflow-x: auto; }
  .cell { min-height: 64px; border: 1px dashed var(--border); border-radius: var(--radius); display: flex; }
  .cell.target { border-color: var(--accent); }
  /* min-width: 0 lets the tile shrink to its cell: a flex item is otherwise as wide as its
     unbreakable label, and spills over the next cell instead of ellipsizing it. */
  .tile { flex: 1; min-width: 0; position: relative; background: color-mix(in srgb, var(--gc) 25%, var(--panel-2)); border: 2px solid var(--gc); border-radius: var(--radius); padding: 4px; cursor: grab; display: flex; flex-direction: column; justify-content: center; align-items: center; user-select: none; }
  .tile.picked { outline: 3px solid var(--warn); }
  .order { font-weight: 800; font-size: 16px; }
  /* The name wraps instead of being cut: what tells fixtures apart ("Bar 10 1" / "Bar 10 2")
     is usually at its end. Very long names keep 3 lines; the full name is in the tooltip. */
  .name { font-size: 11px; line-height: 1.25; text-align: center; max-width: 100%; overflow-wrap: anywhere;
    display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden; }
  .head { font-size: 11px; font-weight: 700; white-space: nowrap; }
  .rm { position: absolute; top: 2px; right: 2px; padding: 0 5px; font-size: 11px; line-height: 16px; }
</style>
