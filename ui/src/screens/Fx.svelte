<script lang="ts">
  // Functions: scenes, chasers, cue lists, effects, collections, palettes.
  import Icon from '../components/Icon.svelte';
  import { app, run } from '../lib/app.svelte';
  import { chaserStepTypes, collectionMemberTypes, colorSequence, copyName, colorToHex, hexToColor, maxSequenceColors, nextId } from '../lib/show';
  import type { Function as Fn, FunctionKind, SceneValue } from '../lib/protocol';
  import SceneEditor from '../components/SceneEditor.svelte';
  import MovementEditor from '../components/MovementEditor.svelte';
  import MatrixEditor from '../components/MatrixEditor.svelte';
  import FunctionTree from '../components/FunctionTree.svelte';
  import ChaserEditor from '../components/ChaserEditor.svelte';
  import CollectionEditor from '../components/CollectionEditor.svelte';
  import CueListEditor from '../components/CueListEditor.svelte';

  const show = $derived(app.s.show!);
  const active = $derived(new Map((app.s.runtime?.state.active ?? []).map((a) => [a.id, a])));
  let selectedId = $state<number | null>(null);
  const selected = $derived(show.functions.find((f) => f.id === selectedId) ?? null);
  /** Chaser or collection whose "add" dialog is open. */
  let picking = $state<number | null>(null);

  function kindLabel(k: FunctionKind['type']) {
    return { scene: 'Scene', chaser: 'Chaser', cue_list: 'Cue list', movement_effect: 'Movement', matrix_effect: 'Matrix', collection: 'Collection' }[k];
  }

  function save(f: Fn) {
    return run({ type: 'set_function', function: f });
  }

  let duplicating = false;
  /** A new scene like this one, in the same folder, which opens. */
  async function duplicate(f: Fn) {
    if (duplicating) return; // a second click would take the same id
    duplicating = true;
    try {
      const id = nextId(show.functions);
      const name = copyName(f.name, show.functions.map((x) => x.name));
      if (await save({ ...f, id, name })) selectedId = id;
    } finally {
      duplicating = false;
    }
  }

  async function create(type: FunctionKind['type'], folder: number | null = null) {
    const id = nextId(show.functions);
    const firstGroup = show.groups[0]?.id ?? 0;
    const kinds: Record<FunctionKind['type'], FunctionKind> = {
      scene: { type: 'scene', members: [], new_members_follow: true, values: [], timing: { delay: { ms: 0 }, fade_in: { ms: 0 }, fade_out: { ms: 0 } }, spread: { type: 'none' }, attribute_timing: [] },
      chaser: { type: 'chaser', steps: [], hold: { beats: 1 }, fade: { ms: 0 }, direction: 'Forward', run_mode: 'Loop', advance: 'timed', shuffle: false, on_beat: false },
      cue_list: { type: 'cue_list', cues: [], move_in_black: true },
      movement_effect: { type: 'movement_effect', group: firstGroup, shape: { type: 'circle' }, center_pan: 0, center_tilt: 0, width: 60, height: 30, period: { beats: 4 }, phase_spread: 0, direction: 'Forward', rotation: 0, mirror: 'none', run_mode: 'Loop', relative: false, area: null, fade_in: { ms: 0 }, fade_out: { ms: 0 } },
      matrix_effect: { type: 'matrix_effect', group: firstGroup, algorithm: { type: 'chase', color: hexToColor('#ff0000'), background: hexToColor('#000000'), width: 1, tail: 0 }, step: { beats: 1 }, direction: 'Forward', axis: 'horizontal', controls: 'color', run_mode: 'Loop', fade_in: { ms: 0 }, fade_out: { ms: 0 } },
      collection: { type: 'collection', functions: [] },
    };
    if (!(await save({ id, name: `${kindLabel(type)} ${id}`, kind: kinds[type], folder }))) return;
    selectedId = id;
    // A new chaser or collection starts by asking for what it plays.
    const inside = type === 'chaser' ? chaserStepTypes() : type === 'collection' ? collectionMemberTypes() : null;
    if (inside && show.functions.some((f) => inside.includes(f.kind.type))) picking = id;
  }

  // Color sequence: one scene per color, for a group. The colors come from the core.
  const maxColors = maxSequenceColors();
  let seqGroup = $state<number | null>(null);
  let seqCount = $state(3);
  let seqBusy = $state(false);
  const seqGroupId = $derived(show.groups.some((g) => g.id === seqGroup) ? seqGroup : (show.groups[0]?.id ?? null));
  const seqN = $derived(Math.min(maxColors, Math.max(1, Math.floor(Number.isFinite(seqCount) ? seqCount : 1))));
  const seqPreview = $derived(colorSequence(seqN));

  async function generateColorScenes() {
    const group = show.groups.find((g) => g.id === seqGroupId);
    if (!group || seqBusy) return;
    seqBusy = true;
    try {
      const folder = nextId(show.function_folders);
      if (!(await run({ type: 'set_function_folder', folder: { id: folder, category: 'scene', name: `${group.name} colors`, parent: null } }))) return;
      const first = nextId(show.functions);
      const target = { type: 'group', id: group.id } as const;
      for (const [i, c] of seqPreview.entries()) {
        const values: SceneValue[] = [
          { target, value: { type: 'explicit', value: { type: 'color', color: c.color } } },
        ];
        const kind: FunctionKind = { type: 'scene', members: [target], new_members_follow: true, values, timing: { delay: { ms: 0 }, fade_in: { ms: 0 }, fade_out: { ms: 0 } }, spread: { type: 'none' }, attribute_timing: [] };
        if (!(await save({ id: first + i, name: c.name, kind, folder }))) return;
      }
    } finally {
      seqBusy = false;
    }
  }

</script>

<div class="fx">
  <section class="panel list">
    <h2>Functions</h2>
    <FunctionTree {selectedId} onselect={(id) => { selectedId = id; picking = null; }} oncreate={(category, folder) => create(category, folder)} />
    <details class="seq">
      <summary>Color sequence</summary>
    {#if show.groups.length}
      <div class="row">
        <select aria-label="Group" value={seqGroupId} onchange={(e) => (seqGroup = Number(e.currentTarget.value))}>
          {#each show.groups as g (g.id)}<option value={g.id}>{g.name}</option>{/each}
        </select>
        <label class="row">Colors
          <input type="number" min="1" max={maxColors} step="1" style="width: 5em" bind:value={seqCount} />
        </label>
        <button class="primary" disabled={seqBusy} onclick={generateColorScenes}>Create {seqN} scene{seqN === 1 ? '' : 's'}</button>
      </div>
      <div class="row swatches">
        {#each seqPreview as c (c.name)}
          <span class="swatch" title={c.name}><i style="background:{colorToHex(c.color)}"></i>{c.name}</span>
        {/each}
      </div>
      <span class="muted">Up to {maxColors} colors. One scene per color, in a folder, setting only the color.</span>
    {:else}<span class="muted">Create a fixture group first.</span>{/if}
    </details>
    <h3>Palettes</h3>
    {#each show.palettes as p (p.id)}
      <div class="row"><span>{p.name}</span><span class="badge">{p.kind}</span><span class="muted">{p.per_fixture.length} fixtures</span>
        <button aria-label="Remove palette {p.name}" title="Remove" onclick={() => run({ type: 'remove_palette', id: p.id })}><Icon name="x" /></button></div>
    {:else}<span class="muted">Create palettes from the Simple Desk.</span>{/each}
  </section>

  <section class="panel editor">
    {#if !selected}
      <span class="muted">Select a function to edit it.</span>
    {:else}
      {@const f = selected}
      <!-- Every editor but the collection's has its own header (test, menu). -->
      {#if f.kind.type === 'collection'}
      <div class="row">
        <input value={f.name} onchange={(e) => save({ ...f, name: e.currentTarget.value })} />
        <span class="badge">{kindLabel(f.kind.type)}</span>
        <button class="danger" onclick={() => { run({ type: 'remove_function', id: f.id }); selectedId = null; }}>Delete</button>
      </div>
      {/if}

      {#if f.kind.type === 'scene'}
        {@const k = f.kind}
        <SceneEditor
          {f}
          scene={k}
          running={active.has(f.id)}
          onrun={(start) => run(start ? { type: 'start_function', id: f.id } : { type: 'stop_function', id: f.id })}
          onduplicate={() => duplicate(f)}
          ondelete={() => { run({ type: 'remove_function', id: f.id }); selectedId = null; }}
        />
      {:else if f.kind.type === 'chaser'}
        <ChaserEditor
          {f}
          chaser={f.kind}
          bind:picking
          onduplicate={() => duplicate(f)}
          ondelete={() => { run({ type: 'remove_function', id: f.id }); selectedId = null; }}
        />
      {:else if f.kind.type === 'collection'}
        <CollectionEditor {f} collection={f.kind} bind:picking />
      {:else if f.kind.type === 'cue_list'}
        <CueListEditor
          {f}
          list={f.kind}
          onduplicate={() => duplicate(f)}
          ondelete={() => { run({ type: 'remove_function', id: f.id }); selectedId = null; }}
        />
      {:else if f.kind.type === 'movement_effect'}
        <MovementEditor
          {f}
          onduplicate={() => duplicate(f)}
          ondelete={() => { run({ type: 'remove_function', id: f.id }); selectedId = null; }}
        />
      {:else if f.kind.type === 'matrix_effect'}
        <MatrixEditor
          {f}
          onduplicate={() => duplicate(f)}
          ondelete={() => { run({ type: 'remove_function', id: f.id }); selectedId = null; }}
        />
      {/if}
    {/if}
  </section>
</div>

<style>
  .fx { display: grid; grid-template-columns: minmax(280px, 1fr) minmax(0, 2fr); gap: 12px; height: 100%; min-height: 0; }
  .list { min-height: 0; overflow-y: auto; }
  @media (max-width: 900px) {
    .fx { grid-template-columns: minmax(0, 1fr); height: auto; }
    .list { overflow: visible; }
  }
  /* A wide row of faders scrolls inside the editor instead of widening it. */
  .editor { min-width: 0; }
  .seq { margin-top: 12px; }
  .seq summary { cursor: pointer; font-weight: 600; margin-bottom: 8px; }
  .swatches { flex-wrap: wrap; gap: 6px; }
  .swatch { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; }
  .swatch i { width: 12px; height: 12px; border-radius: 3px; border: 1px solid var(--border); }
</style>
