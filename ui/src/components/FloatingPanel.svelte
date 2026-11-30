<script lang="ts">
  // A panel that floats over the screens: drag the title to move it, drag the
  // top-left corner to resize it (it is anchored bottom-right). Position and
  // size are remembered by this browser under `prefKey`.
  import { untrack, type Snippet } from 'svelte';
  import { pref, setPref } from '../lib/app.svelte';

  let {
    title,
    prefKey,
    resizeLabel,
    onclose,
    controls,
    children,
    fill = false,
    defaults = {},
  }: {
    title: string;
    prefKey: string;
    resizeLabel: string;
    onclose: () => void;
    /** Extra controls in the title row, before Close. */
    controls?: Snippet;
    children: Snippet;
    /** The content fills the panel and does its own scrolling (a canvas). */
    fill?: boolean;
    defaults?: { w?: number; h?: number; right?: number; bottom?: number };
  } = $props();

  // Read once: the key and the starting geometry do not change while it is open.
  const key = untrack(() => prefKey);
  const start = untrack(() => defaults);
  const MIN_W = 320;
  const MIN_H = 160;
  const maxW = () => Math.max(MIN_W, window.innerWidth - 24);
  const maxH = () => Math.max(MIN_H, window.innerHeight - 60);
  const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
  const saved = pref<{ w: number; h: number; right?: number; bottom?: number } | null>(key, null);
  const initialW = clamp(saved?.w ?? start.w ?? window.innerWidth - 144, MIN_W, maxW());
  const initialH = clamp(saved?.h ?? start.h ?? Math.round(window.innerHeight * 0.55), MIN_H, maxH());
  let width = $state(initialW);
  let height = $state(initialH);
  // Position: distance from the right and bottom edges of the window.
  let right = $state(clamp(saved?.right ?? start.right ?? 132, 0, Math.max(0, window.innerWidth - initialW)));
  let bottom = $state(clamp(saved?.bottom ?? start.bottom ?? 44, 0, Math.max(0, window.innerHeight - initialH)));
  const keepOnScreen = () => {
    right = clamp(right, 0, Math.max(0, window.innerWidth - width));
    bottom = clamp(bottom, 0, Math.max(0, window.innerHeight - height));
  };
  const save = () => setPref(key, { w: width, h: height, right, bottom });

  let moving: { x: number; y: number; right: number; bottom: number } | null = null;
  function startMove(e: PointerEvent) {
    // The controls of the title row keep working; the rest of it is a handle.
    if ((e.target as HTMLElement).closest('button, select, input, label, [role="tab"]')) return;
    moving = { x: e.clientX, y: e.clientY, right, bottom };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    e.preventDefault();
  }
  function move(e: PointerEvent) {
    if (!moving) return;
    right = clamp(moving.right - (e.clientX - moving.x), 0, Math.max(0, window.innerWidth - width));
    bottom = clamp(moving.bottom - (e.clientY - moving.y), 0, Math.max(0, window.innerHeight - height));
  }
  function endMove() {
    if (!moving) return;
    moving = null;
    save();
  }

  let resizing: { x: number; y: number; w: number; h: number } | null = null;

  function startResize(e: PointerEvent) {
    resizing = { x: e.clientX, y: e.clientY, w: width, h: height };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    e.preventDefault();
  }
  function resize(e: PointerEvent) {
    if (!resizing) return;
    // Dragging up/left makes the panel bigger.
    width = clamp(resizing.w + (resizing.x - e.clientX), MIN_W, maxW());
    height = clamp(resizing.h + (resizing.y - e.clientY), MIN_H, maxH());
    keepOnScreen();
  }
  function endResize() {
    if (!resizing) return;
    resizing = null;
    save();
  }
</script>

<div class="floating panel" class:fill style="width:{width}px; height:{height}px; right:{right}px; bottom:{bottom}px">
  <div
    class="grip"
    role="separator"
    aria-label={resizeLabel}
    title="Drag to resize"
    onpointerdown={startResize}
    onpointermove={resize}
    onpointerup={endResize}
    onpointercancel={endResize}
  ></div>
  <div
    class="row head"
    role="presentation"
    title="Drag to move"
    onpointerdown={startMove}
    onpointermove={move}
    onpointerup={endMove}
    onpointercancel={endMove}
  >
    <h2 class="title">{title}</h2>
    {@render controls?.()}
    <span class="spacer"></span>
    <button onclick={onclose}>Close</button>
  </div>
  {@render children()}
</div>

<style>
  .head { cursor: move; user-select: none; touch-action: none; }
  .title { margin: 0; padding: 2px 6px; }
  .floating { position: fixed; overflow: auto; z-index: 40; box-shadow: 0 8px 32px #000a; max-width: calc(100vw - 24px); max-height: calc(100vh - 60px); }
  .floating.fill { display: flex; flex-direction: column; overflow: hidden; }
  .floating.fill .head { flex: none; }
  .grip { position: sticky; top: 0; left: 0; float: left; width: 16px; height: 16px; margin: -6px 0 0 -6px; cursor: nwse-resize; touch-action: none; z-index: 1; border-top: 3px solid var(--muted); border-left: 3px solid var(--muted); border-radius: 3px 0 0 0; opacity: 0.7; }
  .fill .grip { position: absolute; margin: 4px 0 0 4px; }
  .grip:hover { opacity: 1; border-color: var(--accent); }
  .spacer { flex: 1; }
</style>
