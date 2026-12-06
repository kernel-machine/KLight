import { describe, expect, it } from 'vitest';
import { trackStartup } from './startupMarks';

type S = { connection: string; show: unknown };

function harness(initial: S) {
  const listeners = new Set<(s: S) => void>();
  const marks: string[] = [];
  const frames: (() => void)[] = [];
  trackStartup(
    (f) => {
      listeners.add(f);
      f(initial);
      return () => listeners.delete(f);
    },
    (m) => marks.push(m),
    (f) => frames.push(f),
  );
  const emit = (s: S) => [...listeners].forEach((l) => l(s));
  const runFrames = () => {
    while (frames.length) frames.shift()?.();
  };
  return { listeners, marks, emit, runFrames };
}

describe('startup marks', () => {
  it('marks the welcome, the show and the frame after it, once each', () => {
    const h = harness({ connection: 'connecting', show: null });
    expect(h.marks).toEqual([]);
    h.emit({ connection: 'connected', show: null });
    h.emit({ connection: 'connected', show: { id: 1 } });
    expect(h.marks).toEqual(['engine welcome', 'show received']);
    h.runFrames();
    expect(h.marks).toEqual(['engine welcome', 'show received', 'first frame with the show']);
    expect(h.listeners.size).toBe(0);
    h.emit({ connection: 'connected', show: { id: 2 } });
    expect(h.marks).toHaveLength(3);
  });

  it('stops watching when the show is there at once', () => {
    const h = harness({ connection: 'connected', show: { id: 1 } });
    expect(h.marks).toEqual(['engine welcome', 'show received']);
    expect(h.listeners.size).toBe(0);
  });
});
