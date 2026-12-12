<script lang="ts">
  // Universes and their fixtures on the left; details, patching and groups on the right.
  import { app, client, notify, pref, run, setPref } from '../lib/app.svelte';
  import { askText } from '../lib/dialogs.svelte';
  import { headCount, nextId } from '../lib/show';
  import { highlightValues } from '../lib/highlight';
  import { livePreview } from '../lib/livePreview';
  import type { FixtureGroup } from '../lib/protocol';
  import UniverseTree from '../components/fixtures/UniverseTree.svelte';
  import FixtureDetails from '../components/fixtures/FixtureDetails.svelte';
  import AddFixtures from '../components/fixtures/AddFixtures.svelte';
  import GroupEditor from '../components/fixtures/GroupEditor.svelte';
  import PatchGrid from '../components/fixtures/PatchGrid.svelte';

  const show = $derived(app.s.show!);
  let selected = $state<Set<number>>(new Set());
  let focused = $state<number | null>(null);
  let selectedGroup = $state<number | null>(null);
  /** Fixtures highlighted on stage (see below). */
  let lit = $state<number[]>([]);
  const focusedUniverse = $derived(show.fixtures.find((f) => f.id === focused)?.universe ?? show.universes[0]?.id ?? 1);
  // The fixture tree, or the 512 addresses of a universe to move fixtures on.
  let screen = $state(pref<'fixtures' | 'addresses'>('fixturesView', 'fixtures'));
  $effect(() => setPref('fixturesView', screen));
  let gridUniverse = $state(app.s.show?.universes[0]?.id ?? 1);
  const views = [
    { id: 'fixtures', label: 'Fixtures' },
    { id: 'addresses', label: 'Addresses' },
  ] as const;
  const warnings = $derived((app.s.runtime?.warnings ?? []).filter((w) => w.includes('conflict') || w.includes('skipped')));

  // Forget fixtures that no longer exist (unpatched, universe removed).
  $effect(() => {
    const ids = new Set(show.fixtures.map((f) => f.id));
    if ([...selected].some((id) => !ids.has(id))) selected = new Set([...selected].filter((id) => ids.has(id)));
    if (focused !== null && !ids.has(focused)) focused = null;
    if (selectedGroup !== null && !show.groups.some((g) => g.id === selectedGroup)) selectedGroup = null;
    // A new fixture can take a removed one's id: it must not come up lit.
    if (lit.some((id) => !ids.has(id))) lit = lit.filter((id) => ids.has(id));
  });

  // Highlight: lights a fixture at full, in white, to find it on stage. Only in
  // Design mode with full access, like the scene editor's; it stores nothing.
  const canLight = $derived(app.s.connection === 'connected' && app.s.permission === 'full' && app.s.runtime?.state.mode === 'Design');
  const toggleLit = (id: number) => (lit = lit.includes(id) ? lit.filter((x) => x !== id) : [...lit, id]);
  let failed = false;
  const preview = livePreview((command) => {
    // Without a connection there is nothing to tell: the engine drops a
    // preview that is not renewed.
    if (app.s.connection !== 'connected') return;
    client.command(command).catch((e: Error) => {
      // Told once: it is sent over and over.
      if (!failed) notify(`Highlight: ${e.message}`, 'error');
      failed = true;
    });
  });
  $effect(() => {
    const ids = canLight ? lit.filter((id) => show.fixtures.some((f) => f.id === id)) : [];
    if (ids.length) preview.show(highlightValues(show, ids), ids.map((id) => ({ type: 'fixture' as const, id })));
    else preview.stop();
  });
  // Leaving the screen gives the lights back.
  $effect(() => () => preview.stop());

  function toggle(id: number) {
    const s = new Set(selected);
    if (s.has(id)) s.delete(id);
    else s.add(id);
    selected = s;
  }

  async function createGroup() {
    const fixtures = show.fixtures.filter((f) => selected.has(f.id)).sort((a, b) => a.universe - b.universe || a.address - b.address);
    if (!fixtures.length) return;
    const name = await askText('New group', { label: 'Group name', value: `Group ${nextId(show.groups)}` });
    if (!name) return;
    const heads = fixtures.flatMap((f) => Array.from({ length: headCount(show, f) }, (_, head) => ({ fixture: f.id, head })));
    const width = heads.length <= 8 ? heads.length : Math.ceil(Math.sqrt(heads.length));
    const group: FixtureGroup = {
      id: nextId(show.groups),
      name,
      members: heads.map((m, i) => ({ ...m, grid: { x: i % width, y: Math.floor(i / width) } })),
      grid_width: width,
      grid_height: Math.ceil(heads.length / width),
    };
    if (await run({ type: 'set_group', group })) {
      selected = new Set();
      selectedGroup = group.id;
    }
  }
</script>

<div class="col screen">
<div class="tabs" role="tablist" aria-label="Fixtures view">
  {#each views as v (v.id)}
    <button role="tab" aria-selected={screen === v.id} class:active={screen === v.id} onclick={() => { if (v.id === 'addresses') gridUniverse = focusedUniverse; screen = v.id; }}>{v.label}</button>
  {/each}
</div>
{#if screen === 'addresses'}
  {#each warnings as w}<div class="badge warn">{w}</div>{/each}
  <PatchGrid bind:universe={gridUniverse} />
{:else}
<div class="layout">
  <UniverseTree
    {selected}
    {focused}
    {selectedGroup}
    ontoggle={toggle}
    onfocus={(id) => (focused = focused === id ? null : id)}
    onselectgroup={(id) => (selectedGroup = id)}
    {lit}
    {canLight}
    onlight={toggleLit}
    oncreategroup={createGroup}
  />
  <div class="col right">
    {#each warnings as w}<div class="badge warn">{w}</div>{/each}
    {#if focused !== null}
      <FixtureDetails id={focused} onclose={() => (focused = null)} />
    {/if}
    {#if selectedGroup !== null}
      <!-- Keyed: the editor's picked head and error belong to one group, not to the next one opened. -->
      {#key selectedGroup}
        <GroupEditor {selected} groupId={selectedGroup} onclose={() => (selectedGroup = null)} />
      {/key}
    {/if}
    <AddFixtures defaultUniverse={focusedUniverse} />
  </div>
</div>
{/if}
</div>

<style>
  .screen { gap: 10px; }
  .tabs { display: flex; align-self: flex-start; padding: 3px; border: 1px solid var(--border); border-radius: var(--radius); background: var(--panel); }
  .tabs button { border: none; background: none; padding: 4px 12px; font-weight: 600; color: var(--muted); }
  .tabs button.active { background: var(--panel-2); color: var(--text); box-shadow: 0 0 0 1px var(--border); }
  .layout { display: grid; grid-template-columns: minmax(300px, 380px) 1fr; gap: 12px; align-items: start; }
  @media (max-width: 900px) { .layout { grid-template-columns: 1fr; } }
  .right { min-width: 0; }
</style>
