import { describe, expect, it } from 'vitest';
import { answer, buildDraft, newScan, newWizardData, paletteOf, probeFrame, ProbeSession, profileId, simpleLed, stop, WIZARD_SOURCE, type Reply, type WizardData } from './profileWizard';

const scanOf = (...replies: Reply[]) => replies.reduce((s, r) => answer(s, r), newScan());
const color = (hex: string): Reply => ({ type: 'color', hex });
const off: Reply = { type: 'off' };
const same: Reply = { type: 'same' };

describe('palette scan', () => {
  it('starts at value 0 and moves up by one per answer', () => {
    expect(newScan().next).toBe(0);
    expect(scanOf(off, color('#00ff00')).next).toBe(2);
  });

  it('keeps the lowest value of each color, and a dark LED as black', () => {
    const s = scanOf(off, color('#00ff00'), same, color('#ff0000'), color('#00ff00'), off);
    expect(paletteOf(s)).toEqual([
      { value: 0, color: '#000000' },
      { value: 1, color: '#00ff00' },
      { value: 3, color: '#ff0000' },
    ]);
  });

  it('"same as previous" with nothing before it is a dark LED', () => {
    expect(paletteOf(scanOf(same))).toEqual([{ value: 0, color: '#000000' }]);
  });

  it('is case-insensitive about colors', () => {
    expect(paletteOf(scanOf(color('#FF0000'), color('#ff0000')))).toEqual([{ value: 0, color: '#ff0000' }]);
  });

  it('stops where the user says, and then takes no more answers', () => {
    const s = stop(scanOf(color('#ff0000')));
    expect(s.done).toBe(true);
    expect(answer(s, color('#00ff00'))).toBe(s);
    expect(paletteOf(s)).toEqual([{ value: 0, color: '#ff0000' }]);
  });

  it('ends after value 127', () => {
    let s = newScan();
    for (let i = 0; i < 127; i++) s = answer(s, same);
    expect(s.done).toBe(false);
    s = answer(s, same);
    expect(s.done).toBe(true);
    expect(s.answers).toHaveLength(128);
  });
});

describe('probe frames', () => {
  it('is a note-on or a controller change on the channel of the control', () => {
    expect(probeFrame({ type: 'midi_note', channel: 0, note: 11 }, 127)).toEqual([0x90, 11, 127]);
    expect(probeFrame({ type: 'midi_note', channel: 6, note: 82 }, 5)).toEqual([0x96, 82, 5]);
    expect(probeFrame({ type: 'midi_cc', channel: 1, controller: 7 }, 64)).toEqual([0xb1, 7, 64]);
    expect(probeFrame({ type: 'os2l_cmd', id: 1 }, 1)).toBeNull();
  });

  it('describes a plain LED of a note or a controller', () => {
    expect(simpleLed({ type: 'midi_note', channel: 0, note: 82 }, 1)).toEqual({ note: true, index: 82, on: 1 });
    expect(simpleLed({ type: 'midi_cc', channel: 0, controller: 3 }, 127)).toEqual({ note: false, index: 3, on: 127 });
    expect(simpleLed({ type: 'os2l_cmd', id: 1 }, 1)).toBeNull();
  });
});

describe('the draft', () => {
  const data = (over: Partial<WizardData>): WizardData => ({ ...newWizardData(), name: ' My pad ', ...over });

  it('makes a palette from the scan', () => {
    const d = buildDraft(data({ kind: 'palette', scan: scanOf(off, color('#ff0000')), dim: 0.3, simple: [{ note: true, index: 82, on: 1 }] }));
    expect(d).toEqual({
      name: 'My pad',
      source: WIZARD_SOURCE,
      tested_on_hardware: true,
      kind: 'palette',
      colors: [
        { value: 0, color: '#000000' },
        { value: 1, color: '#ff0000' },
      ],
      simple_leds: [{ note: true, index: 82, on: 1 }],
      inactive_brightness: 0.3,
    });
  });

  it('makes an on/off profile without plain LEDs', () => {
    const d = buildDraft(data({ kind: 'on_off', on: 100, off: 4, simple: [{ note: true, index: 1, on: 1 }] }));
    expect(d).toMatchObject({ kind: 'on_off', on: 100, off: 4, simple_leds: [] });
  });

  it('makes a SysEx profile from the template', () => {
    const d = buildDraft(data({ kind: 'sysex', template: ' F0 7D {index} {r} {g} {b} F7 ', max: 63 }));
    expect(d).toMatchObject({ kind: 'rgb_sysex', template: 'F0 7D {index} {r} {g} {b} F7', max: 63 });
  });
});

describe('profile ids', () => {
  it('turns a name into a file name', () => {
    expect(profileId('My Pad (v2)!', [])).toBe('my-pad-v2');
    expect(profileId('   ', [])).toBe('my-controller');
    expect(profileId('Ünï', [])).toBe('n');
    expect(profileId('x'.repeat(100), [])).toHaveLength(56);
  });

  it('is unique among the taken ones', () => {
    expect(profileId('Pad', ['pad'])).toBe('pad-2');
    expect(profileId('Pad', ['pad', 'pad-2'])).toBe('pad-3');
  });
});

describe('the test in progress', () => {
  const link = () => {
    const log: string[] = [];
    return { log, probe: (d: string, b: number[]) => log.push(`probe ${d} ${b}`), probeEnd: (d: string) => log.push(`end ${d}`) };
  };

  it('ends a test once, however often the wizard says so', () => {
    const l = link();
    const s = new ProbeSession(l, 'Pad');
    s.send([0x90, 1, 2]);
    s.end();
    s.end();
    expect(l.log).toEqual(['probe Pad 144,1,2', 'end Pad']);
  });

  it('has nothing to end before the first probe, and sends nothing for no bytes', () => {
    const l = link();
    const s = new ProbeSession(l, 'Pad');
    s.send(null);
    s.end();
    expect(l.log).toEqual([]);
  });

  it('can be used again after it ended', () => {
    const l = link();
    const s = new ProbeSession(l, 'Pad');
    s.send([0x90, 1, 2]);
    s.end();
    s.send([0x90, 1, 3]);
    s.end();
    expect(l.log.filter((x) => x.startsWith('end'))).toHaveLength(2);
  });
});
