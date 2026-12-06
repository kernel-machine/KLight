import { describe, expect, it } from 'vitest';
import { HeldPress } from './heldPress';

function held() {
  const released: Array<[number, boolean]> = [];
  let n = 0;
  const h = new HeldPress((gone) => released.push([++n, gone]));
  return { h, released };
}

const accepted = Promise.resolve(true);
const refused = Promise.resolve(false);
/** Lets the answers to the presses come in. */
const settle = () => new Promise((r) => setTimeout(r, 0));

describe('HeldPress', () => {
  it('releases once, whatever ends the press first (lifted, cancelled, capture lost)', async () => {
    const { h, released } = held();
    expect(h.press(1, accepted)).toBe(true);
    h.end(1); // pointerup
    h.end(1); // lostpointercapture that follows it
    await settle();
    expect(released).toEqual([[1, false]]);
  });

  it('a second finger on a held button neither presses nor releases it', async () => {
    const { h, released } = held();
    expect(h.press(1, accepted)).toBe(true);
    expect(h.press(2, accepted)).toBe(false);
    h.end(2);
    await settle();
    expect(released).toEqual([]);
    h.end(1);
    await settle();
    expect(released).toEqual([[1, false]]);
  });

  it('releases what is held when the button goes away (page changed, screen left)', async () => {
    const { h, released } = held();
    h.press(1, accepted);
    h.end();
    h.end();
    await settle();
    expect(released).toEqual([[1, true]]);
  });

  it('can be pressed again after a release', async () => {
    const { h, released } = held();
    h.press(1, accepted);
    h.end(1);
    expect(h.press(3, accepted)).toBe(true);
    h.end(3);
    await settle();
    expect(released).toEqual([
      [1, false],
      [2, false],
    ]);
  });

  it('does not release a press the engine refused (one error, not two)', async () => {
    const { h, released } = held();
    h.press(1, refused);
    h.end(1);
    await settle();
    expect(released).toEqual([]);
  });

  it('a release lifted before the press is answered waits for it', async () => {
    const { h, released } = held();
    let answer!: (ok: boolean) => void;
    h.press(1, new Promise((r) => (answer = r)));
    h.end(1);
    await settle();
    expect(released).toEqual([]);
    answer(true);
    await settle();
    expect(released).toEqual([[1, false]]);
  });
});
