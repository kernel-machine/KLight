<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { app, notify, run } from '../lib/app.svelte';
  import { learnKey, learnMapping } from '../lib/learn';
  import { mappingsOfWidget } from '../lib/inputs';
  import { editQueue } from '../lib/queue';
  import { animationControls, positionPadGroups, widgetUsesFunction } from '../lib/core';
  import { colorToHex, describeInputMessage, describeInputTarget, frameFromFunctions, frameKind, functionColor, nextId } from '../lib/show';
  import type { AnimationControl, Arrangement, ButtonAction, DuplicateStep, FaderBankBinding, InputMessage, InputTarget, SliderMode, StepControl, VirtualConsole, Widget, WidgetKind, TimeValue } from '../lib/protocol';
  import VcWidget from '../components/VcWidget.svelte';
  import FrameFromScenes from '../components/FrameFromScenes.svelte';
  import FunctionPickerDialog from '../components/FunctionPickerDialog.svelte';
  import WidgetIcon from '../components/WidgetIcon.svelte';
  import FunctionIcon from '../components/FunctionIcon.svelte';
  import FunctionTiming from '../components/FunctionTiming.svelte';
  import ChannelBindingFields from '../components/ChannelBindingFields.svelte';
  import FaderBankDialog from '../components/FaderBankDialog.svelte';
  import DuplicateRowDialog from '../components/DuplicateRowDialog.svelte';
  import { COPY_OFFSET, PASTE_IN_FRAME, PASTE_ON_CONSOLE, flatten, isTyping, parentOf, pasteParent, pastePosition, rectBetween, selection, topLevel, topLeft } from '../lib/vcSelection.svelte';
  import TimeSelect from '../components/TimeSelect.svelte';

  const show = $derived(app.s.show!);
  /** Groups a position pad can drive (lights with pan and tilt), from the core. */
  const padGroups = $derived(positionPadGroups(show));
  const vc = $derived(show.virtual_console);
  const design = $derived(app.s.runtime?.state.mode === 'Design' && app.s.permission === 'full');
  /** The only selected widget (the property panel shows it), if just one. */
  const selectedId = $derived(selection.single);

  function allWidgets(ws: Widget[]): Widget[] {
    return ws.flatMap((w) => [w, ...allWidgets(w.children)]);
  }
  const selected = $derived(allWidgets(vc.widgets).find((w) => w.id === selectedId) ?? null);

  function mapTree(ws: Widget[], f: (w: Widget) => Widget | null): Widget[] {
    return ws.flatMap((w) => {
      const r = f(w);
      return r ? [{ ...r, children: mapTree(r.children, f) }] : [];
    });
  }

  // The whole console is saved at once, so edits are queued and each one is
  // applied to the latest version: a quick one must not undo the one before.
  const enqueue = editQueue((e) => notify(String(e), 'error'));
  function saveVc(change: (widgets: Widget[]) => Widget[]) {
    enqueue(() => {
      const latest = app.s.show?.virtual_console.widgets;
      if (!latest) return;
      const console: VirtualConsole = { widgets: change(latest) };
      return run({ type: 'set_virtual_console', console });
    });
  }

  const GLIDES: Array<[string, TimeValue]> = [
    ['At once', { ms: 0 }],
    ['1 s', { ms: 1000 }],
    ['2 s', { ms: 2000 }],
    ['1 beat', { beats: 1 }],
    ['2 beats', { beats: 2 }],
    ['4 beats', { beats: 4 }],
  ];
  /** Changes properties of a widget; the values are read before the edit is queued. */
  function setProps(id: number, patch: Partial<Widget['props']>) {
    update(id, (x) => ({ ...x, props: { ...x.props, ...patch } }));
  }
  /** Keeps the focus the area has now (where it is going) on a Recall focus button. */
  function storeFocus(w: Widget) {
    const f = app.s.runtime?.state.area_focus.find((a) => a.area === w.props.area);
    if (!f) return;
    update(w.id, (x) => ({ ...x, props: { ...x.props, focus: { x: f.target_x, y: f.target_y, zoom: f.target_zoom } } }));
  }

  function update(id: number, f: (w: Widget) => Widget) {
    saveVc((widgets) => mapTree(widgets, (w) => (w.id === id ? f(w) : w)));
  }

  function add(kind: WidgetKind, label: string, width = 100, height = 70, extra: Partial<Widget['props']> = {}) {
    const id = nextId(allWidgets(vc.widgets));
    const w: Widget = {
      id,
      kind,
      props: { x: 20 + (id % 8) * 20, y: 20 + (id % 8) * 20, width, height, label, color: null, page: 0, area: null, glide: { ms: 0 }, focus: null, show_zoom: true, channel: null, release_fade: { ms: 0 }, palette: null, group: null, speed: 1, patterns: [], fade: { ms: 0 }, ...extra },
      function: null,
      children: [],
    };
    // Add into the selected frame if any.
    const into = targetFrame();
    if (into) {
      update(into.frame, (f) => ({ ...f, children: [...f.children, { ...w, props: { ...w.props, x: 10, y: 24, page: into.page } }] }));
    } else {
      saveVc((widgets) => [...widgets, w]);
    }
    selection.set([id]);
  }

  /**
   * The selected frame, where new widgets go, with the page it is showing so
   * that they appear where the operator is looking.
   */
  function targetFrame(): { frame: number; page: number } | null {
    if (!selected || (selected.kind.type !== 'frame' && selected.kind.type !== 'solo_frame')) return null;
    const page = app.s.runtime?.state.frame_pages.find((p) => p.frame === selected.id)?.page ?? 0;
    return { frame: selected.id, page };
  }


  // ---- selection, clipboard and the editing commands (all built by the core)

  const selectedWidgets = $derived(selection.ids.flatMap((id) => allWidgets(vc.widgets).find((w) => w.id === id) ?? []));
  /** Selected widgets that share a frame and page: what align and distribute need. */
  const together = $derived.by(() => {
    const parents = new Set(selection.ids.map((id) => parentOf(vc.widgets, id)));
    const pages = new Set(selectedWidgets.map((w) => w.props.page));
    return parents.size === 1 && pages.size === 1;
  });

  /** Runs one console command, after the edits before it; selects what it created. */
  function edit(command: Parameters<typeof run>[0], selectNew = false) {
    enqueue(async () => {
      const ids = () => flatten(app.s.show?.virtual_console.widgets ?? []).map((w) => w.id);
      const before = new Set(ids());
      const ok = await run(command);
      // A drag begun meanwhile shows its own offset.
      if (!selection.dragging) selection.drag = null;
      if (ok && selectNew) {
        const fresh = ids().filter((id) => !before.has(id));
        // Only the top ones of what was made.
        const tops = topLevel(app.s.show?.virtual_console.widgets ?? [], fresh).map((w) => w.id);
        if (tops.length) selection.set(tops);
      }
    });
  }

  function moveSelection(dx: number, dy: number) {
    edit({ type: 'move_widgets', ids: [...selection.ids], dx, dy });
  }

  function arrange(arrangement: Arrangement) {
    edit({ type: 'arrange_widgets', ids: [...selection.ids], arrangement });
  }

  function removeSelected() {
    const gone = new Set(selection.ids);
    saveVc((widgets) => mapTree(widgets, (x) => (gone.has(x.id) ? null : x)));
    selection.clear();
  }

  function copySelection() {
    selection.copy(vc.widgets);
  }

  function cutSelection() {
    selection.cut(vc.widgets);
  }

  function paste() {
    const clip = selection.clipboard;
    if (!clip) return;
    const parent = pasteParent(clip, selected && (selected.kind.type === 'frame' || selected.kind.type === 'solo_frame') ? selected.id : null, vc.widgets);
    const into = parent === null ? null : { frame: parent, page: app.s.runtime?.state.frame_pages.find((p) => p.frame === parent)?.page ?? 0 };
    if (clip.cut) {
      // A move: the same widgets, once; whatever is already gone is the core's to refuse.
      const to = clip.parent === (into?.frame ?? null) ? clip.at : into ? PASTE_IN_FRAME : PASTE_ON_CONSOLE;
      const ids = clip.widgets.map((w) => w.id);
      edit({ type: 'reparent_widgets', ids, parent: into?.frame ?? null, page: into?.page ?? 0, ...to });
      selection.set(ids);
      selection.clipboard = null;
      return;
    }
    const at = clip.parent === (into?.frame ?? null) ? pastePosition(clip, into?.frame ?? null) : into ? PASTE_IN_FRAME : PASTE_ON_CONSOLE;
    edit({ type: 'add_widgets', parent: into?.frame ?? null, page: into?.page ?? 0, ...at, widgets: clip.widgets }, true);
  }

  function duplicateOnce() {
    if (!selection.ids.length) return;
    edit({ type: 'duplicate_widgets', ids: [...selection.ids], count: 1, dx: COPY_OFFSET, dy: COPY_OFFSET, step: { type: 'none' } }, true);
  }

  // Duplicate row
  let rowDialog = $state(false);
  const rowSteps = $derived.by(() => {
    const ws = selectedWidgets;
    return {
      function: ws.some((w) => w.function !== null),
      channel: ws.some((w) => w.props.channel !== null && w.props.channel.type !== 'group_channel'),
      member: ws.some((w) => w.props.channel?.type === 'fixture_channel'),
    };
  });
  function duplicateRow(c: { count: number; direction: 'right' | 'down'; gap: number; step: DuplicateStep }) {
    rowDialog = false;
    const box = selectedWidgets.reduce(
      (b, w) => ({ w: Math.max(b.w, w.props.x + w.props.width), h: Math.max(b.h, w.props.y + w.props.height), x: Math.min(b.x, w.props.x), y: Math.min(b.y, w.props.y) }),
      { w: 0, h: 0, x: Infinity, y: Infinity },
    );
    const dx = c.direction === 'right' ? box.w - box.x + c.gap : 0;
    const dy = c.direction === 'down' ? box.h - box.y + c.gap : 0;
    edit({ type: 'duplicate_widgets', ids: [...selection.ids], count: c.count, dx, dy, step: c.step }, true);
  }

  function onkey(e: KeyboardEvent) {
    if (!design || isTyping(e.target) || rowDialog || bankDialog) return;
    if (e.key === 'Escape' && learnAbort) {
      learnAbort.abort();
      return;
    }
    const mod = e.ctrlKey || e.metaKey;
    const key = e.key.toLowerCase();
    if (mod && key === 'c') copySelection();
    else if (mod && key === 'x') cutSelection();
    else if (mod && key === 'v') paste();
    else if (mod && key === 'd') duplicateOnce();
    else if ((key === 'delete' || key === 'backspace') && selection.ids.length) removeSelected();
    else return;
    if (mod || key === 'delete' || key === 'backspace') e.preventDefault();
  }

  // ---- rubber band
  let canvasEl: HTMLDivElement | undefined;
  let band = $state<{ from: { x: number; y: number }; to: { x: number; y: number }; additive: boolean } | null>(null);

  function startBand(e: PointerEvent) {
    // A widget handles its own pointer; this is the empty canvas.
    if (!design || !canvasEl) {
      selection.clear();
      return;
    }
    const r = canvasEl.getBoundingClientRect();
    const at = { x: e.clientX - r.left + canvasEl.scrollLeft, y: e.clientY - r.top + canvasEl.scrollTop };
    band = { from: at, to: at, additive: e.shiftKey };
    canvasEl.setPointerCapture(e.pointerId);
  }
  function moveBand(e: PointerEvent) {
    if (!band || !canvasEl) return;
    const r = canvasEl.getBoundingClientRect();
    band = { ...band, to: { x: e.clientX - r.left + canvasEl.scrollLeft, y: e.clientY - r.top + canvasEl.scrollTop } };
  }
  function endBand() {
    if (!band) return;
    const box = rectBetween(band.from, band.to);
    const inside = vc.widgets
      .filter((w) => box.width > 2 || box.height > 2 ? w.props.x >= box.x && w.props.y >= box.y && w.props.x + w.props.width <= box.x + box.width && w.props.y + w.props.height <= box.y + box.height : false)
      .map((w) => w.id);
    if (band.additive) selection.set([...new Set([...selection.ids, ...inside])]);
    else selection.set(inside);
    band = null;
  }

  // ---- fader banks (built by the core)
  let bankDialog = $state(false);

  function createBank(bank: { count: number; pages: number; width: number; height: number; mode: SliderMode; binding: FaderBankBinding }) {
    bankDialog = false;
    const into = targetFrame();
    enqueue(async () => {
      const ids = () => allWidgets(app.s.show?.virtual_console.widgets ?? []).map((w) => w.id);
      const before = new Set(ids());
      const at = into ? { x: 10, y: 24 } : { x: 20, y: 20 };
      if (await run({ type: 'add_fader_bank', parent: into?.frame ?? null, page: into?.page ?? 0, ...at, ...bank })) {
        // The frame of the bank comes before what is in it.
        const fresh = ids().find((id) => !before.has(id));
        if (fresh !== undefined) selection.set([fresh]);
      }
    });
  }

  // ---- MIDI mapping of the selected widget (same mappings as the Devices screen)
  const mappingsOf = (id: number) => mappingsOfWidget(show.input_mappings, id);
  type LearnKind = 'widget' | 'fader_release' | 'frame_page_next' | 'frame_page_previous' | AnimationControl | `step_${StepControl}`;
  const isStep = (k: LearnKind): k is `step_${StepControl}` => k.startsWith('step_');
  const isControl = (k: LearnKind): k is AnimationControl => !['widget', 'fader_release', 'frame_page_next', 'frame_page_previous'].includes(k) && !isStep(k);
  /** What a mapping of the selected widget drives, when it is not the widget itself. */
  const MAPPING_PREFIX: Partial<Record<InputTarget['type'], string>> = { fader_release: 'Release: ', frame_page_next: 'Next page: ', frame_page_previous: 'Previous page: ' };
  /** The step controls of a cue list widget, as the learn buttons name them. */
  const STEP_CONTROLS: Array<[StepControl, string]> = [['previous', 'Previous'], ['next', 'Next'], ['pause', 'Pause'], ['stop', 'Stop']];
  const mappingPrefix = (t: InputTarget) => (t.type === 'step_list' ? `${STEP_CONTROLS.find(([c]) => c === t.control)?.[1] ?? ''}: ` : MAPPING_PREFIX[t.type] ?? '');
  /** What is being learned: the widget and which of its controls. */
  let learningFor = $state<string | null>(null);
  let learnAbort: AbortController | null = null;

  let learnRun: Promise<unknown> | null = null;
  async function learnMidi(w: Widget, kind: LearnKind = 'widget', how: 'midi' | 'key' = 'midi') {
    if (learningFor !== null) return;
    learningFor = `${w.id}:${kind}:${how}`;
    app.learningWidget = w.id;
    learnAbort = new AbortController();
    const target: InputTarget = kind === 'widget' ? { type: 'widget', id: w.id } : kind === 'fader_release' ? { type: kind, fader: w.id } : isStep(kind) ? { type: 'step_list', widget: w.id, control: kind.slice(5) as StepControl } : isControl(kind) ? { type: 'animation', widget: w.id, control: kind } : { type: kind, frame: w.id };
    try {
      await (learnRun = (how === 'key' ? learnKey : learnMapping)(target, { signal: learnAbort.signal }));
    } finally {
      learningFor = null;
      app.learningWidget = null;
      learnAbort = null;
      learnRun = null;
    }
  }

  // ---- Map mode: clicking a widget (which selects it) also learns a control for it.
  async function mapClick(e: PointerEvent) {
    if (!app.mapMode || !design) return;
    const el = (e.target as Element | null)?.closest('[data-widget-id]');
    const id = el ? Number(el.getAttribute('data-widget-id')) : NaN;
    const w = allWidgets(vc.widgets).find((x) => x.id === id);
    if (!w) return;
    // Another widget was waiting: stop that learn before starting this one.
    learnAbort?.abort();
    await learnRun?.catch(() => {});
    await learnMidi(w);
  }
  // Map mode ends with Design mode, and a pending learn with it.
  $effect(() => {
    if (!design) app.mapMode = false;
  });
  $effect(() => {
    if (!app.mapMode) learnAbort?.abort();
  });
  // Leaving the screen turns Map mode off, like any pending learn.
  $effect(() => () => {
    app.mapMode = false;
  });

  // Leaving the screen ends a pending learn.
  $effect(() => () => learnAbort?.abort());

  function unmap(mappingId: number) {
    run({ type: 'set_input_mappings', mappings: show.input_mappings.filter((m) => m.id !== mappingId) });
  }

  let framePicker = $state(false);

  function createSceneFrame(opts: { ids: number[]; solo: boolean; name: string }) {
    framePicker = false;
    const id = nextId(allWidgets(vc.widgets));
    const frame = frameFromFunctions(show, opts.ids, { ...opts, firstId: id, x: 20 + (id % 8) * 20, y: 20 + (id % 8) * 20 });
    saveVc((widgets) => [...widgets, frame]);
    selection.set([id]);
  }

  /** Label a button gets when created (see the toolbar). */
  const DEFAULT_BUTTON_LABEL = 'Button';

  /**
   * Assigns a function to a widget. A button that still has its default label
   * and no color of its own takes the function's name and, for a scene that
   * sets a color, that color; customised buttons keep theirs.
   */
  function assignFunction(w: Widget, id: number | null) {
    const f = show.functions.find((x) => x.id === id);
    update(w.id, (x) => {
      const next: Widget = { ...x, function: id };
      if (f && x.kind.type === 'button') {
        const color = functionColor(show, f);
        next.props = {
          ...x.props,
          label: x.props.label === DEFAULT_BUTTON_LABEL ? f.name : x.props.label,
          color: x.props.color === null && color ? hexToRgb8(colorToHex(color)) : x.props.color,
        };
      }
      return next;
    });
  }

  /** The animations of an Animation widget: the first is its function, the rest its patterns (at most 16 in all, as the core keeps them). */
  function setAnimations(id: number, ids: number[]) {
    const all = ids.slice(0, 16);
    update(id, (x) => ({ ...x, function: all[0] ?? null, props: { ...x.props, patterns: all.slice(1) } }));
  }

  /** Widget whose function dialog is open. */
  let pickingFor = $state<number | null>(null);

  function hexToRgb8(hex: string) {
    const n = Number.parseInt(hex.slice(1), 16);
    return { r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255 };
  }
  const rgbHex = (c: { r: number; g: number; b: number } | null) =>
    c ? `#${[c.r, c.g, c.b].map((v) => v.toString(16).padStart(2, '0')).join('')}` : '#4f9dff';
</script>

{#snippet areaProps(w: Widget)}
  {#if w.kind.type === 'xy_pad' && w.props.area === null}
    <label>Group <select aria-label="Pan and tilt of group" value={w.props.group ?? ''} onchange={(e) => setProps(w.id, { group: e.currentTarget.value ? Number(e.currentTarget.value) : null })}>
      <option value="">— none —</option>{#each (show.groups ?? []).filter((g) => padGroups.includes(g.id) || g.id === w.props.group) as g (g.id)}<option value={g.id}>{g.name}</option>{/each}</select></label>
    {#if w.props.group !== null}
      {#key w.id}<TimeSelect label="Release fade" zero value={w.props.release_fade} onchange={(release_fade) => setProps(w.id, { release_fade })} />{/key}
    {/if}
  {/if}
  <label>Area <select aria-label="Focus area" value={w.props.area ?? ''} onchange={(e) => setProps(w.id, { area: e.currentTarget.value === '' ? null : Number(e.currentTarget.value) })}>
    <option value="">{w.kind.type === 'knob' ? 'Playback level' : '— none —'}</option>{#each show.areas ?? [] as a (a.id)}<option value={a.id}>{a.name}</option>{/each}</select></label>
  <label>Glide <select aria-label="Focus glide" value={JSON.stringify(w.props.glide)} onchange={(e) => setProps(w.id, { glide: JSON.parse(e.currentTarget.value) as TimeValue })}>
    {#each GLIDES as [label, value] (label)}<option value={JSON.stringify(value)}>{label}</option>{/each}</select></label>
  {#if w.kind.type === 'xy_pad'}
    <label><input type="checkbox" aria-label="Show zoom" checked={w.props.show_zoom} onchange={(e) => setProps(w.id, { show_zoom: e.currentTarget.checked })} /> Show zoom</label>
  {/if}
  {#if w.kind.type === 'button' && w.kind.action === 'RecallFocus'}
    {@const stored = w.props.focus}
    <div class="row">
      <span class="grow muted">{stored ? `Stored: ${stored.zoom < 1 ? `${Math.round((1 / stored.zoom) * 10) / 10}× zoom` : 'whole area'}` : 'Nothing stored'}</span>
      <button disabled={w.props.area === null} onclick={() => storeFocus(w)}>Store current focus</button>
    </div>
  {/if}
{/snippet}

<svelte:window onkeydown={onkey} />

<div class="vc">
  {#if bankDialog}
    <FaderBankDialog oncreate={createBank} onclose={() => (bankDialog = false)} />
  {/if}
  {#if rowDialog}
    <DuplicateRowDialog steps={rowSteps} oncreate={duplicateRow} onclose={() => (rowDialog = false)} />
  {/if}
  {#if framePicker}
    <FrameFromScenes oncreate={createSceneFrame} onclose={() => (framePicker = false)} />
  {/if}
  {#if design}
    <div class="toolbar panel row">
      <div class="tg" role="group" aria-label="Play widgets">
      <span class="muted tgroup">Play</span>
      <button class="tool" onclick={() => add({ type: 'button', action: 'Toggle' }, DEFAULT_BUTTON_LABEL)}><WidgetIcon kind="button" />Button</button>
      <button class="tool" onclick={() => add({ type: 'slider', mode: 'Playback' }, 'Fader', 70, 220)}><WidgetIcon kind="slider" />Slider</button>
      <button class="tool" onclick={() => add({ type: 'knob' }, 'Knob', 100, 130)}><WidgetIcon kind="knob" />Knob</button>
      <button class="tool" onclick={() => add({ type: 'cue_list' }, 'Cue list', 140, 90)}><WidgetIcon kind="cue_list" />Cue list</button>
      <button class="tool" onclick={() => (bankDialog = true)} title="Create a frame of faders, bound in one go"><WidgetIcon kind="fader_bank" />Fader bank…</button>
      </div>
      <div class="tg" role="group" aria-label="Movement widgets">
      <span class="muted tgroup">Move</span>
      <button class="tool" onclick={() => add({ type: 'animation' }, 'Animation', 320, 320)} title="Plays movements and shapes them live"><WidgetIcon kind="animation" />Animation</button>
      <button class="tool" onclick={() => add({ type: 'xy_pad' }, 'Position', 220, 160, { group: padGroups[0] ?? null })} disabled={!padGroups.length} title="Sets the pan and tilt of a group of moving heads by hand (needs a group with pan and tilt)"><WidgetIcon kind="position_pad" />Position pad</button>
      <button class="tool" onclick={() => add({ type: 'xy_pad' }, 'Focus', 220, 160)} disabled={!(show.areas ?? []).length} title="Moves the live focus of an area (create areas in Fixtures)"><WidgetIcon kind="focus_pad" />Focus pad</button>
      </div>
      <div class="tg" role="group" aria-label="Layout widgets">
      <span class="muted tgroup">Layout</span>
      <button class="tool" onclick={() => add({ type: 'frame', pages: 1, circular: false, page_names: [] }, 'Frame', 360, 240)}><WidgetIcon kind="frame" />Frame</button>
      <button class="tool" onclick={() => add({ type: 'solo_frame', pages: 1, circular: false, page_names: [] }, 'Solo frame', 360, 240)} title="A frame whose buttons play one at a time"><WidgetIcon kind="solo_frame" />Solo frame</button>
      <button class="tool" onclick={() => (framePicker = true)} disabled={!show.functions.length} title="Create a frame with one button per chosen function"><WidgetIcon kind="frame_from_functions" />Frame from functions…</button>
      <button class="tool" onclick={() => add({ type: 'label' }, 'Label', 140, 30)}><WidgetIcon kind="label" />Label</button>
      <button class="tool" onclick={() => add({ type: 'clock' }, 'Clock', 140, 60)}><WidgetIcon kind="clock" />Clock</button>
      </div>
      <span class="options">
      <label class="grid" title="Click a widget, then move a control on the controller to map it"><input type="checkbox" aria-label="Map mode" bind:checked={app.mapMode} /> Map</label>
      <label class="grid" title="Moves snap to 10 px"><input type="checkbox" aria-label="Grid" checked={selection.grid} onchange={(e) => selection.setGrid(e.currentTarget.checked)} /> Grid</label>
      </span>
    </div>
  {:else}
    <div class="muted hint">Show mode: widgets are live. Switch to Design mode to edit the layout.</div>
  {/if}
  <div class="body">
    <div class="canvas" class:design role="presentation" bind:this={canvasEl} onpointerdowncapture={mapClick} onpointerdown={startBand} onpointermove={moveBand} onpointerup={endBand}>
      {#each vc.widgets as w (w.id)}
        <VcWidget
          widget={w}
          {design}
          onmove={moveSelection}
          onresize={(id, width, height) => update(id, (x) => ({ ...x, props: { ...x.props, width, height } }))}
        />
      {/each}
      {#if band}
        {@const b = rectBetween(band.from, band.to)}
        <div class="band" style="left:{b.x}px; top:{b.y}px; width:{b.width}px; height:{b.height}px"></div>
      {/if}
    </div>
    {#if design && selection.ids.length > 1}
      <aside class="panel col props" aria-label="Selection">
        <h2>{selection.ids.length} selected</h2>
        <div class="row wrap">
          <button disabled={!together} onclick={() => arrange('left')}>Align left</button>
          <button disabled={!together} onclick={() => arrange('right')}>Align right</button>
          <button disabled={!together} onclick={() => arrange('top')}>Align top</button>
          <button disabled={!together} onclick={() => arrange('bottom')}>Align bottom</button>
          <button disabled={!together} onclick={() => arrange('center_horizontal')}>Center horizontally</button>
          <button disabled={!together} onclick={() => arrange('center_vertical')}>Center vertically</button>
          <button disabled={!together || selection.ids.length < 3} onclick={() => arrange('distribute_horizontal')}>Distribute horizontally</button>
          <button disabled={!together || selection.ids.length < 3} onclick={() => arrange('distribute_vertical')}>Distribute vertically</button>
        </div>
        <button disabled={!together} onclick={() => (rowDialog = true)}>Duplicate row…</button>
        <button class="danger" onclick={removeSelected}>Delete widgets</button>
      </aside>
    {:else if design && selected}
      {@const w = selected}
      <aside class="panel col props">
        <h2>Widget {w.id}</h2>
        <label>Label <input value={w.props.label} onchange={(e) => setProps(w.id, { label: e.currentTarget.value })} /></label>
        <div class="row">
          <label>W <input type="number" value={w.props.width} style="width:70px" onchange={(e) => setProps(w.id, { width: Number(e.currentTarget.value) })} /></label>
          <label>H <input type="number" value={w.props.height} style="width:70px" onchange={(e) => setProps(w.id, { height: Number(e.currentTarget.value) })} /></label>
        </div>
        <label>Color <input type="color" value={rgbHex(w.props.color)} onchange={(e) => setProps(w.id, { color: hexToRgb8(e.currentTarget.value) })} /></label>
        {#if w.kind.type === 'frame' || w.kind.type === 'solo_frame'}
          <label>Type <select value={w.kind.type} onchange={(e) => { const solo = e.currentTarget.value === 'solo_frame'; update(w.id, (x) => ({ ...x, kind: frameKind(x, solo ? 'solo_frame' : 'frame') })); }}>
            <option value="frame">Frame</option><option value="solo_frame">Solo frame (one at a time)</option></select></label>
          {@const fk = w.kind}
          <label>Pages <input type="number" min="1" max="64" value={fk.pages} style="width:70px" onchange={(e) => { const pages = Math.max(1, Math.min(64, Math.floor(Number(e.currentTarget.value)) || 1)); update(w.id, (x) => (x.kind.type === 'frame' || x.kind.type === 'solo_frame' ? { ...x, kind: { ...x.kind, pages } } : x)); }} /></label>
          <label class="row" style="flex-direction:row;align-items:center"><input type="checkbox" checked={fk.circular} onchange={(e) => { const circular = e.currentTarget.checked; update(w.id, (x) => (x.kind.type === 'frame' || x.kind.type === 'solo_frame' ? { ...x, kind: { ...x.kind, circular } } : x)); }} /> Circular</label>
          <label>Page names <input value={fk.page_names.join(', ')} placeholder="Wash, Spots, …" onchange={(e) => { const page_names = e.currentTarget.value.split(',').map((n) => n.trim()); update(w.id, (x) => (x.kind.type === 'frame' || x.kind.type === 'solo_frame' ? { ...x, kind: { ...x.kind, page_names: page_names.some((n) => n) ? page_names : [] } } : x)); }} /></label>
        {/if}
        {#if w.kind.type === 'button'}
          {@const k = w.kind}
          <label>Action <select value={k.action} onchange={(e) => { const action = e.currentTarget.value as ButtonAction; update(w.id, (x) => ({ ...x, kind: { ...k, action } })); }}>
            <optgroup label="Function"><option value="Toggle">Toggle</option><option value="Flash">Flash</option><option value="Speed">Speed</option><option value="Restart">Restart</option><option value="Pause">Pause</option></optgroup>
            <optgroup label="Show"><option value="Blackout">Blackout</option><option value="StopAll">Stop all</option><option value="TapTempo">Tap tempo</option><option value="ResumeSync">Resume sync</option></optgroup>
            <optgroup label="Focus"><option value="ResetFocus">Reset focus</option><option value="RecallFocus">Recall focus</option></optgroup>
            <optgroup label="Palette"><option value="Palette">Palette (toggle)</option><option value="PaletteFlash">Palette (flash)</option></optgroup>
            <optgroup label="Faders"><option value="ReleaseBank">Release bank</option><option value="ReleaseAll">Release all faders</option></optgroup></select></label>
          {#if k.action === 'Speed'}
            <label>Speed factor <select aria-label="Speed factor" value={String(w.props.speed)} onchange={(e) => setProps(w.id, { speed: Number(e.currentTarget.value) })}>
              {#each [0.25, 0.5, 1, 2, 4] as f (f)}<option value={String(f)}>×{f}</option>{/each}</select></label>
          {/if}
          {#if k.action === 'Palette' || k.action === 'PaletteFlash'}
            <label>Palette <select aria-label="Palette" value={w.props.palette ?? ''} onchange={(e) => setProps(w.id, { palette: e.currentTarget.value ? Number(e.currentTarget.value) : null })}>
              <option value="">— none —</option>{#each show.palettes ?? [] as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select></label>
            <label>Group <select aria-label="Group" value={w.props.group ?? ''} onchange={(e) => setProps(w.id, { group: e.currentTarget.value ? Number(e.currentTarget.value) : null })}>
              <option value="">— none —</option>{#each show.groups ?? [] as g (g.id)}<option value={g.id}>{g.name}</option>{/each}</select></label>
            {#key w.id}<TimeSelect label="Fade" zero value={w.props.fade} onchange={(fade) => setProps(w.id, { fade })} />{/key}
          {/if}
        {/if}
        {#if w.kind.type === 'xy_pad' || (w.kind.type === 'knob' && w.props.area !== null) || (w.kind.type === 'button' && (w.kind.action === 'ResetFocus' || w.kind.action === 'RecallFocus'))}
          {@render areaProps(w)}
        {:else if w.kind.type === 'knob'}
          <label>Area <select aria-label="Focus area" value="" onchange={(e) => e.currentTarget.value && setProps(w.id, { area: Number(e.currentTarget.value) })}>
            <option value="">Playback level</option>{#each show.areas ?? [] as a (a.id)}<option value={a.id}>Zoom of {a.name}</option>{/each}</select></label>
        {/if}
        {#if w.kind.type === 'slider'}
          {@const k = w.kind}
          <label>Mode <select value={k.mode} onchange={(e) => { const mode = e.currentTarget.value as SliderMode; update(w.id, (x) => ({ ...x, kind: { ...k, mode } })); }}>
            <option>Playback</option><option>Submaster</option><option>GrandMaster</option><option>Channel</option><option>Speed</option></select></label>
          {#if k.mode === 'Channel'}
            {#key w.id}
              <ChannelBindingFields value={w.props.channel} onchange={(channel) => setProps(w.id, { channel })} />
              <TimeSelect label="Release fade" zero value={w.props.release_fade} onchange={(release_fade) => setProps(w.id, { release_fade })} />
            {/key}
          {/if}
        {/if}
        {#if w.kind.type === 'animation'}
          {@const chosen = w.function === null ? [] : [w.function, ...w.props.patterns]}
          {@const fn = show.functions.find((x) => x.id === w.function)}
          <div class="col function">
            <div class="row anim-head">
              <span class="grow">Animations <span class="muted">({chosen.length})</span></span>
              <button class="small" disabled={!show.functions.some((x) => x.kind.type === 'movement_effect')} onclick={() => (pickingFor = w.id)} title="Choose and order the movements the widget plays">{chosen.length ? 'Edit…' : 'Choose…'}</button>
            </div>
            {#if chosen.length}
              <ol class="animations" aria-label="Animations of {w.props.label}">
                {#each chosen as id, i (id)}
                  {@const af = show.functions.find((x) => x.id === id)}
                  <li><span class="n">{i + 1}</span>{#if af}<FunctionIcon f={af} />{/if}<span class="aname">{af?.name ?? `#${id} (missing)`}</span></li>
                {/each}
              </ol>
            {:else}
              <span class="muted">No movement yet.</span>
            {/if}
          </div>
          {#if fn}
            {#key fn.id}<FunctionTiming f={fn} />{/key}
          {/if}
          {#if pickingFor === w.id}
            <FunctionPickerDialog
              title="Animations of {w.props.label}"
              only={['movement_effect']}
              initials={chosen}
              ordering={{ title: 'Animations', hint: 'Choose the movements the widget plays.' }}
              empty="There are no movements yet."
              confirmLabel={(n) => `Use ${n}`}
              onconfirm={(ids) => { pickingFor = null; setAnimations(w.id, ids); }}
              onclose={() => (pickingFor = null)}
            />
          {/if}
        {:else if widgetUsesFunction(w.kind, w.props.area)}
          {@const fn = show.functions.find((x) => x.id === w.function)}
          {@const fnName = fn?.name ?? (w.function === null ? '— none —' : `#${w.function} (missing)`)}
          <div class="col function">
            <span>Function</span>
            <div class="row">
              <button class="grow pick" disabled={!show.functions.length} onclick={() => (pickingFor = w.id)} aria-label="Function: {fnName}" title="Choose the function">
                {#if fn}<FunctionIcon f={fn} />{/if}
                <span class="name">{fnName}</span>
              </button>
              {#if w.function !== null}<button onclick={() => assignFunction(w, null)} aria-label="Remove function"><Icon name="x" /></button>{/if}
            </div>
          </div>
          {#if fn}
            {#key fn.id}<FunctionTiming f={fn} />{/key}
          {/if}
          {#if pickingFor === w.id}
            <FunctionPickerDialog
              title="Function of {w.props.label}"
              single
              only={w.kind.type === 'cue_list' ? ['cue_list', 'chaser'] : undefined}
              initial={fn?.id ?? null}
              empty="There are no functions yet."
              confirmLabel={() => 'Assign'}
              onconfirm={([id]) => { pickingFor = null; if (id !== undefined && id !== w.function) assignFunction(w, id); }}
              onclose={() => (pickingFor = null)}
            />
          {/if}
        {/if}
        {#if !['label', 'clock'].includes(w.kind.type)}
          {@const isFrame = w.kind.type === 'frame' || w.kind.type === 'solo_frame'}
          <div class="midi col">
            <b>MIDI and keys</b>
            {#each mappingsOf(w.id) as m (m.id)}
              <div class="row"><span class="grow">{mappingPrefix(m.target)}{describeInputMessage(m.message)} <span class="muted">· {m.device}</span></span><button aria-label="Remove mapping" onclick={() => unmap(m.id)}><Icon name="x" /></button></div>
            {:else}
              <span class="muted">Not mapped</span>
            {/each}
            {#if learningFor?.startsWith(`${w.id}:`)}
              <div class="row"><span class="grow muted">{learningFor.endsWith(':key') ? 'Press a key…' : 'Waiting for the controller…'}</span><button onclick={() => learnAbort?.abort()}>Cancel</button></div>
            {:else if isFrame}
              <button disabled={learningFor !== null} onclick={() => learnMidi(w, 'frame_page_next')}>Learn next page</button>
              <button disabled={learningFor !== null} onclick={() => learnMidi(w, 'frame_page_previous')}>Learn previous page</button>
              <button disabled={learningFor !== null} onclick={() => learnMidi(w, 'frame_page_next', 'key')}>Key: next page</button>
              <button disabled={learningFor !== null} onclick={() => learnMidi(w, 'frame_page_previous', 'key')}>Key: previous page</button>
            {:else}
              {#if w.kind.type === 'animation'}
                {#each w.function === null ? [] : animationControls(show, w.function) as c (c.control)}
                  <button disabled={learningFor !== null} onclick={() => learnMidi(w, c.control)}>Learn {c.label.toLowerCase()}</button>
                  <!-- A key is a button: it can start, stop or reset, not move a fader. -->
                  {#if !c.level}
                    <button title="Binds a key of the keyboard, used in Show mode" disabled={learningFor !== null} onclick={() => learnMidi(w, c.control, 'key')}>Key: {c.label.toLowerCase()}</button>
                  {/if}
                {/each}
              {:else if w.kind.type === 'cue_list'}
                {#each STEP_CONTROLS as [control, label] (control)}
                  <button disabled={learningFor !== null} onclick={() => learnMidi(w, `step_${control}`)}>Learn {label.toLowerCase()}</button>
                  <button title="Binds a key of the keyboard, used in Show mode" disabled={learningFor !== null} onclick={() => learnMidi(w, `step_${control}`, 'key')}>Key: {label.toLowerCase()}</button>
                {/each}
              {:else}
              <button disabled={learningFor !== null} onclick={() => learnMidi(w)}>MIDI learn</button>
              <button title="Binds a key of the keyboard, used in Show mode" disabled={learningFor !== null} onclick={() => learnMidi(w, 'widget', 'key')}>Learn key</button>
              {/if}
              {#if w.kind.type === 'slider' && w.kind.mode === 'Channel'}
                <button title="Maps a key to the Release button under the fader" disabled={learningFor !== null} onclick={() => learnMidi(w, 'fader_release')}>Learn release</button>
                <button title="Binds a key to the Release button under the fader" disabled={learningFor !== null} onclick={() => learnMidi(w, 'fader_release', 'key')}>Key: release</button>
              {/if}
            {/if}
          </div>
        {/if}
        <button onclick={() => (rowDialog = true)}>Duplicate row…</button>
        <button class="danger" onclick={() => { removeSelected(); }}>Delete widget</button>
      </aside>
    {/if}
  </div>
</div>

<style>
  .vc { display: flex; flex-direction: column; gap: 8px; height: 100%; }
  .hint { font-size: 12px; }
  .body { display: flex; gap: 12px; flex: 1; min-height: 0; }
  .canvas { position: relative; flex: 1; border: 1px solid var(--border); border-radius: var(--radius); overflow: auto; min-height: 240px; }
  /* The dots help to place things: while playing they are only noise. */
  .canvas.design { background-image: radial-gradient(var(--border) 1px, transparent 1px); background-size: 20px 20px; }
  .band { position: absolute; border: 1px dashed var(--accent, #4f9dff); background: rgba(79, 157, 255, 0.12); pointer-events: none; }
  .grid { display: flex; align-items: center; gap: 4px; flex-direction: row; }
  .tool { display: inline-flex; align-items: center; gap: 6px; }
  .tool :global(.wi) { color: var(--accent-text); }
  .tool:disabled :global(.wi) { color: inherit; }
  .tgroup { font-size: 12px; }
  .tg { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-right: 14px; }
  .options { display: flex; gap: 12px; margin-left: auto; }
  /* The inspector scrolls on its own and never outgrows the console frame. */
  .props { width: 260px; flex-shrink: 0; min-height: 0; overflow-y: auto; }
  .props > :global(*) { flex-shrink: 0; }
  .midi { gap: 6px; padding: 8px; border: 1px solid var(--border); border-radius: var(--radius); }
  .grow { flex: 1; }
  .function { gap: 4px; }
  .pick { display: flex; align-items: center; gap: 6px; min-width: 0; text-align: left; }
  .pick .name { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .props label { display: flex; flex-direction: column; gap: 4px; }
  .anim-head { align-items: center; }
  .anim-head button { padding: 2px 10px; font-size: 12px; }
  .animations { list-style: none; margin: 0; padding: 0; border: 1px solid var(--border); border-radius: var(--radius); }
  .animations li { display: flex; align-items: center; gap: 8px; padding: 4px 8px; }
  .animations li + li { border-top: 1px solid var(--border); }
  .animations .n { width: 14px; text-align: right; color: var(--muted); font-size: 12px; font-variant-numeric: tabular-nums; }
  .animations .aname { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
