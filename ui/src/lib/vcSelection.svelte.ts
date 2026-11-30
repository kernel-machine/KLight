// Selection, clipboard and grid of the console in Design mode. They belong to
// this client: every change they cause is one command to the core.

import type { Widget } from './protocol';

/** Where a pasted copy goes in a frame (below its title) and on the console. */
export const PASTE_IN_FRAME = { x: 10, y: 24 };
export const PASTE_ON_CONSOLE = { x: 20, y: 20 };
/** Offset of a copy made by Ctrl+D, and of a paste into the place it was copied from. */
export const COPY_OFFSET = 20;

/** The widget and everything under it. */
export function flatten(widgets: Widget[]): Widget[] {
  return widgets.flatMap((w) => [w, ...flatten(w.children)]);
}

/** Id of the frame a widget is in, `null` on the console, `undefined` if it is not there. */
export function parentOf(widgets: Widget[], id: number, parent: number | null = null): number | null | undefined {
  for (const w of widgets) {
    if (w.id === id) return parent;
    const found = parentOf(w.children, id, w.id);
    if (found !== undefined) return found;
  }
  return undefined;
}

/** The selected widgets that are not under another selected widget (a frame brings its children). */
export function topLevel(widgets: Widget[], ids: readonly number[]): Widget[] {
  const chosen = new Set(ids);
  const out: Widget[] = [];
  const walk = (ws: Widget[]) => {
    for (const w of ws) {
      if (chosen.has(w.id)) out.push(w);
      else walk(w.children);
    }
  };
  walk(widgets);
  return out;
}

/** Top left of the box around widgets. */
export function topLeft(widgets: Widget[]): { x: number; y: number } {
  return { x: Math.min(...widgets.map((w) => w.props.x)), y: Math.min(...widgets.map((w) => w.props.y)) };
}

/**
 * Where a paste puts the top left of its block: a little off the originals if
 * it goes where they came from, else in the corner of the frame or console.
 */
export function pastePosition(copiedFrom: { parent: number | null; at: { x: number; y: number } }, into: number | null): { x: number; y: number } {
  if (copiedFrom.parent === into) return { x: copiedFrom.at.x + COPY_OFFSET, y: copiedFrom.at.y + COPY_OFFSET };
  return into === null ? PASTE_ON_CONSOLE : PASTE_IN_FRAME;
}

/**
 * The frame a paste goes into: the selected frame, unless it is (or is in) what
 * was copied; else where the copy came from, if that frame is still there.
 */
export function pasteParent(clip: { widgets: Widget[]; parent: number | null }, frame: number | null, widgets: Widget[]): number | null {
  if (frame !== null && !flatten(clip.widgets).some((w) => w.id === frame)) return frame;
  return clip.parent !== null && flatten(widgets).some((w) => w.id === clip.parent) ? clip.parent : null;
}

/** Whether keys typed now belong to a field, not to the console. */
export function isTyping(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el || typeof el.tagName !== 'string') return false;
  return ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName) || el.isContentEditable === true;
}

/** Whether a rectangle (console pixels) holds the whole of another. */
export function contains(outer: Rect, inner: Rect): boolean {
  return inner.x >= outer.x && inner.y >= outer.y && inner.x + inner.width <= outer.x + outer.width && inner.y + inner.height <= outer.y + outer.height;
}
export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Rectangle between two corners, in any order. */
export function rectBetween(a: { x: number; y: number }, b: { x: number; y: number }): Rect {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), width: Math.abs(a.x - b.x), height: Math.abs(a.y - b.y) };
}

const GRID_KEY = 'klight.vc.grid';

function loadGrid(): boolean {
  try {
    return localStorage.getItem(GRID_KEY) !== 'off';
  } catch {
    return true;
  }
}

class VcSelection {
  /** Selected widgets, the first one chosen first. */
  ids = $state<number[]>([]);
  /** What Ctrl+C took: whole trees, and where from. */
  clipboard = $state<{ widgets: Widget[]; parent: number | null; at: { x: number; y: number }; cut: boolean } | null>(null);
  /** Grid on: moves go by 10 px. */
  grid = $state(loadGrid());
  /** Movement of the widgets being dragged, shared so that they go together. */
  drag = $state<{ x: number; y: number } | null>(null);
  /** A drag is in progress (the pointer is down on a widget). */
  dragging = false;

  has(id: number): boolean {
    return this.ids.includes(id);
  }
  /** A click: that widget alone, or with Shift added to or taken from the others. */
  click(id: number, additive: boolean): void {
    if (!additive) this.ids = [id];
    else this.ids = this.has(id) ? this.ids.filter((i) => i !== id) : [...this.ids, id];
  }
  /** Start of a drag: a widget outside the selection becomes the selection. */
  grab(id: number): void {
    if (!this.has(id)) this.ids = [id];
  }
  set(ids: number[]): void {
    this.ids = ids;
  }
  clear(): void {
    this.ids = [];
  }
  /** The only selected widget, if it is one. */
  get single(): number | null {
    return this.ids.length === 1 ? (this.ids[0] ?? null) : null;
  }
  setGrid(on: boolean): void {
    this.grid = on;
    try {
      localStorage.setItem(GRID_KEY, on ? 'on' : 'off');
    } catch {
      // Not remembered; the toggle still works.
    }
  }
  /** Step of a move: 10 px on the grid, else 1. */
  snap(v: number): number {
    return this.grid ? Math.round(v / 10) * 10 : Math.round(v);
  }
  /** Ctrl+C: keeps copies of the selected trees. Returns how many. */
  copy(widgets: Widget[]): number {
    const picked = topLevel(widgets, this.ids);
    const first = picked[0];
    if (!first) return 0;
    const parent = parentOf(widgets, first.id) ?? null;
    // One parent only: a copy of widgets from several frames has no shape.
    const same = picked.filter((w) => (parentOf(widgets, w.id) ?? null) === parent);
    this.clipboard = { widgets: structuredClone($state.snapshot(same)) as Widget[], parent, at: topLeft(same), cut: false };
    return same.length;
  }
  /** Ctrl+X: as a copy, but the paste moves the widgets instead of copying them. */
  cut(widgets: Widget[]): number {
    const n = this.copy(widgets);
    if (this.clipboard && n > 0) this.clipboard.cut = true;
    return n;
  }
}

export const selection = new VcSelection();
