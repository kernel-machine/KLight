import { describe, expect, it } from 'vitest';
import { folderPath, movesSomething, moveTargets, pick, pickMode, shownPicks } from './fxSelection';
import type { FunctionFolder } from './protocol';

const ORDER = [10, 11, 12, 20, 21];

const folder = (id: number, category: FunctionFolder['category'], name: string, parent: number | null = null): FunctionFolder => ({
  id,
  category,
  name,
  parent,
});

describe('picking functions in the FX tree', () => {
  it('reads the keys of the click', () => {
    const keys = { ctrlKey: false, metaKey: false, shiftKey: false };
    expect(pickMode(keys)).toBe('one');
    expect(pickMode({ ...keys, ctrlKey: true })).toBe('toggle');
    expect(pickMode({ ...keys, metaKey: true })).toBe('toggle');
    expect(pickMode({ ...keys, shiftKey: true, ctrlKey: true })).toBe('range');
  });

  it('a plain click picks only that row', () => {
    expect([...pick(new Set([10, 11]), ORDER, 10, 12, 'one')]).toEqual([12]);
  });

  it('Ctrl or ⌘ adds a row, or takes it back', () => {
    const two = pick(new Set([10]), ORDER, 10, 20, 'toggle');
    expect([...two].sort()).toEqual([10, 20]);
    expect([...pick(two, ORDER, 10, 10, 'toggle')]).toEqual([20]);
  });

  it('Shift picks every row shown between the anchor and the click, either way', () => {
    expect([...pick(new Set([11]), ORDER, 11, 20, 'range')]).toEqual([11, 12, 20]);
    expect([...pick(new Set([20]), ORDER, 20, 10, 'range')]).toEqual([10, 11, 12, 20]);
  });

  it('a range without an anchor shown picks only the click', () => {
    expect([...pick(new Set(), ORDER, null, 12, 'range')]).toEqual([12]);
    expect([...pick(new Set([99]), ORDER, 99, 12, 'range')]).toEqual([12]);
  });

  // Review of #67: rows picked and then hidden in a collapsed folder were
  // still deleted or moved by the bar, out of sight.
  it('acts only on the picked rows the tree shows, in its order', () => {
    expect(shownPicks(new Set([21, 10, 99]), ORDER)).toEqual([10, 21]);
    expect(shownPicks(new Set([99]), ORDER)).toEqual([]);
  });
});

describe('where picked functions can move', () => {
  const folders = [folder(1, 'scene', 'Act 1'), folder(2, 'scene', 'Song A', 1), folder(3, 'chaser', 'Chases')];

  it('into the folders of their type', () => {
    expect(moveTargets(folders, ['scene', 'scene']).map((f) => f.id)).toEqual([1, 2]);
    expect(moveTargets(folders, ['chaser']).map((f) => f.id)).toEqual([3]);
  });

  it('into no folder when they are of several types', () => {
    expect(moveTargets(folders, ['scene', 'chaser'])).toEqual([]);
    expect(moveTargets(folders, [])).toEqual([]);
  });

  // Review of #67: dropping picked functions where they already are took an
  // undo step that changed nothing.
  it('only when one of them is elsewhere', () => {
    const at = (...folders: (number | null)[]) => folders.map((folder) => ({ folder }));
    expect(movesSomething(at(1, 1), 1)).toBe(false);
    expect(movesSomething(at(null, null), null)).toBe(false);
    expect(movesSomething(at(1, null), 1)).toBe(true);
    expect(movesSomething(at(1), null)).toBe(true);
  });

  it('names a folder with its parents', () => {
    expect(folderPath(folders, 2)).toBe('Act 1 / Song A');
    expect(folderPath(folders, 3)).toBe('Chases');
    expect(folderPath(folders, 42)).toBe('');
  });
});
