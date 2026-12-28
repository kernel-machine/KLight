<script lang="ts">
  import { app, run } from '../lib/app.svelte';
  import type { ApiError, Widget } from '../lib/protocol';
  import VcWidget from './VcWidget.svelte';
  import Knob from './Knob.svelte';
  import { inkOn } from '../lib/contrast';
  import Icon from './Icon.svelte';
  import { selection } from '../lib/vcSelection.svelte';
  import { mappingsOfWidget } from '../lib/inputs';
  import { createBeatLamp } from '../lib/beatLamp.svelte';
  import { isDetached, widgetLocked } from '../lib/sandbox';
  import { followLive } from '../lib/sandboxActions';
  import { HeldPress } from '../lib/heldPress';
  import { onDestroy } from 'svelte';
  import { padFromFocus, knobFromZoom, widgetSandboxItems, widgetIsPositionPad, widgetLight, canStepPage, areaIsDriven, animationControls, animationPosition, animationCommand, animationPatterns, framedMovement, movementReach, faderAtSpeed } from '../lib/core';
  import MovementPreview from './MovementPreview.svelte';
  import type { MovementEffect } from '../lib/protocol';

  let {
    widget,
    design,
    ancestorSelected = false,
    onmove,
    onresize,
  }: {
    widget: Widget;
    design: boolean;
    /** A frame above is selected: it carries this widget when it moves. */
    ancestorSelected?: boolean;
    /** The selection was dragged by (dx, dy) grid-snapped pixels. */
    onmove: (dx: number, dy: number) => void;
    onresize: (id: number, width: number, height: number) => void;
  } = $props();

  const p = $derived(widget.props);
  // Bound to a function that plays on the live: it plays in the sandbox but
  // cannot be edited there (SPEC §8.5).
  const locked = $derived(widgetLocked(app.sandbox, widget.id));
  // Played in the sandbox: it no longer follows the live until asked to.
  const items = $derived(app.sandbox.mine && app.s.show ? widgetSandboxItems(app.s.show, widget.id) : []);
  const detachedItems = $derived(items.filter((i) => isDetached(app.sandbox, i)));
  const detached = $derived(detachedItems.length > 0);
  // Map mode: how many mappings this widget has (shown when there is at least one).
  const mapped = $derived(app.mapMode && design ? mappingsOfWidget(app.s.show?.input_mappings ?? [], widget.id).length : 0);
  // An animation widget with patterns acts on the one pressed last (the core says which).
  const patternInfo = $derived(
    widget.kind.type === 'animation' && app.s.show
      ? animationPatterns(app.s.show, widget.id, app.s.runtime?.state.pattern_selection?.find((s) => s.widget === widget.id)?.function ?? null)
      : { patterns: [], selected: null, all: [], room: 0 },
  );
  const target = $derived(widget.kind.type === 'animation' ? (patternInfo.selected ?? widget.function) : widget.function);
  const active = $derived(app.s.runtime?.state.active.find((a) => a.id === target));
  const light = $derived.by(() => {
    const state = app.s.runtime?.state;
    return state && widget.kind.type === 'button' ? widgetLight(widget, state.blackout, state.active, state.palettes ?? [], state.tempo) : 'off';
  });
  const isOn = $derived(light !== 'off');
  // A suspended tempo source asks to be resumed: its button blinks, like its key.
  const blinks = $derived(light === 'paused' && widget.kind.type === 'button' && widget.kind.action === 'ResumeSync');
  // A color palette button shows its palette's color unless it has its own.
  const paletteColor = $derived.by(() => {
    if (widget.kind.type !== 'button' || (widget.kind.action !== 'Palette' && widget.kind.action !== 'PaletteFlash')) return null;
    const palette = app.s.show?.palettes?.find((x) => x.id === p.palette);
    if (palette?.kind !== 'Color') return null;
    const v = palette.generic.find((x) => x.type === 'color');
    return v?.type === 'color' ? v.color : null;
  });
  const color = $derived(
    p.color
      ? `rgb(${p.color.r},${p.color.g},${p.color.b})`
      : paletteColor
        ? `rgb(${Math.round(paletteColor.r * 255)},${Math.round(paletteColor.g * 255)},${Math.round(paletteColor.b * 255)})`
        : // Blackout is red on the master bar too.
          widget.kind.type === 'button' && widget.kind.action === 'Blackout'
          ? 'var(--danger)'
          : 'var(--accent)',
  );
  // The label on a lit widget: a deep blue needs white, an amber needs black.
  const ink = $derived.by(() => {
    if (p.color) return inkOn(p.color);
    if (paletteColor) return inkOn({ r: paletteColor.r * 255, g: paletteColor.g * 255, b: paletteColor.b * 255 });
    return 'var(--on-fill)';
  });
  // A channel fader: its own level while it holds its channels, else what the
  // layers below give them (both from the core).
  const channelFader = $derived(widget.kind.type === 'slider' && widget.kind.mode === 'Channel');
  // An XY pad bound to a group (and no area) sets its pan and tilt the same way.
  const positionPad = $derived(widgetIsPositionPad(widget));
  const fader = $derived(channelFader || positionPad ? app.s.runtime?.state.faders.find((f) => f.widget === widget.id) : undefined);
  const taken = $derived(fader?.taken ?? false);
  // A speed fader sits where the function's speed is (1 in the middle).
  const speedFader = $derived(widget.kind.type === 'slider' && widget.kind.mode === 'Speed');
  const speed = $derived(active?.speed ?? 1);
  const level = $derived(
    channelFader
      ? taken
        ? fader!.level
        : (app.s.faderLevels.get(widget.id) ?? 0)
      : speedFader
        ? faderAtSpeed(speed)
        : widget.kind.type === 'slider' && widget.kind.mode === 'GrandMaster'
          ? (app.s.runtime?.state.grand_master ?? 1)
          : (active?.level ?? 0),
  );
  const speedText = (v: number) => `×${+v.toFixed(2)}`;

  // An animation widget: the controls its effect has, from the core, and where
  // each one is now (the effect as it plays, not as it is saved).
  const effectOverrides = $derived(app.s.runtime?.state.effect_overrides?.find((o) => o.function === target) ?? null);
  const animation = $derived(
    widget.kind.type === 'animation' && target !== null && app.s.show ? animationControls(app.s.show, target) : [],
  );
  const animationValue = (control: (typeof animation)[number]['control']) =>
    app.s.show && target !== null ? animationPosition(app.s.show, target, control, effectOverrides, speed) : 0;
  function animate(control: (typeof animation)[number]['control'], v: number) {
    if (!app.s.show || target === null) return;
    const command = animationCommand(app.s.show, target, control, v);
    if (command) run(command);
  }

  // The pad: the selected pattern as it plays, drawn with the movement editor's
  // handles. While a handle is dragged the drawing follows the finger (`draft`);
  // every change goes to the core at once, written to all the patterns.
  type Frame = Partial<Pick<MovementEffect, 'center_pan' | 'center_tilt' | 'width' | 'height'>>;
  let draft = $state<Frame>({});
  let settling = false;
  $effect(() => {
    void target;
    draft = {};
  });
  $effect(() => {
    void effectOverrides;
    if (settling) {
      settling = false;
      draft = {};
    }
  });
  const padEffect = $derived.by(() => {
    if (widget.kind.type !== 'animation' || target === null || !app.s.show) return null;
    const m = framedMovement(app.s.show, target, effectOverrides);
    return m ? { ...m, ...draft } : null;
  });
  const padReach = $derived(app.s.show && padEffect ? movementReach(app.s.show, $state.snapshot(padEffect) as MovementEffect) : null);
  function padEdit(edit: Frame) {
    draft = { ...draft, ...edit };
    for (const [field, value] of Object.entries(edit)) {
      if (value === undefined) continue;
      // A refused value (the patterns do not share their units) leaves the pad where the heads are.
      void run({ type: 'set_animation_frame', widget: widget.id, value: { field, value } as never }).then((ok) => {
        if (!ok) draft = {};
      });
    }
  }
  function resetAll() {
    const ids = patternInfo.all.length ? patternInfo.all : target === null ? [] : [target];
    for (const id of ids) run({ type: 'reset_effect_overrides', id });
  }
  // A pattern button is lit like a toggle bound to its movement (the core's
  // rule): also while a chaser step or a collection plays it (SPEC §7.6).
  function patternLit(fn: number): boolean {
    const state = app.s.runtime?.state;
    if (!state) return false;
    const asToggle: Widget = { ...widget, kind: { type: 'button', action: 'Toggle' }, function: fn };
    return widgetLight(asToggle, state.blackout, state.active, state.palettes ?? [], state.tempo) !== 'off';
  }
  const playing = $derived(!!active);

  // A cue list widget steps through a cue list or a chaser: where it is now.
  const stepped = $derived(widget.kind.type === 'cue_list' && widget.function !== null ? (app.s.show?.functions.find((f) => f.id === widget.function) ?? null) : null);
  const stepText = $derived.by(() => {
    const pos = active?.position;
    if (pos === undefined || pos === null) return '—';
    if (stepped?.kind.type !== 'chaser') return `Cue ${pos + 1}`;
    const step = stepped.kind.steps[pos];
    const played = app.s.show?.functions.find((f) => f.id === step?.scene);
    // A shuffled chaser counts its place in this pass, not in the list.
    const n = (active?.shuffle?.at ?? pos) + 1;
    return `Step ${n}/${stepped.kind.steps.length}${played ? ` · ${played.name}` : ''}`;
  });
  /** A change waits for its beat (a chaser that changes on the beat). */
  const armed = $derived(active?.pending ?? false);

  // Pages: the current one belongs to the core, so every client shows the same.
  const paged = $derived(widget.kind.type === 'frame' || widget.kind.type === 'solo_frame' ? widget.kind : null);
  const page = $derived(app.s.runtime?.state.frame_pages.find((f) => f.frame === widget.id)?.page ?? 0);
  const pageName = $derived(paged ? paged.page_names[page]?.trim() || `${page + 1}/${paged.pages}` : '');
  const canStep = (forward: boolean) => !!paged && canStepPage(paged.pages, paged.circular, page, forward);

  // Soft takeover: where the physical control is while it travels to this widget's value.
  const ghost = $derived(design ? null : ((app.s.status?.takeovers ?? []).find((t) => t.widget === widget.id)?.physical ?? null));

  // Focus of the area a pad or knob moves: where it is going (solid) and where it is (hollow).
  const focus = $derived(p.area === null ? null : (app.s.runtime?.state.area_focus.find((a) => a.area === p.area) ?? null));
  const padTarget = $derived(focus ? padFromFocus(focus.target_x, focus.target_y, focus.target_zoom) : ([0.5, 0.5] as [number, number]));
  const padNow = $derived(focus ? padFromFocus(focus.x, focus.y, focus.zoom) : padTarget);
  const zoomKnob = $derived(focus ? knobFromZoom(focus.target_zoom) : 0);
  const padHint = $derived.by(() => {
    const state = app.s.runtime?.state;
    if (p.area === null || !focus || !state || !app.s.show) return '';
    if (focus.target_zoom >= 1) return 'Zoom in to move the focus';
    return areaIsDriven(app.s.show, state.active, p.area) ? '' : 'No movement on this area is playing';
  });
  let pad = $state<HTMLElement>();
  let padDragging = $state(false);
  /** Where this client is putting a position pad while it drags it. */
  let padSent = $state<[number, number]>([0.5, 0.5]);
  /** Where a position pad is: the core's, or this client's own while dragging. */
  const padAt = $derived<[number, number]>(padDragging ? padSent : [fader?.level ?? 0.5, fader?.tilt ?? 0.5]);
  function padMove(e: PointerEvent) {
    const r = pad?.getBoundingClientRect();
    if (!r || !r.width || !r.height) return;
    const x = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
    const y = Math.min(1, Math.max(0, 1 - (e.clientY - r.top) / r.height));
    padSent = [x, y];
    run({ type: 'widget_set_position', id: widget.id, x, y });
  }
  function padDown(e: PointerEvent) {
    if (design || (p.area === null && !positionPad)) return;
    e.stopPropagation();
    padDragging = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    padMove(e);
  }

  // `new Date()` is not reactive, so the clock needs its own ticking state.
  let now = $state(new Date());
  $effect(() => {
    if (widget.kind.type !== 'clock') return;
    now = new Date();
    const timer = setInterval(() => (now = new Date()), 1000);
    return () => clearInterval(timer);
  });

  // Tap buttons and the speed dial blink on the beat.
  const isTap = $derived((widget.kind.type === 'button' && widget.kind.action === 'TapTempo') || widget.kind.type === 'speed_dial');
  const beat = createBeatLamp(() => isTap);

  let drag: { x: number; y: number } | null = null;
  const chosen = $derived(design && selection.has(widget.id));
  // The selected widgets go together; one under a selected frame goes with the frame.
  const offset = $derived(chosen && !ancestorSelected && selection.drag ? selection.drag : { x: 0, y: 0 });

  /** Grid step of resizes (always 10 px; moves follow the grid toggle). */
  const GRID = 10;
  const snap = (v: number) => Math.round(v / GRID) * GRID;

  // Every press the engine took is released, however it ends: the core lets
  // go of what acts while held (Flash, Palette flash) and ignores the release
  // of the rest. The release goes to the widget that was pressed; gone with
  // its widget (deleted from another client), it has nothing left to release.
  let pressedId = 0;
  const notFound = (e: ApiError) => e.kind === 'command' && e.error.type === 'not_found';
  const held = new HeldPress((gone) => {
    void run({ type: 'widget_release', id: pressedId }, gone ? notFound : undefined);
  });
  onDestroy(() => held.end());

  function down(e: PointerEvent) {
    if (design) {
      e.stopPropagation();
      if (e.shiftKey) {
        selection.click(widget.id, true);
        return;
      }
      selection.grab(widget.id);
      drag = { x: e.clientX, y: e.clientY };
      selection.dragging = true;
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      return;
    }
    if (widget.kind.type === 'button' || widget.kind.type === 'speed_dial') {
      let answer!: (ok: boolean) => void;
      if (!held.press(e.pointerId, new Promise((r) => (answer = r)))) return;
      pressedId = widget.id;
      // Released outside the button, the pointerup still comes here.
      (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
      void run({ type: 'widget_press', id: widget.id }).then(answer);
    }
  }
  function move(e: PointerEvent) {
    if (drag) selection.drag = { x: selection.snap(e.clientX - drag.x), y: selection.snap(e.clientY - drag.y) };
  }
  function up(e: PointerEvent) {
    if (design && drag) {
      const d = selection.drag;
      drag = null;
      selection.dragging = false;
      if (d && (d.x || d.y)) onmove(d.x, d.y);
      else {
        selection.drag = null;
        // A plain click inside a selection keeps that widget only.
        selection.click(widget.id, false);
      }
      return;
    }
    held.end(e.pointerId);
  }

  /** A drag the browser took away (pointercancel, lost capture): nothing moves.
   * A press it took away is released. */
  function cancel(e: PointerEvent) {
    held.end(e.pointerId);
    if (!drag) return;
    drag = null;
    selection.dragging = false;
    selection.drag = null;
  }

  // ---- resizing by the bottom right corner (Design mode)
  /** Smallest size dragging can give a widget. */
  const MIN = { width: 40, height: 30 };
  /** The drag in progress: where it began, and the size it began from. */
  let sizing: { x: number; y: number; width: number; height: number } | null = null;
  /** Size shown instead of the widget's while resizing and until it arrives. */
  let size = $state<{ width: number; height: number } | null>(null);
  let sizeTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    void p.width;
    void p.height;
    clearTimeout(sizeTimer);
    if (!sizing) size = null;
  });

  /** Grid steps from the current size; never below the minimum, nor forced up to it. */
  function dragged(e: PointerEvent, from: NonNullable<typeof sizing>) {
    const to = (start: number, delta: number, min: number) => Math.max(Math.min(start, min), start + snap(delta));
    return { width: to(from.width, e.clientX - from.x, MIN.width), height: to(from.height, e.clientY - from.y, MIN.height) };
  }
  // The events of the corner stay there: the widget (and its frame) must not move.
  function resizeDown(e: PointerEvent) {
    e.stopPropagation();
    if (e.button !== 0) return;
    selection.set([widget.id]);
    // From the size on screen: the last one may not be confirmed yet.
    clearTimeout(sizeTimer);
    sizing = { x: e.clientX, y: e.clientY, width: size?.width ?? p.width, height: size?.height ?? p.height };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function resizeMove(e: PointerEvent) {
    e.stopPropagation();
    if (sizing) size = dragged(e, sizing);
  }
  function resizeUp(e: PointerEvent) {
    e.stopPropagation();
    if (!sizing) return;
    const next = dragged(e, sizing);
    const changed = next.width !== sizing.width || next.height !== sizing.height;
    sizing = null;
    size = next;
    if (changed) onresize(widget.id, next.width, next.height);
    // Back to the widget's own size if this one never arrives (rejected).
    sizeTimer = setTimeout(() => (size = null), 1500);
  }
  /** The drag ended without a release (cancelled by the browser). */
  function resizeLost() {
    if (!sizing) return;
    sizing = null;
    size = null;
  }
</script>

<div
  class="w {widget.kind.type}"
  class:sel={chosen}
  class:learning={app.learningWidget === widget.id}
  data-widget-id={widget.id}
  class:on={isOn}
  class:locked
  class:detached
  class:design
  title={locked && design ? 'Playing on the live: it plays in the sandbox, but cannot be edited there' : undefined}
  aria-disabled={(locked && design) || undefined}
  class:blink={blinks}
  class:taken
  class:beat={beat.on}
  class:down={beat.on && beat.down}
  style="left:{p.x + offset.x}px; top:{p.y + offset.y}px; width:{size?.width ?? p.width}px; height:{size?.height ?? p.height}px; --c:{color}; --ink:{ink}"
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={cancel}
  onlostpointercapture={cancel}
  role="button"
  tabindex="0"
>
  {#if mapped > 0}<span class="mapped" title="{mapped} mapping{mapped === 1 ? '' : 's'}">{mapped}</span>{/if}
  {#if detached && !design}
    <button
      class="follow"
      title="Played in the sandbox: it no longer follows the live. Click to follow the live again"
      aria-label="Follow the live again"
      onpointerdown={(e) => e.stopPropagation()}
      onclick={(e) => { e.stopPropagation(); for (const i of detachedItems) void followLive(i); }}
    ><Icon name="release" /></button>
  {/if}
  {#if widget.kind.type === 'frame' || widget.kind.type === 'solo_frame'}
    <div class="label">{p.label}{widget.kind.type === 'solo_frame' ? ' (solo)' : ''}</div>
    {#if paged && paged.pages > 1}
      <div class="pager" role="group" aria-label="Pages of {p.label || 'frame'}" onpointerdown={(e) => e.stopPropagation()}>
        <button aria-label="Previous page" disabled={!canStep(false)} onclick={() => run({ type: 'frame_page_previous', frame: widget.id })}><Icon name="previous" size={12} /></button>
        <span class="page" data-testid="frame-page-{widget.id}">{pageName}</span>
        <button aria-label="Next page" disabled={!canStep(true)} onclick={() => run({ type: 'frame_page_next', frame: widget.id })}><Icon name="play" size={12} /></button>
      </div>
    {/if}
    {#each widget.children.filter((c) => c.props.page === page) as c (c.id)}
      <VcWidget widget={c} {design} ancestorSelected={ancestorSelected || chosen} {onmove} {onresize} />
    {/each}
  {:else if widget.kind.type === 'xy_pad'}
    <div class="label">{p.label}</div>
    <div class="pad-row">
    <div
      class="focus-pad"
      bind:this={pad}
      role="slider"
      tabindex="0"
      aria-label={p.label || (positionPad ? 'Position pad' : 'Focus pad')}
      aria-valuenow={Math.round((positionPad ? padAt : padTarget)[0] * 100)}
      aria-valuetext={positionPad ? (taken ? `Pan ${Math.round(padAt[0] * 100)}%, tilt ${Math.round(padAt[1] * 100)}%` : 'Not taken') : p.area === null ? 'No area' : `Focus ${Math.round(padTarget[0] * 100)}% across, ${Math.round(padTarget[1] * 100)}% up`}
      onpointerdown={padDown}
      onpointermove={(e) => padDragging && padMove(e)}
      onpointerup={() => (padDragging = false)}
      onpointercancel={() => (padDragging = false)}
    >
      <span class="axis h"></span><span class="axis v"></span>
      {#if positionPad}
        {#if taken}<span class="mark target" style="left:{padAt[0] * 100}%; top:{(1 - padAt[1]) * 100}%"></span>{/if}
      {:else}
        <span class="mark now" style="left:{padNow[0] * 100}%; top:{(1 - padNow[1]) * 100}%"></span>
        <span class="mark target" style="left:{padTarget[0] * 100}%; top:{(1 - padTarget[1]) * 100}%"></span>
      {/if}
    </div>
    {#if positionPad}
      <button class="release" disabled={design || !taken} aria-label="Release {p.label || 'pad'}" title="Release"
        onpointerdown={(e) => e.stopPropagation()}
        onclick={() => run({ type: 'release_widget_channels', widget: widget.id })}><Icon name="release" /></button>
    {:else if p.show_zoom}
      <input class="zoom-fader" type="range" min="0" max="1" step="0.005" aria-label="Pad zoom" value={zoomKnob} disabled={design || p.area === null}
        oninput={(e) => run({ type: 'widget_set_value', id: widget.id, value: Number(e.currentTarget.value) })} />
    {/if}
    </div>
    {#if padHint}<div class="hint">{padHint}</div>{/if}
    <div class="val">{positionPad ? (taken ? 'Taken' : 'Pan / tilt') : p.area === null ? 'No area' : focus ? `Zoom ${Math.round((1 / Math.max(focus.target_zoom, 0.01)) * 10) / 10}×` : ''}</div>
  {:else if widget.kind.type === 'knob'}
    <div class="label">{p.label}</div>
    <div class="knob-box">
      <Knob value={p.area !== null ? zoomKnob : level} ghost={p.area !== null ? null : ghost} disabled={design} label={p.label} onchange={(v) => run({ type: 'widget_set_value', id: widget.id, value: v })} />
    </div>
    <div class="val">{p.area !== null ? (focus ? `${Math.round((1 / Math.max(focus.target_zoom, 0.01)) * 10) / 10}×` : '') : `${Math.round(level * 100)}%`}</div>
  {:else if widget.kind.type === 'slider'}
    <div class="label" title={p.label}>{p.label}</div>
    <div class="fader-box">
      <input
        type="range"
        min="0"
        max="1"
        step="0.005"
        value={level}
        disabled={design || (speedFader && !playing)}
        class="fader vertical"
        style:--p={level}
        style:--fill={taken || !channelFader ? 'var(--c)' : 'color-mix(in srgb, var(--c) 45%, transparent)'}
        style:--ticks="60%"
        oninput={(e) => run({ type: 'widget_set_value', id: widget.id, value: Number(e.currentTarget.value) })}
      />
      {#if ghost !== null}<div class="ghost" data-testid="takeover-ghost" style="--p:{ghost}"></div>{/if}
    </div>
    <div class="val strong">{speedFader ? speedText(speed) : `${Math.round(level * 100)}%`}</div>
    {#if channelFader}
      <button class="release" disabled={design || !taken} aria-label="Release {p.label || 'fader'}" title="Release"
        onpointerdown={(e) => !design && e.stopPropagation()}
        onclick={() => run({ type: 'release_widget_channels', widget: widget.id })}><Icon name="release" /></button>
    {/if}
  {:else if widget.kind.type === 'animation'}
    <div class="label" title={p.label}>{p.label}</div>
    {#if animation.length === 0}
      <div class="hint">Pick a movement or matrix effect</div>
    {:else}
      <div class="anim" role="group" aria-label="Controls of {p.label || 'animation'}" onpointerdown={(e) => !design && e.stopPropagation()}>
        {#if patternInfo.patterns.length > 1}
          <div class="patterns" role="group" aria-label="Patterns of {p.label || 'animation'}">
            {#each patternInfo.patterns as q (q.function)}
              {@const on = patternLit(q.function)}
              <button class:lit={on} class:selected={q.function === target} disabled={design} aria-pressed={on} title={q.name}
                onclick={() => run({ type: 'select_animation_pattern', widget: widget.id, function: q.function })}>{q.name}</button>
            {/each}
          </div>
        {/if}
        {#if padEffect && padReach}
          <div class="pad" class:inert={design}>
            <MovementPreview efx={padEffect} reach={padReach} bpm={app.s.runtime?.state.tempo.bpm ?? 120} onedit={padEdit} oncommit={() => (settling = true)} />
          </div>
        {/if}
        {#each animation as c (c.control)}
          {#if c.control === 'start_stop'}
            <button class:lit={playing} disabled={design} aria-pressed={playing} aria-label="Start or stop {p.label || 'animation'}"
              onclick={() => run({ type: playing ? 'stop_function' : 'start_function', id: target! })}>{playing ? 'Stop' : 'Start'}</button>
          {:else if c.control === 'reset'}
            <button disabled={design} aria-label="Reset {p.label || 'animation'}" onclick={resetAll}>Reset</button>
          {:else}
            <label class="ctl">
              <span>{c.label}{c.control === 'speed' ? ` ${speedText(speed)}` : ''}</span>
              <input type="range" min="0" max="1" step="0.005" disabled={design || (c.control === 'speed' && !playing)}
                aria-label="{c.label} of {p.label || 'animation'}" value={animationValue(c.control)}
                oninput={(e) => animate(c.control, Number(e.currentTarget.value))} />
            </label>
          {/if}
        {/each}
      </div>
    {/if}
  {:else if widget.kind.type === 'cue_list'}
    <div class="label">{p.label}</div>
    <div class="val strong" aria-label="Current step of {p.label || 'cue list'}">{stepText}</div>
    <div class="steps" role="group" aria-label="Controls of {p.label || 'cue list'}" onpointerdown={(e) => !design && e.stopPropagation()}>
      <button disabled={design || !playing} aria-label="Previous of {p.label || 'cue list'}" title="Previous" onclick={() => run({ type: 'step_function', id: widget.function!, forward: false })}><Icon name="previous" size={20} /></button>
      <button class:blink={armed} class:lit={armed} disabled={design || widget.function === null} aria-label="Next of {p.label || 'cue list'}" title={armed ? 'A change is waiting for its beat' : 'Next'} onclick={() => run({ type: 'step_function', id: widget.function!, forward: true })}><Icon name="play" size={20} /></button>
      <button class:lit={active?.paused} class:blink={active?.paused} disabled={design || !playing} aria-label="Pause {p.label || 'cue list'}" title="Pause" onclick={() => run({ type: 'cue_pause', id: widget.function! })}><Icon name="pause" size={20} /></button>
      <button class:lit={playing} disabled={design || !playing} aria-label="Stop {p.label || 'cue list'}" title="Stop" onclick={() => run({ type: 'stop_function', id: widget.function! })}><Icon name="stop" size={20} /></button>
    </div>
  {:else if widget.kind.type === 'clock'}
    <div class="label">{p.label}</div>
    <div class="big">{now.toLocaleTimeString()}</div>
  {:else if widget.kind.type === 'speed_dial'}
    <div class="label">{p.label}</div>
    <div class="big">{app.s.runtime?.state.tempo.bpm.toFixed(1)}</div>
    <div class="val">tap</div>
  {:else}
    <div class="label">{p.label}</div>
  {/if}
  {#if design}
    <span
      class="resize"
      role="presentation"
      title="Drag to resize"
      onpointerdown={resizeDown}
      onpointermove={resizeMove}
      onpointerup={resizeUp}
      onlostpointercapture={resizeLost}
    ></span>
  {/if}
</div>

<style>
  .w { position: absolute; border: 1px solid var(--border); border-radius: var(--radius); background: var(--panel-2); display: flex; flex-direction: column; align-items: center; justify-content: center; user-select: none; overflow: hidden; touch-action: none; isolation: isolate; }
  /* Above the widget's own content (the children of a frame included). */
  .resize { position: absolute; right: 0; bottom: 0; width: 16px; height: 16px; z-index: 1; cursor: nwse-resize; touch-action: none; background: linear-gradient(135deg, transparent 50%, var(--muted) 50%); opacity: 0.6; }
  .resize:hover { opacity: 1; }
  .pad-row { display: flex; flex: 1; min-height: 0; width: calc(100% - 12px); box-sizing: border-box; gap: 4px; margin: 2px 6px; }
  .zoom-fader { writing-mode: vertical-lr; direction: rtl; width: 14px; flex: none; }
  .hint { font-size: 11px; color: var(--muted, #888); text-align: center; }
  .focus-pad { position: relative; flex: 1; min-height: 0; margin: 0; border: 1px solid var(--border); border-radius: var(--radius); background: var(--panel); touch-action: none; cursor: crosshair; }
  .focus-pad .axis { position: absolute; background: var(--border); pointer-events: none; }
  .focus-pad .axis.h { left: 0; right: 0; top: 50%; height: 1px; }
  .focus-pad .axis.v { top: 0; bottom: 0; left: 50%; width: 1px; }
  .mark { position: absolute; width: 14px; height: 14px; margin: -7px 0 0 -7px; border-radius: 50%; pointer-events: none; box-sizing: border-box; }
  .mark.target { background: var(--c); border: 2px solid var(--text); }
  .mark.now { border: 2px solid var(--muted); }
  .knob-box { flex: 1; min-height: 0; width: 100%; display: flex; align-items: center; justify-content: center; container-type: size; }
  /* A key of the console: a lamp in its color while off, the whole key lit
     while on. The lamp is lifted towards white so that a deep blue shows too. */
  .w.button, .w.speed_dial { cursor: pointer; background: var(--key); box-shadow: 0 1px 2px rgb(0 0 0 / 0.35); }
  .w.button::before, .w.speed_dial::before { content: ''; position: absolute; top: 5px; left: 50%; width: min(28px, 40%); height: 4px; transform: translateX(-50%); border-radius: 2px; background: color-mix(in srgb, var(--c) 78%, white); box-shadow: 0 0 0 1px rgb(0 0 0 / 0.3); }
  .w.button.on::before { opacity: 0; }
  .w.button > .label { font-size: 13px; font-weight: 600; line-height: 1.2; }
  /* The step buttons share the width and the height left under the name, so they are easy to hit. */
  .steps { flex: 1; min-height: 0; width: 100%; box-sizing: border-box; display: flex; gap: 6px; padding: 4px 6px 6px; }
  .steps button { flex: 1; min-width: 0; min-height: 32px; padding: 0; font-size: 20px; line-height: 1; }
  .steps button.lit { background: var(--c); color: var(--ink); font-weight: 700; }
  .steps button.blink { animation: blink 0.5s steps(2, jump-none) infinite; }
  .w.button.on { background: var(--sheen), var(--c); border-color: var(--c); color: var(--ink); box-shadow: 0 3px 12px color-mix(in srgb, var(--c) 40%, transparent); }
  .w.button.blink { animation: blink 0.5s steps(2, jump-none) infinite; }
  /* No blinking for who asked for less motion: a steady dashed edge says it waits. */
  @media (prefers-reduced-motion: reduce) { .steps button.blink, .w.button.blink { animation: none; outline: 2px dashed var(--text); outline-offset: -4px; } }
  @keyframes blink { to { filter: brightness(0.45); } }
  .w.beat { background: color-mix(in srgb, var(--c) 55%, var(--panel-2)); }
  .w.beat.down { background: var(--c); color: var(--ink); }
  .pager { position: absolute; top: 2px; right: 4px; display: flex; align-items: center; gap: 4px; z-index: 3; }
  .pager button { padding: 0 6px; min-width: 0; line-height: 18px; }
  .pager .page { font-size: 0.8em; min-width: 3em; text-align: center; }
  .w.frame, .w.solo_frame { justify-content: flex-start; background: color-mix(in srgb, var(--panel) 80%, transparent); }
  .w:is(.frame, .solo_frame) > .label { color: var(--muted); font-weight: 600; }
  .w.label { border: none; background: transparent; }
  .sel { outline: 2px dashed var(--warn); }
  /* The widget a MIDI learn is waiting for. */
  .learning { outline: 2px solid var(--accent); }
  .mapped { position: absolute; top: 2px; left: 2px; z-index: 2; min-width: 14px; padding: 0 3px; border-radius: 7px; background: var(--accent); color: var(--bg); font-size: 10px; line-height: 14px; text-align: center; pointer-events: none; }
  /* A channel fader that holds its channels is lit. */
  .w.xy_pad.taken, .w.slider.taken { border-color: var(--c); background: color-mix(in srgb, var(--c) 30%, var(--panel-2)); box-shadow: inset 0 0 0 1px var(--c); }
  /* Round badge under the value; always there, active only while the fader holds its channels. */
  .release { flex: none; margin-bottom: 4px; display: grid; place-items: center; width: 24px; height: 24px; padding: 0; border-radius: 50%; border: 1px solid var(--warn); background: var(--panel); color: var(--warn-text); font-size: 14px; line-height: 1; }
  /* Editing in the sandbox: what plays on the live cannot be changed (it can be played when testing). */
  .w.locked.design { opacity: 0.6; }
  /* Played in the sandbox: it no longer follows the live. */
  .w.detached { outline: 2px dashed var(--accent); outline-offset: 1px; }
  .follow { position: absolute; top: 2px; right: 2px; z-index: 3; display: grid; place-items: center; width: 18px; height: 18px; padding: 0; border-radius: 50%; border: 1px solid var(--accent); background: var(--panel); color: var(--accent-text); font-size: 12px; line-height: 1; }
  .release:disabled { border-color: var(--border); color: var(--muted); opacity: 0.45; cursor: default; }
  .release:hover:not(:disabled) { background: color-mix(in srgb, var(--warn) 25%, var(--panel)); border-color: var(--warn); }
  .label { font-size: 12px; padding: 2px 4px; text-align: center; }
  /* A fader is narrow and its name says what it moves: two lines at most, the
     whole of it as a tooltip. */
  .w.slider > .label { font-size: 13px; font-weight: 600; flex: none; max-width: 100%; box-sizing: border-box; line-height: 1.15; overflow: hidden; overflow-wrap: anywhere; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; }
  .anim { display: flex; flex-wrap: wrap; gap: 4px 8px; align-items: center; justify-content: center; padding: 0 6px 4px; width: 100%; box-sizing: border-box; overflow: auto; }
  .anim button { padding: 0 8px; line-height: 20px; }
  .anim button.lit { background: var(--c); color: var(--ink); font-weight: 700; }
  .patterns { display: flex; flex-wrap: wrap; gap: 4px; width: 100%; justify-content: center; }
  .patterns button { max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .patterns button.selected:not(.lit) { outline: 1px solid var(--c); }
  .pad { width: 100%; }
  .pad.inert { pointer-events: none; }
  .ctl { display: flex; flex-direction: column; font-size: 11px; color: var(--muted); min-width: 70px; flex: 1; }
  .ctl input { width: 100%; }
  .big { font-size: 22px; font-weight: 700; }
  .val { font-size: 11px; color: var(--muted); }
  .val.strong { font-size: 16px; font-weight: 700; color: var(--text); font-variant-numeric: tabular-nums; }
  .fader-box { position: relative; flex: 1; min-height: 0; width: min(52px, calc(100% - 8px)); }
  .vertical { width: 100%; height: 100%; }
  /* The physical fader on its way to the cap: a see-through cap that goes away once it is caught. */
  .ghost { position: absolute; left: 0; right: 0; height: var(--cap-h, 22px); bottom: calc((100% - var(--cap-h, 22px)) * var(--p)); box-sizing: border-box; border: 1px dashed var(--text); border-radius: 4px; background: rgb(255 255 255 / 0.22); pointer-events: none; z-index: 1; }
</style>
