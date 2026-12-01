import { describe, expect, it } from 'vitest';
import { KeyForwarder, keyMessage } from './keyboard';
import { keyboardDevice } from './core';
import { describeInputMessage } from './show';
import type { InputMapping } from './protocol';

const bound = (code: string, mods: Partial<{ ctrl: boolean; shift: boolean; alt: boolean }> = {}): InputMapping => ({
  id: 1,
  device: keyboardDevice(),
  message: { type: 'key', code, ctrl: false, shift: false, alt: false, ...mods },
  target: { type: 'widget', id: 5 },
});

const ev = (code: string, extra: Record<string, unknown> = {}) => ({ code, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, repeat: false, target: null, ...extra });

function setup(mappings: InputMapping[], active = true) {
  const sent: [string, boolean, boolean, boolean, boolean][] = [];
  const f = new KeyForwarder(
    (code, m, down) => sent.push([code, m.ctrl, m.shift, m.alt, down]),
    () => mappings,
    () => active,
  );
  return { f, sent };
}

describe('keyMessage', () => {
  it('names the physical key and its modifiers', () => {
    expect(keyMessage(ev('KeyA', { shiftKey: true }))).toEqual({ type: 'key', code: 'KeyA', ctrl: false, shift: true, alt: false });
  });
  it('ignores a modifier alone and anything with Meta', () => {
    expect(keyMessage(ev('ShiftLeft', { shiftKey: true }))).toBeNull();
    expect(keyMessage(ev('ControlRight', { ctrlKey: true }))).toBeNull();
    expect(keyMessage(ev('KeyA', { metaKey: true }))).toBeNull();
  });
});

describe('KeyForwarder', () => {
  it('forwards the press and the release of a bound key', () => {
    const { f, sent } = setup([bound('KeyA')]);
    expect(f.keydown(ev('KeyA'))).toBe(true);
    expect(f.keyup(ev('KeyA'))).toBe(true);
    expect(sent).toEqual([
      ['KeyA', false, false, false, true],
      ['KeyA', false, false, false, false],
    ]);
  });

  it('does not press again on key repeat', () => {
    const { f, sent } = setup([bound('KeyA')]);
    f.keydown(ev('KeyA'));
    expect(f.keydown(ev('KeyA', { repeat: true }))).toBe(true);
    expect(f.keydown(ev('KeyA', { repeat: true }))).toBe(true);
    expect(sent).toHaveLength(1);
  });

  it('never presses on key repeat, even for a key it did not see go down', () => {
    // Held before Show mode began, or after everything was let go.
    const { f, sent } = setup([bound('KeyA')]);
    expect(f.keydown(ev('KeyA', { repeat: true }))).toBe(true);
    expect(f.keyup(ev('KeyA'))).toBe(false);
    expect(f.keydown(ev('KeyB', { repeat: true }))).toBe(false);
    expect(sent).toEqual([]);
  });

  it('leaves an unbound key, or one with other modifiers, to the browser', () => {
    const { f, sent } = setup([bound('KeyA')]);
    expect(f.keydown(ev('KeyB'))).toBe(false);
    expect(f.keydown(ev('KeyA', { shiftKey: true }))).toBe(false);
    expect(f.keyup(ev('KeyB'))).toBe(false);
    expect(sent).toEqual([]);
  });

  it('does nothing while a field has the focus or keys are not active', () => {
    const { f, sent } = setup([bound('KeyA')]);
    expect(f.keydown(ev('KeyA', { target: { tagName: 'INPUT' } }))).toBe(false);
    const off = setup([bound('KeyA')], false);
    expect(off.f.keydown(ev('KeyA'))).toBe(false);
    expect(sent).toEqual([]);
    expect(off.sent).toEqual([]);
  });

  it('releases with the modifiers the key went down with', () => {
    const { f, sent } = setup([bound('KeyA', { shift: true })]);
    f.keydown(ev('KeyA', { shiftKey: true }));
    f.keyup(ev('KeyA')); // Shift was let go first
    expect(sent.at(-1)).toEqual(['KeyA', false, true, false, false]);
  });

  it('lets go of every key held', () => {
    const { f, sent } = setup([bound('KeyA'), bound('KeyB')]);
    f.keydown(ev('KeyA'));
    f.keydown(ev('KeyB'));
    f.releaseAll();
    f.releaseAll();
    expect(sent.filter((s) => !s[4]).map((s) => s[0])).toEqual(['KeyA', 'KeyB']);
  });
});

describe('describeInputMessage', () => {
  it('writes a key with its modifiers', () => {
    expect(describeInputMessage({ type: 'key', code: 'KeyA', ctrl: true, shift: true, alt: false })).toBe('Ctrl+Shift+A');
    expect(describeInputMessage({ type: 'key', code: 'ArrowUp', ctrl: false, shift: false, alt: false })).toBe('↑');
    expect(describeInputMessage({ type: 'key', code: 'Digit1', ctrl: false, shift: false, alt: true })).toBe('Alt+1');
  });
});
