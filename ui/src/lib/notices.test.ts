import { describe, expect, it } from 'vitest';
import { MAX_NOTICES, withNotice, type Notice } from './notices';

describe('withNotice', () => {
  it('adds a new notice at the end', () => {
    const r = withNotice([{ id: 1, text: 'a', kind: 'info' }], 'b', 'warning', 2);
    expect(r.id).toBe(2);
    expect(r.notices).toEqual([
      { id: 1, text: 'a', kind: 'info' },
      { id: 2, text: 'b', kind: 'warning' },
    ]);
  });

  it('keeps one notice for the same message reported again', () => {
    let notices: Notice[] = [];
    let id = 0;
    for (let i = 0; i < 60; i++) {
      const r = withNotice(notices, 'Spot 1 cannot pan', 'warning', ++id);
      notices = r.notices;
      expect(r.id).toBe(1);
    }
    expect(notices).toEqual([{ id: 1, text: 'Spot 1 cannot pan', kind: 'warning' }]);
  });

  it('tells apart the same text of another kind', () => {
    const r = withNotice([{ id: 1, text: 'x', kind: 'warning' }], 'x', 'error', 2);
    expect(r.notices).toHaveLength(2);
  });

  it('drops the oldest beyond the limit', () => {
    let notices: Notice[] = [];
    for (let i = 1; i <= MAX_NOTICES + 2; i++) notices = withNotice(notices, `n${i}`, 'info', i).notices;
    expect(notices.map((n) => n.id)).toEqual([3, 4, 5, 6, 7]);
  });
});
