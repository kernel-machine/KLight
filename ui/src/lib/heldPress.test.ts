import { describe, expect, it } from 'vitest';
import { HeldPress } from './heldPress';

function held() {
  const released: number[] = [];
  let n = 0;
  const h = new HeldPress(() => released.push(++n));
  return { h, released };
}

describe('HeldPress', () => {
  it('releases once, whatever ends the press first (lifted, cancelled, capture lost)', () => {
    const { h, released } = held();
    expect(h.press(1)).toBe(true);
    h.end(1); // pointerup
    h.end(1); // lostpointercapture that follows it
    expect(released).toEqual([1]);
  });

  it('a second finger on a held button neither presses nor releases it', () => {
    const { h, released } = held();
    expect(h.press(1)).toBe(true);
    expect(h.press(2)).toBe(false);
    h.end(2);
    expect(released).toEqual([]);
    h.end(1);
    expect(released).toEqual([1]);
  });

  it('releases what is held when the button goes away (page changed, screen left)', () => {
    const { h, released } = held();
    h.press(1);
    h.end();
    expect(released).toEqual([1]);
    h.end();
    expect(released).toEqual([1]);
  });

  it('can be pressed again after a release', () => {
    const { h, released } = held();
    h.press(1);
    h.end(1);
    expect(h.press(3)).toBe(true);
    h.end(3);
    expect(released).toEqual([1, 2]);
  });
});
