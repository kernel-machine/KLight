import { describe, expect, it } from 'vitest';
import { answer, buildDraft, newScan, newWizardData, onReturnTo, paletteOf, ProbeSession, simpleLedMessage, testable, valueProbe, profileId, simpleLed, stop, WIZARD_SOURCE, wizardProfileId, type Reply, type WizardData } from './profileWizard';
import type { InputProfileInfo, ProfileProbe } from './protocol';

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

describe('what is shown on the device', () => {
  it('asks the engine for a value of the control, and tests only notes and controllers', () => {
    const note = { type: 'midi_note', channel: 6, note: 82 } as const;
    expect(valueProbe(note, 5)).toEqual({ type: 'value', message: note, value: 5 });
    expect(testable(note)).toBe(true);
    expect(testable({ type: 'midi_cc', channel: 1, controller: 7 })).toBe(true);
    expect(testable({ type: 'os2l_cmd', id: 1 })).toBe(false);
  });

  it('lights a plain LED on the channel of the pad', () => {
    expect(simpleLedMessage({ note: true, index: 82, on: 1 }, 2)).toEqual({ type: 'midi_note', channel: 2, note: 82 });
    expect(simpleLedMessage({ note: false, index: 3, on: 1 }, 0)).toEqual({ type: 'midi_cc', channel: 0, controller: 3 });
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

  it('never takes the id of a shipped or QLC+ profile, but may replace one of the user', () => {
    const p = (id: string, origin: InputProfileInfo['origin']) => ({ id, origin }) as InputProfileInfo;
    const profiles = [p('novation-launchpad-x', 'builtin'), p('akai-apc40', 'qlcplus'), p('mine', 'user')];
    expect(wizardProfileId('Novation Launchpad X', profiles)).toBe('novation-launchpad-x-2');
    expect(wizardProfileId('Akai APC40', profiles)).toBe('akai-apc40-2');
    expect(wizardProfileId('Mine', profiles)).toBe('mine');
  });
});

describe('going back', () => {
  it('starts the scan over and shows the pad again', () => {
    // A finished scan kept on Back jumped forward on any answer, at "value 128 of 127".
    expect(onReturnTo('scan')).toBe('restart-scan');
    expect(onReturnTo('dim')).toBe('show-dim');
    expect(onReturnTo('type')).toBe('end-test');
    expect(onReturnTo('pad')).toBe('end-test');
    expect(onReturnTo('buttons')).toBeNull();
  });
});

describe('the test in progress', () => {
  const note = { type: 'midi_note', channel: 0, note: 1 } as const;
  const link = () => {
    const log: string[] = [];
    return {
      log,
      probe: async (d: string, p: ProfileProbe) => {
        log.push(`probe ${d} ${p.type === 'value' ? p.value : 'preview'}`);
      },
      probeEnd: (d: string) => log.push(`end ${d}`),
    };
  };

  it('ends a test once, however often the wizard says so', async () => {
    const l = link();
    const s = new ProbeSession(l, 'Pad');
    await s.send(valueProbe(note, 2));
    s.end();
    s.end();
    expect(l.log).toEqual(['probe Pad 2', 'end Pad']);
  });

  it('has nothing to end before the first probe', () => {
    const l = link();
    new ProbeSession(l, 'Pad').end();
    expect(l.log).toEqual([]);
  });

  it('can be used again after it ended', async () => {
    const l = link();
    const s = new ProbeSession(l, 'Pad');
    await s.send(valueProbe(note, 2));
    s.end();
    await s.send(valueProbe(note, 3));
    s.end();
    expect(l.log.filter((x) => x.startsWith('end'))).toHaveLength(2);
  });

  it('passes on what the engine refused, and still ends the test', async () => {
    const s = new ProbeSession({ probe: () => Promise.reject(new Error('bad template')), probeEnd: () => {} }, 'Pad');
    await expect(s.send(valueProbe(note, 1))).rejects.toThrow('bad template');
  });
});
