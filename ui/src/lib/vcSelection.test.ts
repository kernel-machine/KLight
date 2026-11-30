import { beforeEach, describe, expect, it } from 'vitest';
import { contains, isTyping, pastePosition, pasteParent, rectBetween, selection, topLevel, parentOf } from './vcSelection.svelte';
import type { Widget } from './protocol';

const w = (id: number, x = 0, y = 0, children: Widget[] = []) => ({ id, kind: { type: 'label' }, props: { x, y, width: 10, height: 10, page: 0 }, function: null, children }) as unknown as Widget;
const tree = [w(1, 5, 6, [w(2, 10, 24), w(3, 30, 24)]), w(4, 100, 100)];

beforeEach(() => {
  selection.clear();
  selection.clipboard = null;
});

describe('selection', () => {
  it('a click selects one, Shift toggles', () => {
    selection.click(1, false);
    selection.click(4, true);
    expect(selection.ids).toEqual([1, 4]);
    selection.click(1, true);
    expect(selection.ids).toEqual([4]);
    selection.click(2, false);
    expect(selection.ids).toEqual([2]);
    expect(selection.single).toBe(2);
  });
  it('grabbing a widget outside the selection selects it alone, inside keeps the selection', () => {
    selection.set([1, 4]);
    selection.grab(4);
    expect(selection.ids).toEqual([1, 4]);
    selection.grab(2);
    expect(selection.ids).toEqual([2]);
  });
});

describe('clipboard', () => {
  it('keeps the top-level selected ones only: a frame brings its children', () => {
    selection.set([1, 2, 4]);
    expect(topLevel(tree, selection.ids).map((x) => x.id)).toEqual([1, 4]);
    expect(selection.copy(tree)).toBe(2);
    expect(selection.clipboard?.widgets.map((x) => x.id)).toEqual([1, 4]);
    expect(selection.clipboard?.widgets[0]?.children).toHaveLength(2);
  });
  it('copies from one parent only, and remembers it with the top left', () => {
    selection.set([3, 2]);
    selection.copy(tree);
    expect(selection.clipboard).toMatchObject({ parent: 1, at: { x: 10, y: 24 } });
    selection.set([2, 4]);
    expect(selection.copy(tree)).toBe(1);
  });
  it('a copy is not tied to the console', () => {
    selection.set([4]);
    selection.copy(tree);
    expect(selection.clipboard?.widgets[0]).not.toBe(tree[1]);
  });
  it('knows the parent of a widget', () => {
    expect(parentOf(tree, 2)).toBe(1);
    expect(parentOf(tree, 4)).toBeNull();
    expect(parentOf(tree, 9)).toBeUndefined();
  });
});

describe('cut', () => {
  it('is a copy marked to be moved, and a new copy is not', () => {
    selection.set([4]);
    expect(selection.cut(tree)).toBe(1);
    expect(selection.clipboard?.cut).toBe(true);
    selection.copy(tree);
    expect(selection.clipboard?.cut).toBe(false);
    selection.clear();
    selection.clipboard = null;
    expect(selection.cut(tree)).toBe(0);
    expect(selection.clipboard).toBeNull();
  });
});

describe('paste position', () => {
  it('goes a little off the originals in the same parent, else in the corner', () => {
    const from = { parent: 1, at: { x: 10, y: 24 } };
    expect(pastePosition(from, 1)).toEqual({ x: 30, y: 44 });
    expect(pastePosition(from, null)).toEqual({ x: 20, y: 20 });
    expect(pastePosition(from, 7)).toEqual({ x: 10, y: 24 });
    expect(pastePosition({ parent: null, at: { x: 5, y: 5 } }, null)).toEqual({ x: 25, y: 25 });
  });
});

describe('paste parent', () => {
  const clip = (ids: Widget[], parent: number | null) => ({ widgets: ids, parent });
  it('goes into the selected frame, unless that frame is what was copied', () => {
    // Copy of the frame 1 itself (from the console): pasting with it selected stays on the console.
    expect(pasteParent(clip([tree[0]!], null), 1, tree)).toBeNull();
    // Copy of a button of the console, frame 1 selected: into the frame.
    expect(pasteParent(clip([tree[1]!], null), 1, tree)).toBe(1);
    // A frame under the copied one counts as the copied one.
    const outer = w(10, 0, 0, [w(11)]);
    expect(pasteParent(clip([outer], null), 11, [outer])).toBeNull();
  });
  it('without a frame selected, goes back where it was copied from', () => {
    expect(pasteParent(clip([tree[0]!.children[0]!], 1), null, tree)).toBe(1);
    expect(pasteParent(clip([tree[1]!], null), null, tree)).toBeNull();
    // The parent is gone: the console.
    expect(pasteParent(clip([w(2)], 99), null, tree)).toBeNull();
  });
});

describe('keys and geometry', () => {
  it('shortcuts are ignored in fields', () => {
    expect(isTyping({ tagName: 'INPUT' } as unknown as EventTarget)).toBe(true);
    expect(isTyping({ tagName: 'SELECT' } as unknown as EventTarget)).toBe(true);
    expect(isTyping({ tagName: 'DIV', isContentEditable: true } as unknown as EventTarget)).toBe(true);
    expect(isTyping({ tagName: 'DIV' } as unknown as EventTarget)).toBe(false);
    expect(isTyping(null)).toBe(false);
  });
  it('a band holds only what is wholly inside', () => {
    const band = rectBetween({ x: 50, y: 50 }, { x: 0, y: 0 });
    expect(band).toEqual({ x: 0, y: 0, width: 50, height: 50 });
    expect(contains(band, { x: 10, y: 10, width: 40, height: 40 })).toBe(true);
    expect(contains(band, { x: 10, y: 10, width: 41, height: 40 })).toBe(false);
  });
  it('the grid snaps moves to 10 px, off to 1 px', () => {
    selection.setGrid(true);
    expect(selection.snap(14)).toBe(10);
    expect(selection.snap(16)).toBe(20);
    selection.setGrid(false);
    expect(selection.snap(14)).toBe(14);
    selection.setGrid(true);
  });
});
