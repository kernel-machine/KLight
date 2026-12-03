import { describe, expect, it } from 'vitest';
import { functionLocked, isDetached, modeBadge, sandboxView, widgetLocked } from './sandbox';
import type { SystemStatus } from './protocol';

function status(sandbox: Partial<SystemStatus['sandbox']>): SystemStatus {
  return {
    sandbox: {
      open: false,
      read_only: { functions: [], groups: [], palettes: [], widgets: [] },
      owner: null,
      orphaned: false,
      edits: 0,
      committing: false,
      restore: null,
      notice: null,
      detached: [],
      ...sandbox,
    },
  } as unknown as SystemStatus;
}

describe('sandboxView', () => {
  it('is closed without a status or a sandbox', () => {
    expect(sandboxView(null, 1)).toMatchObject({ open: false, mine: false, other: false, restore: null });
    expect(sandboxView(status({}), 1).open).toBe(false);
  });

  it('tells the owner from the other clients, by the id the engine gave', () => {
    const s = status({ open: true, owner: 3, edits: 2 });
    expect(sandboxView(s, 3)).toMatchObject({ open: true, mine: true, other: false, edits: 2 });
    expect(sandboxView(s, 4)).toMatchObject({ open: true, mine: false, other: true });
    expect(sandboxView(s, null).mine).toBe(false);
  });

  it('shows what plays on the live as read-only to the owner only', () => {
    const s = status({
      open: true,
      owner: 1,
      read_only: { functions: [3, 4], groups: [], palettes: [], widgets: [9] },
    });
    const mine = sandboxView(s, 1);
    expect(functionLocked(mine, 3)).toBe(true);
    expect(functionLocked(mine, 5)).toBe(false);
    expect(widgetLocked(mine, 9)).toBe(true);
    expect(widgetLocked(sandboxView(s, 2), 9)).toBe(false);
  });

  it('marks what the owner played as detached from the live, for the owner only', () => {
    const s = status({ open: true, owner: 1, detached: [{ type: 'function', id: 3 }, { type: 'fader', widget: 9 }] });
    const mine = sandboxView(s, 1);
    expect(isDetached(mine, { type: 'function', id: 3 })).toBe(true);
    expect(isDetached(mine, { type: 'function', id: 9 })).toBe(false);
    expect(isDetached(mine, { type: 'fader', widget: 9 })).toBe(true);
    expect(isDetached(mine, { type: 'palette', widget: 9 })).toBe(false);
    expect(isDetached(mine, null)).toBe(false);
    expect(isDetached(sandboxView(s, 2), { type: 'function', id: 3 })).toBe(false);
  });

  it('offers a saved sandbox and says why one was dropped', () => {
    expect(sandboxView(status({ restore: 4 }), 1).restore).toBe(4);
    expect(sandboxView(status({ notice: 'no longer fits' }), 1).notice).toBe('no longer fits');
  });

  it('the status bar says Sandbox in place of the mode, for its owner', () => {
    const v = sandboxView(status({ open: true, owner: 1 }), 1);
    expect(modeBadge('Show', v)).toBe('Sandbox');
    expect(modeBadge('Show', sandboxView(status({ open: true, owner: 1 }), 2))).toBe('Show');
    expect(modeBadge('Design', sandboxView(null, 1))).toBe('Design');
  });
});
