<script lang="ts">
  // Functions listed by type, each type with its own nestable folders.
  // Drag functions and folders onto a folder (or a type header) to move them.
  // Ctrl/⌘-click and Shift-click pick several functions: they are deleted or
  // moved into a folder together.
  import Icon from './Icon.svelte';
  import { untrack } from 'svelte';
  import { app, pref, run, setPref } from '../lib/app.svelte';
  import { askConfirm, askText } from '../lib/dialogs.svelte';
  import { FUNCTION_CATEGORIES, foldersIn as foldersOf, functionsIn as functionsOf, nextId } from '../lib/show';
  import { folderPath, movesSomething, moveTargets, pick, pickMode, shownPicks, type PickMode } from '../lib/fxSelection';
  import FunctionIcon from './FunctionIcon.svelte';
  import { functionLocked, isDetached } from '../lib/sandbox';
  import { followLive } from '../lib/sandboxActions';
  import type { Function as Fn, FunctionCategory, FunctionFolder } from '../lib/protocol';

  let {
    selectedId,
    onselect,
    oncreate,
  }: {
    selectedId: number | null;
    onselect: (id: number) => void;
    oncreate: (category: FunctionCategory, folder: number | null) => void;
  } = $props();

  const show = $derived(app.s.show!);
  const active = $derived(new Map((app.s.runtime?.state.active ?? []).map((a) => [a.id, a])));

  const CATEGORIES = FUNCTION_CATEGORIES;
  /** Types with something in them (functions or folders): empty types are hidden. */
  const visibleCategories = $derived(
    CATEGORIES.filter((c) => show.functions.some((f) => f.kind.type === c.id) || show.function_folders.some((f) => f.category === c.id)),
  );

  // Collapsed types and folders are a local preference of this client.
  let collapsed = $state<Set<string>>(new Set(pref<string[]>('fx.collapsed', [])));
  $effect(() => setPref('fx.collapsed', [...collapsed]));
  function toggle(key: string) {
    const s = new Set(collapsed);
    if (s.has(key)) s.delete(key);
    else s.add(key);
    collapsed = s;
  }

  const categoryOf = (f: Fn): FunctionCategory => f.kind.type;
  const foldersIn = (category: FunctionCategory, parent: number | null) => foldersOf(show, category, parent);
  const functionsIn = (category: FunctionCategory, folder: number | null) => functionsOf(show, category, folder);

  /** Number of functions in a folder, subfolders included. */
  function countIn(folder: FunctionFolder): number {
    const sub = show.function_folders.filter((f) => f.parent === folder.id);
    return show.functions.filter((f) => f.folder === folder.id).length + sub.reduce((n, f) => n + countIn(f), 0);
  }

  async function newFolder(category: FunctionCategory, parent: number | null) {
    const name = await askText('New folder', { label: 'Folder name', value: 'New folder' });
    if (!name) return;
    const folder: FunctionFolder = { id: nextId(show.function_folders), category, name, parent };
    await run({ type: 'set_function_folder', folder });
    collapsed = new Set([...collapsed].filter((k) => k !== `c:${category}` && k !== `f:${parent}`));
  }

  async function renameFolder(folder: FunctionFolder) {
    const name = await askText('Rename folder', { label: 'Folder name', value: folder.name });
    if (name) run({ type: 'set_function_folder', folder: { ...folder, name } });
  }

  async function deleteFolder(folder: FunctionFolder) {
    const n = countIn(folder);
    const msg = n ? `Delete folder "${folder.name}"? Its ${n} function${n === 1 ? '' : 's'} move up one level.` : `Delete folder "${folder.name}"?`;
    if (await askConfirm(msg, { title: 'Delete folder', okLabel: 'Delete' })) run({ type: 'remove_function_folder', id: folder.id });
  }

  // ---- several functions picked together
  let picks = $state<Set<number>>(new Set());
  let anchor = $state<number | null>(null);
  /** The functions as the tree shows them, top to bottom: a Shift range runs over these. */
  const shownOrder = $derived.by(() => {
    const out: number[] = [];
    const walk = (category: FunctionCategory, folder: number | null) => {
      for (const sub of foldersIn(category, folder)) if (!collapsed.has(`f:${sub.id}`)) walk(category, sub.id);
      for (const f of functionsIn(category, folder)) out.push(f.id);
    };
    for (const c of visibleCategories) if (!collapsed.has(`c:${c.id}`)) walk(c.id, null);
    return out;
  });
  /**
   * What is picked: the picked rows the tree shows (a collapsed folder hides
   * its rows from Delete and Move too), else the function being edited.
   */
  const picked = $derived.by(() => {
    const kept = shownPicks(picks, shownOrder);
    if (kept.length) return kept;
    return selectedId !== null && show.functions.some((f) => f.id === selectedId) ? [selectedId] : [];
  });
  // A function opened from elsewhere (just created, say) is picked alone.
  $effect(() => {
    const id = selectedId;
    untrack(() => {
      if (id !== null && !picks.has(id)) {
        picks = new Set([id]);
        anchor = id;
      }
    });
  });
  const pickedSet = $derived(new Set(picked));
  const pickedFunctions = $derived(show.functions.filter((f) => pickedSet.has(f.id)));
  const targets = $derived(moveTargets(show.function_folders, pickedFunctions.map(categoryOf)));

  function pickRow(f: Fn, mode: PickMode) {
    const from = anchor ?? selectedId;
    picks = pick(new Set(picked), shownOrder, from, f.id, mode);
    if (mode !== 'range') anchor = f.id;
    // The editor shows the row clicked, or another picked one if it was taken back.
    const shown = picks.has(f.id) ? f.id : [...picks][0];
    if (shown !== undefined) onselect(shown);
  }

  function clearPicks() {
    picks = selectedId === null ? new Set() : new Set([selectedId]);
  }

  async function deletePicked() {
    const ids = picked;
    const msg = `Delete ${ids.length} functions? ${pickedFunctions.map((f) => `"${f.name}"`).slice(0, 5).join(', ')}${ids.length > 5 ? '…' : ''}`;
    if (!(await askConfirm(msg, { title: 'Delete functions', okLabel: 'Delete' }))) return;
    if (await run({ type: 'remove_functions', ids })) picks = new Set();
  }

  function movePicked(folder: number | null) {
    if (movesSomething(pickedFunctions, folder)) void run({ type: 'move_functions', ids: picked, folder });
  }

  function rowKey(e: KeyboardEvent, f: Fn) {
    // Keys pressed on the row's own buttons (Start, Stop, ↺) are theirs.
    if (e.target !== e.currentTarget) return;
    if (e.key === 'Enter') pickRow(f, 'one');
    else if (e.key === ' ') {
      // Space picks from the keyboard like Ctrl-click, Shift+Space like Shift-click.
      e.preventDefault();
      pickRow(f, e.shiftKey ? 'range' : 'toggle');
    } else if (e.key === 'Escape' && picked.length > 1) clearPicks();
  }

  // ---- drag & drop
  type Drag =
    | { kind: 'function'; id: number; category: FunctionCategory }
    | { kind: 'functions'; ids: number[]; categories: FunctionCategory[] }
    | { kind: 'folder'; id: number; category: FunctionCategory };
  let drag = $state<Drag | null>(null);
  let over = $state<string | null>(null);

  /** Dragging a picked row takes every picked function along. */
  function dragOf(f: Fn): Drag {
    if (picked.length > 1 && pickedSet.has(f.id)) return { kind: 'functions', ids: picked, categories: pickedFunctions.map(categoryOf) };
    return { kind: 'function', id: f.id, category: categoryOf(f) };
  }

  function canDrop(d: Drag | null, category: FunctionCategory, target: number | null): boolean {
    if (d?.kind === 'functions') return d.categories.every((c) => c === category);
    if (!d || d.category !== category) return false;
    if (d.kind === 'folder') {
      // Not into itself or one of its descendants.
      let cursor: number | null = target;
      while (cursor !== null) {
        if (cursor === d.id) return false;
        cursor = show.function_folders.find((f) => f.id === cursor)?.parent ?? null;
      }
    }
    return true;
  }

  function drop(category: FunctionCategory, target: number | null) {
    const d = drag;
    drag = null;
    over = null;
    if (!d || !canDrop(d, category, target)) return;
    if (d.kind === 'functions') {
      const moved = show.functions.filter((f) => d.ids.includes(f.id));
      if (movesSomething(moved, target)) void run({ type: 'move_functions', ids: d.ids, folder: target });
    } else if (d.kind === 'function') {
      const f = show.functions.find((x) => x.id === d.id);
      if (f && (f.folder ?? null) !== target) run({ type: 'set_function', function: { ...f, folder: target } });
    } else {
      const folder = show.function_folders.find((x) => x.id === d.id);
      if (folder && (folder.parent ?? null) !== target) run({ type: 'set_function_folder', folder: { ...folder, parent: target } });
    }
  }

  function allow(e: DragEvent, category: FunctionCategory, target: number | null) {
    if (canDrop(drag, category, target)) {
      e.preventDefault();
      over = `${category}:${target}`;
    }
  }

  function leave(category: FunctionCategory, target: number | null) {
    if (over === `${category}:${target}`) over = null;
  }
</script>

{#snippet functionRow(f: Fn, depth: number)}
  <div
    class="row-item fn"
    class:sel={pickedSet.has(f.id)}
    class:current={picked.length > 1 && f.id === selectedId}
    style="--depth:{depth}"
    draggable="true"
    role="treeitem"
    aria-selected={pickedSet.has(f.id)}
    tabindex="0"
    ondragstart={(e) => { drag = dragOf(f); e.dataTransfer?.setData('text/plain', `f${f.id}`); }}
    ondragend={() => { drag = null; over = null; }}
    onclick={(e) => pickRow(f, pickMode(e))}
    onkeydown={(e) => rowKey(e, f)}
  >
    <span class="dot" class:on={active.has(f.id)}></span>
    <FunctionIcon {f} />
    <span class="name">{f.name}</span>
    {#if functionLocked(app.sandbox, f.id)}
      <span class="lock" title="Playing on the live: it cannot be edited in the sandbox (you can play or duplicate it)" aria-label="Cannot be edited in the sandbox"><Icon name="lock" size={12} /></span>
    {/if}
    {#if isDetached(app.sandbox, { type: 'function', id: f.id })}
      <button class="small follow" title="Played in the sandbox: it no longer follows the live. Click to follow the live again" aria-label="Follow the live again" onclick={(e) => { e.stopPropagation(); followLive({ type: 'function', id: f.id }); }}><Icon name="release" size={12} /></button>
    {/if}
    {#if active.has(f.id)}
      <button class="primary small" onclick={(e) => { e.stopPropagation(); run({ type: 'stop_function', id: f.id }); }}>Stop</button>
    {:else}
      <button class="small" onclick={(e) => { e.stopPropagation(); run({ type: 'start_function', id: f.id }); }}>Start</button>
    {/if}
  </div>
{/snippet}

{#snippet folderNode(folder: FunctionFolder, depth: number)}
  {@const key = `f:${folder.id}`}
  {@const open = !collapsed.has(key)}
  <div
    class="row-item folder"
    class:over={over === `${folder.category}:${folder.id}`}
    style="--depth:{depth}"
    draggable="true"
    role="treeitem"
    aria-expanded={open}
    aria-selected="false"
    aria-label="Folder {folder.name}"
    tabindex="0"
    ondragstart={(e) => { e.stopPropagation(); drag = { kind: 'folder', id: folder.id, category: folder.category }; e.dataTransfer?.setData('text/plain', `d${folder.id}`); }}
    ondragend={() => { drag = null; over = null; }}
    onclick={() => toggle(key)}
    onkeydown={(e) => { if (e.key === 'Enter') toggle(key); }}
    ondblclick={() => renameFolder(folder)}
    ondragover={(e) => allow(e, folder.category, folder.id)}
    ondragleave={() => leave(folder.category, folder.id)}
    ondrop={(e) => { e.preventDefault(); e.stopPropagation(); drop(folder.category, folder.id); }}
  >
    <span class="caret">{open ? '▾' : '▸'}</span>
    <span class="icon"><Icon name="folder" /></span>
    <span class="name">{folder.name}</span>
    <span class="muted count">{countIn(folder)}</span>
    <span class="actions">
      <button class="small" title="New function here" aria-label="New function in {folder.name}" onclick={(e) => { e.stopPropagation(); oncreate(folder.category, folder.id); }}>+</button>
      <button class="small" title="New subfolder" aria-label="New subfolder in {folder.name}" onclick={(e) => { e.stopPropagation(); newFolder(folder.category, folder.id); }}><Icon name="folder-plus" /></button>
      <button class="small" title="Rename" aria-label="Rename {folder.name}" onclick={(e) => { e.stopPropagation(); renameFolder(folder); }}><Icon name="pencil" /></button>
      <button class="small" title="Delete folder" aria-label="Delete folder {folder.name}" onclick={(e) => { e.stopPropagation(); deleteFolder(folder); }}><Icon name="trash" /></button>
    </span>
  </div>
  {#if open}
    {#each foldersIn(folder.category, folder.id) as sub (sub.id)}
      {@render folderNode(sub, depth + 1)}
    {/each}
    {#each functionsIn(folder.category, folder.id) as f (f.id)}
      {@render functionRow(f, depth + 1)}
    {/each}
  {/if}
{/snippet}

<div class="toolbar">
  <span class="muted new-label">New</span>
  <div class="new-grid">
    {#each CATEGORIES as c (c.id)}
      <button class="small new" aria-label="New {c.one}" title="New {c.one}" onclick={() => oncreate(c.id, null)}><FunctionIcon kind={c.id} size={14} />{c.short}</button>
    {/each}
  </div>
  <select class="small" aria-label="New folder in" value="" onchange={(e) => { const v = e.currentTarget.value as FunctionCategory; e.currentTarget.value = ''; if (v) newFolder(v, null); }}>
    <option value="">New folder…</option>
    {#each CATEGORIES as c (c.id)}<option value={c.id}>in {c.label}</option>{/each}
  </select>
</div>

{#if picked.length > 1}
  <div class="picked" role="toolbar" aria-label="Picked functions">
    <b>{picked.length} selected</b>
    <select
      class="small"
      aria-label="Move the selected functions to"
      value=""
      onchange={(e) => { const v = e.currentTarget.value; e.currentTarget.value = ''; if (v) movePicked(v === 'top' ? null : Number(v)); }}
    >
      <option value="">Move to…</option>
      <option value="top">Top level</option>
      {#each targets as folder (folder.id)}<option value={folder.id}>{folderPath(show.function_folders, folder.id)}</option>{/each}
    </select>
    <button class="small danger" onclick={deletePicked}>Delete</button>
    <button class="small" title="Pick only the function being edited (Esc)" onclick={clearPicks}>Clear</button>
  </div>
  {#if !targets.length}
    <p class="muted hint">A folder holds one type of function: pick functions of one type to move them into a folder.</p>
  {/if}
{/if}

<div class="tree" role="tree" aria-multiselectable="true">
  {#if !visibleCategories.length}
    <p class="muted empty-all">Nothing yet: create a scene, chaser, cue list, effect or collection above.</p>
  {/if}
  {#each visibleCategories as c (c.id)}
    {@const key = `c:${c.id}`}
    {@const open = !collapsed.has(key)}
    {@const total = show.functions.filter((f) => categoryOf(f) === c.id).length}
    <div class="category">
      <div
        class="row-item head"
        class:over={over === `${c.id}:null`}
        role="treeitem"
        aria-expanded={open}
        aria-selected="false"
        tabindex="0"
        onclick={() => toggle(key)}
        onkeydown={(e) => { if (e.key === 'Enter') toggle(key); }}
        ondragover={(e) => allow(e, c.id, null)}
        ondragleave={() => leave(c.id, null)}
        ondrop={(e) => { e.preventDefault(); e.stopPropagation(); drop(c.id, null); }}
      >
        <span class="caret">{open ? '▾' : '▸'}</span>
        <b class="name">{c.label}</b>
        <span class="muted count">{total}</span>
        <span class="actions">
          <button class="small" aria-label="New {c.one} folder" title="New folder" onclick={(e) => { e.stopPropagation(); newFolder(c.id, null); }}><Icon name="folder-plus" /></button>
        </span>
      </div>
      {#if open}
        {#each foldersIn(c.id, null) as folder (folder.id)}
          {@render folderNode(folder, 1)}
        {/each}
        {#each functionsIn(c.id, null) as f (f.id)}
          {@render functionRow(f, 1)}
        {/each}
      {/if}
    </div>
  {/each}
</div>

<style>
  .tree { display: flex; flex-direction: column; gap: 6px; }
  .toolbar { display: flex; flex-direction: column; gap: 4px; margin-bottom: 8px; }
  .new-label { font-size: 11px; text-transform: uppercase; letter-spacing: 0.04em; }
  .new-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(92px, 1fr)); gap: 4px; }
  .new { display: inline-flex; align-items: center; justify-content: flex-start; gap: 6px; white-space: nowrap; overflow: hidden; }
  .new :global(.fi) { color: var(--accent-text); }
  .toolbar select { align-self: flex-start; }
  .empty-all { margin: 4px 0; font-size: 13px; }
  .category { border: 1px solid var(--border); border-radius: var(--radius); overflow: hidden; }
  .row-item { display: flex; align-items: center; gap: 6px; padding: 4px 6px 4px calc(6px + var(--depth, 0) * 16px); border-top: 1px solid var(--border); cursor: pointer; user-select: none; }
  .head { background: var(--panel-2); border-top: none; }
  .row-item.over { outline: 2px dashed var(--accent); outline-offset: -2px; }
  .fn.sel { background: color-mix(in srgb, var(--accent) 20%, transparent); }
  .fn.current { box-shadow: inset 3px 0 0 var(--accent); }
  .picked { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-bottom: 8px; padding: 6px 8px; border: 1px solid var(--accent); border-radius: var(--radius); }
  .picked b { flex: 1; font-size: 13px; }
  .hint { margin: -4px 0 8px; font-size: 12px; }
  .lock { font-size: 11px; opacity: 0.8; }
  .follow { color: var(--accent-text); border-color: var(--accent); }
  .name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .caret { width: 14px; color: var(--muted); }
  .count { font-size: 12px; }
  .actions { display: flex; gap: 3px; }
  /* Only where a pointer can hover: on a touch screen they are always there. */
  @media (hover: hover) { .folder .actions { opacity: 0; } }
  .folder:hover .actions, .folder:focus-within .actions { opacity: 1; }
  .small { padding: 2px 8px; min-height: 24px; font-size: 12px; }
  @media (pointer: coarse) { .small { min-height: 34px; } }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--border); }
  .dot.on { background: var(--ok); box-shadow: 0 0 6px var(--ok); }
</style>
