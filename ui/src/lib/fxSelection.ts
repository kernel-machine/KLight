// Several functions picked together in the FX tree, to delete them or move
// them into a folder at once. Only which rows are picked lives here: what is
// allowed is decided by the core (`remove_functions`, `move_functions`).

import type { FunctionCategory, FunctionFolder } from './protocol';

/** How a click on a row changes what is picked. */
export type PickMode = 'one' | 'toggle' | 'range';

/** The mode a click asks for: Ctrl/⌘ adds or takes one row, Shift a range. */
export function pickMode(e: { ctrlKey: boolean; metaKey: boolean; shiftKey: boolean }): PickMode {
  if (e.shiftKey) return 'range';
  if (e.ctrlKey || e.metaKey) return 'toggle';
  return 'one';
}

/**
 * What is picked after a click on `id`. `order` is the rows as they are shown
 * (the range runs between them), `anchor` the row the range starts from.
 */
export function pick(picked: ReadonlySet<number>, order: readonly number[], anchor: number | null, id: number, mode: PickMode): Set<number> {
  if (mode === 'toggle') {
    const next = new Set(picked);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    return next;
  }
  if (mode === 'range' && anchor !== null) {
    const from = order.indexOf(anchor);
    const to = order.indexOf(id);
    if (from >= 0 && to >= 0) {
      const [a, b] = from <= to ? [from, to] : [to, from];
      return new Set(order.slice(a, b + 1));
    }
  }
  return new Set([id]);
}

/**
 * The picked functions the tree shows, in its order: rows hidden in a
 * collapsed folder or type are not deleted or moved out of sight.
 */
export function shownPicks(picks: ReadonlySet<number>, order: readonly number[]): number[] {
  return order.filter((id) => picks.has(id));
}

/** Whether moving these functions into `folder` changes anything (else no undo step is spent). */
export function movesSomething(functions: readonly { folder: number | null }[], folder: number | null): boolean {
  return functions.some((f) => (f.folder ?? null) !== folder);
}

/**
 * The folders the picked functions can all move into: those of their type,
 * when they are all of one type (a folder holds one type only).
 */
export function moveTargets(folders: readonly FunctionFolder[], categories: readonly FunctionCategory[]): FunctionFolder[] {
  const types = new Set(categories);
  if (types.size !== 1) return [];
  const [type] = types;
  return folders.filter((f) => f.category === type);
}

/** A folder named with the folders it is in: "Act 1 / Song A". */
export function folderPath(folders: readonly FunctionFolder[], id: number): string {
  const byId = new Map(folders.map((f) => [f.id, f]));
  const names: string[] = [];
  let at = byId.get(id);
  // The bound stops a loop in a damaged show.
  for (let i = 0; at && i < 64; i++) {
    names.unshift(at.name);
    at = at.parent === null ? undefined : byId.get(at.parent);
  }
  return names.join(' / ');
}
