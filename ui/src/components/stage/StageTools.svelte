<script lang="ts">
  // The layout tools of the stage panel: what is selected, the groups and the
  // fixtures not on the plan yet. Each button sends ONE command (one undo step).
  import { app, pref, run, setPref } from '../../lib/app.svelte';
  import { groupLayout } from '../../lib/core';
  import { editCommand, placeGroupCommand, placeRowCommand, unplaceCommand, unplacedFixtures, newPlacement } from '../../lib/stageLayout';

  let {
    selected,
    editable,
    snap = $bindable(),
    plan,
  }: { selected: ReadonlySet<number>; editable: boolean; snap: number; plan: { w: number; d: number } } = $props();

  const show = $derived(app.s.show);
  const unplaced = $derived(show ? unplacedFixtures(show) : []);
  const placedSelection = $derived(show ? show.stage.fixtures.filter((p) => selected.has(p.fixture)) : []);
  const first = $derived(placedSelection[0]);
  let groupId = $state<number | ''>('');
  let spacing = $state(pref<number>('stage.spacing', 1.5));
  $effect(() => setPref('stage.spacing', spacing));

  const send = (c: Parameters<typeof run>[0] | null) => (c ? run(c) : Promise.resolve(false));

  function placeGroup() {
    const g = show?.groups.find((x) => x.id === groupId);
    if (!show || !g) return;
    const lay = groupLayout(show, g);
    // Centred on the plan.
    const start = { x: Math.max(0, (plan.w - (lay.width - 1) * spacing) / 2), y: Math.max(0, (plan.d - (lay.height - 1) * spacing) / 2) };
    void send(placeGroupCommand(show, g, lay, start, spacing));
  }
  const num = (e: Event) => Number((e.currentTarget as HTMLInputElement).value);
</script>

<div class="tools" aria-label="Stage layout tools">
  <label>Snap
    <select bind:value={snap} aria-label="Snap to grid">
      <option value={0}>Off</option>
      <option value={0.25}>0.25 m</option>
      <option value={0.5}>0.5 m</option>
      <option value={1}>1 m</option>
    </select>
  </label>
  {#if editable}
    <span class="sep"></span>
    <label>Group
      <select bind:value={groupId} aria-label="Group to place">
        <option value="">—</option>
        {#each show?.groups ?? [] as g (g.id)}<option value={g.id}>{g.name}</option>{/each}
      </select>
    </label>
    <label>Spacing
      <input type="number" min="0.1" step="0.1" bind:value={spacing} aria-label="Spacing in metres" />
    </label>
    <button disabled={groupId === ''} onclick={placeGroup}>Place group</button>
    {#if unplaced.length}
      <button onclick={() => send(placeRowCommand(unplaced.map((u) => u.id), plan, spacing))}>Place all ({unplaced.length})</button>
    {/if}
    <!-- Always there, disabled with nothing selected: a row that came and went would resize
         the stage above, and move the fixtures away from under the pointer at each click. -->
    <span class="sep"></span>
    <label>Height
      <input type="number" min="0" step="0.5" value={first?.height_m ?? ''} disabled={!first} aria-label="Height in metres" onchange={(e) => show && send(editCommand(show, selected, { height_m: num(e) }))} />
    </label>
    <label>Rotation
      <input type="number" step="15" value={first?.rotation_deg ?? ''} disabled={!first} aria-label="Rotation in degrees" onchange={(e) => show && send(editCommand(show, selected, { rotation_deg: num(e) }))} />
    </label>
    <label>Pitch
      <input type="number" step="15" value={first?.pitch_deg ?? ''} disabled={!first} aria-label="Pitch in degrees" onchange={(e) => show && send(editCommand(show, selected, { pitch_deg: num(e) }))} />
    </label>
    <label>Roll
      <input type="number" step="15" value={first?.roll_deg ?? ''} disabled={!first} aria-label="Roll in degrees" onchange={(e) => show && send(editCommand(show, selected, { roll_deg: num(e) }))} />
    </label>
    <label>Mount
      <select value={first?.mount ?? ''} disabled={!first} aria-label="Mount" onchange={(e) => show && send(editCommand(show, selected, { mount: (e.currentTarget as HTMLSelectElement).value as 'Hung' | 'Standing' }))}>
        {#if !first}<option value=""></option>{/if}
        <option value="Hung">Hung</option>
        <option value="Standing">Standing</option>
      </select>
    </label>
    <button disabled={!first} onclick={() => send(unplaceCommand(selected))}>Remove from stage</button>
  {/if}
</div>
{#if unplaced.length}
  <div class="unplaced" aria-label="Fixtures not on the stage">
    <span class="muted">Not on stage:</span>
    {#each unplaced as u (u.id)}
      {#if editable}
        <button class="chip" title="Put it on the plan" onclick={() => show && send({ type: 'place_fixtures', placements: [newPlacement(u.id, plan.w / 2, plan.d / 2)] })}>{u.name}</button>
      {:else}
        <span class="chip">{u.name}</span>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .tools, .unplaced { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; padding: 6px 2px 0; font-size: 12px; }
  .tools label { display: flex; align-items: center; gap: 4px; color: var(--muted); }
  .tools input[type='number'] { width: 64px; }
  .sep { width: 1px; align-self: stretch; background: var(--border); }
  .muted { color: var(--muted); }
  .chip { padding: 2px 8px; font-size: 12px; }
</style>
