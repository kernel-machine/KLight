import { describe, expect, it } from 'vitest';
import { compareMessages, controllerRows, groupMappings, grownDevices, justMoved, matchesQuery, mappingsOfWidget, newDevice, newOs2lInput, OS2L_PORT, sharedWith, withLearned } from './inputs';
import { describeInputMessage } from './show';
import type { InputDeviceConfig, InputInfo, InputMapping, InputMessage, VirtualConsole, Widget } from './protocol';

const info = (name: string, over: Partial<InputInfo> = {}): InputInfo => ({ name, kind: 'midi', connected: true, events: 0, last_message: null, ...over });
const dev = (name: string, over: Partial<InputDeviceConfig> = {}): InputDeviceConfig => ({
  name,
  kind: { type: 'midi' },
  profile: null,
  feedback_active: null,
  feedback_inactive: null,
  ...over,
});
const map = (id: number, device: string): InputMapping => ({
  id,
  device,
  message: { type: 'midi_cc', channel: 0, controller: id },
  target: { type: 'grand_master' },
});

describe('controllerRows', () => {
  it('is empty with nothing', () => {
    expect(controllerRows([], [], [])).toEqual([]);
  });

  it('merges a detected and configured controller by name', () => {
    const rows = controllerRows([info('A')], [dev('A')], [map(1, 'A'), map(2, 'A')]);
    expect(rows).toHaveLength(1);
    expect(rows[0].detected?.name).toBe('A');
    expect(rows[0].config).toEqual({ device: dev('A'), index: 0 });
    expect(rows[0].mappings).toBe(2);
  });

  it('keeps a detected controller that is not configured', () => {
    const [r] = controllerRows([info('A')], [], []);
    expect(r.detected).not.toBeNull();
    expect(r.config).toBeNull();
    expect(r.mappings).toBe(0);
  });

  it('keeps a configured controller that is not detected', () => {
    const [r] = controllerRows([], [dev('A')], []);
    expect(r.detected).toBeNull();
    expect(r.config?.index).toBe(0);
  });

  it('keeps a controller only named by mappings', () => {
    const [r] = controllerRows([], [], [map(1, 'Gone')]);
    expect(r.name).toBe('Gone');
    expect(r.detected).toBeNull();
    expect(r.config).toBeNull();
    expect(r.mappings).toBe(1);
  });

  it('takes the kind from the detected input, else midi', () => {
    expect(controllerRows([info('O', { kind: 'other' })], [], [])[0].kind).toBe('other');
    expect(controllerRows([], [dev('M')], [])[0].kind).toBe('midi');
    expect(controllerRows([], [], [map(1, 'X')])[0].kind).toBe('midi');
  });

  it('takes the kind of an unknown controller from what its mappings send', () => {
    const only = (message: InputMessage) => controllerRows([], [], [{ ...map(1, 'X'), message }])[0].kind;
    expect(only({ type: 'os2l_button', name: 'a', page: '' })).toBe('os2l');
    expect(only({ type: 'os2l_cmd', id: 1 })).toBe('os2l');
  });

  it('orders configured (config order), then detected-only, then mapping-only, ties by name', () => {
    const rows = controllerRows(
      [info('D2'), info('D1'), info('C1')],
      [dev('C2'), dev('C1')],
      [map(1, 'M2'), map(2, 'M1'), map(3, 'D1')],
    );
    expect(rows.map((r) => r.name)).toEqual(['C2', 'C1', 'D1', 'D2', 'M1', 'M2']);
  });
});

describe('grownDevices', () => {
  it('lists the devices whose event counter grew', () => {
    const prev = new Map([['A', 1], ['B', 5]]);
    expect(grownDevices(prev, [info('A', { events: 2 }), info('B', { events: 5 })])).toEqual(['A']);
  });

  it('ignores a device seen for the first time', () => {
    expect(grownDevices(new Map(), [info('A', { events: 7 })])).toEqual([]);
  });
});

const cc = (channel: number, controller: number): InputMessage => ({ type: 'midi_cc', channel, controller });
const note = (channel: number, n: number): InputMessage => ({ type: 'midi_note', channel, note: n });
const djButton = (name: string, page = ''): InputMessage => ({ type: 'os2l_button', name, page });
const djCmd = (id: number): InputMessage => ({ type: 'os2l_cmd', id });
const sortMsgs = (ms: InputMessage[]) => [...ms].sort(compareMessages);

describe('compareMessages', () => {
  it('puts notes before CCs', () => {
    expect(sortMsgs([cc(0, 1), note(0, 60)])).toEqual([note(0, 60), cc(0, 1)]);
  });
  it('compares numbers numerically', () => {
    expect(sortMsgs([cc(0, 10), cc(0, 2)])).toEqual([cc(0, 2), cc(0, 10)]);
    expect(sortMsgs([note(0, 100), note(0, 9)])).toEqual([note(0, 9), note(0, 100)]);
  });
  it('orders by channel first, then number', () => {
    expect(sortMsgs([cc(1, 1), cc(0, 9)])).toEqual([cc(0, 9), cc(1, 1)]);
  });
  it('keeps the original order of equal messages (stable)', () => {
    const a: InputMapping = { ...map(1, 'A'), message: cc(0, 5) };
    const b: InputMapping = { ...map(2, 'A'), message: cc(0, 5) };
    const sorted = [a, b].sort((x, y) => compareMessages(x.message, y.message));
    expect(sorted.map((m) => m.id)).toEqual([1, 2]);
  });
});

describe('OS2L', () => {
  it('lists buttons by page and name, then commands by number', () => {
    const sorted = sortMsgs([djCmd(10), djButton('b'), djCmd(2), djButton('a', 'fx'), djButton('a')]);
    expect(sorted).toEqual([djButton('a'), djButton('b'), djButton('a', 'fx'), djCmd(2), djCmd(10)]);
  });
  it('names buttons and commands', () => {
    expect(describeInputMessage(djButton('strobe'))).toBe('Button "strobe"');
    expect(describeInputMessage(djButton('strobe', 'fx'))).toBe('Button "strobe" (page "fx")');
    expect(describeInputMessage(djCmd(3))).toBe('Command 3');
  });
  it('sets up a new device with the default port of its kind', () => {
    expect(newDevice('VirtualDJ', 'os2l').kind).toEqual({ type: 'os2l', port: OS2L_PORT });
    expect(newDevice('O', 'os2l', 9996).kind).toEqual({ type: 'os2l', port: 9996 });
    expect(newDevice('M', 'midi').kind).toEqual({ type: 'midi' });
  });
});

describe('groupMappings', () => {
  it('makes one group per device, in the given order, sorted by control', () => {
    const m = (id: number, device: string, message: InputMessage): InputMapping => ({ id, device, message, target: { type: 'blackout' } });
    const groups = groupMappings([m(1, 'B', cc(0, 3)), m(2, 'A', cc(0, 10)), m(3, 'A', cc(0, 2))], ['A', 'B']);
    expect(groups.map((g) => [g.device, g.mappings.map((x) => x.id)])).toEqual([['A', [3, 2]], ['B', [1]]]);
  });
  it('skips devices with no mappings and appends unknown devices by name', () => {
    const groups = groupMappings([map(1, 'Z')], ['A']);
    expect(groups.map((g) => g.device)).toEqual(['Z']);
  });
});

describe('matchesQuery', () => {
  it('matches everything when empty', () => {
    expect(matchesQuery('anything', '')).toBe(true);
    expect(matchesQuery('anything', '   ')).toBe(true);
  });
  it('is case-insensitive and needs every word', () => {
    expect(matchesQuery('CC 7 ch 1 → Grand master', 'grand cc')).toBe(true);
    expect(matchesQuery('CC 7 ch 1 → Grand master', 'grand blackout')).toBe(false);
  });
});

describe('sharedWith', () => {
  const note = { type: 'midi_note', channel: 0, note: 36 } as const;
  const m = (id: number, target: InputMapping['target'], device = 'pad', message: InputMessage = note): InputMapping => ({ id, device, message, target });

  it('is empty when a control drives one thing', () => {
    const ms = [m(1, { type: 'widget', id: 4 }), m(2, { type: 'blackout' }, 'pad', { ...note, note: 37 })];
    expect(sharedWith(ms, ms[0]).map((x) => x.id)).toEqual([]);
  });

  it('lists the other mappings of the same control, not of other devices or controls', () => {
    const ms = [m(1, { type: 'widget', id: 4 }), m(2, { type: 'blackout' }), m(3, { type: 'tap_tempo' }, 'other'), m(4, { type: 'grand_master' }, 'pad', { ...note, note: 1 })];
    expect(sharedWith(ms, ms[0]).map((x) => x.id)).toEqual([2]);
    expect(sharedWith(ms, ms[1]).map((x) => x.id)).toEqual([1]);
  });

  it('does not count the same control on two pages of one frame', () => {
    const props = (page: number) => ({ x: 0, y: 0, width: 1, height: 1, label: '', color: null, page, area: null, glide: { ms: 0 }, focus: null, show_zoom: true, channel: null, release_fade: { ms: 0 }, palette: null, group: null, speed: 1, patterns: [], fade: { ms: 0 } });
    const button = (id: number, page: number): Widget => ({ id, kind: { type: 'button', action: 'Toggle' }, props: props(page), function: null, children: [] });
    const console: VirtualConsole = {
      widgets: [{ id: 1, kind: { type: 'frame', pages: 2, circular: false, page_names: [] }, props: props(0), function: null, children: [button(4, 0), button(6, 1)] }, button(8, 0)],
    };
    const ms = [m(1, { type: 'widget', id: 4 }), m(2, { type: 'widget', id: 6 }), m(3, { type: 'widget', id: 8 })];
    expect(sharedWith(ms, ms[0], console).map((x) => x.id)).toEqual([3]);
    expect(sharedWith(ms, ms[1], console).map((x) => x.id)).toEqual([3]);
  });
});

describe('withLearned', () => {
  const learned = { device: 'pad', message: cc(0, 7) };
  const target = { type: 'blackout' } as const;
  it('appends a mapping with a new id', () => {
    const out = withLearned([map(1, 'A'), map(5, 'A')], learned, target);
    expect(out).toHaveLength(3);
    expect(out[2]).toEqual({ id: 6, device: 'pad', message: cc(0, 7), target });
    expect(out.slice(0, 2).map((m) => m.id)).toEqual([1, 5]);
  });
  it('replaces the control of a mapping, keeping its id and target', () => {
    const before = [map(1, 'A'), { ...map(2, 'A'), target: { type: 'tap_tempo' } as const }];
    const out = withLearned(before, learned, { type: 'tap_tempo' }, 2);
    expect(out).toHaveLength(2);
    expect(out[0]).toEqual(before[0]);
    expect(out[1]).toEqual({ id: 2, device: 'pad', message: cc(0, 7), target: { type: 'tap_tempo' } });
  });
});

describe('mappingsOfWidget', () => {
  const t = (target: InputMapping['target']): InputMapping => ({ id: 1, device: 'd', message: cc(0, 1), target });
  it('counts the mappings that drive a widget, its release, animation controls and page buttons', () => {
    const ms = [
      t({ type: 'widget', id: 4 }),
      t({ type: 'fader_release', fader: 4 }),
      t({ type: 'animation', widget: 4, control: 'level' }),
      t({ type: 'frame_page_next', frame: 4 }),
      t({ type: 'frame_page_previous', frame: 4 }),
      t({ type: 'step_list', widget: 4, control: 'next' }),
      t({ type: 'widget', id: 5 }),
      t({ type: 'blackout' }),
    ];
    expect(mappingsOfWidget(ms, 4)).toHaveLength(6);
    expect(mappingsOfWidget(ms, 5)).toHaveLength(1);
    expect(mappingsOfWidget(ms, 9)).toHaveLength(0);
  });
});

describe('justMoved', () => {
  const heard = (name: string, events: number, last: InputMessage | null) => info(name, { events, last_message: last });
  it('returns the control of a device whose counter grew', () => {
    const prev = new Map([['A', 1]]);
    expect(justMoved(prev, [heard('A', 2, cc(0, 21))])).toEqual({ device: 'A', message: cc(0, 21) });
  });
  it('is null when nothing grew, a device is new, or there is no last message', () => {
    expect(justMoved(new Map([['A', 2]]), [heard('A', 2, cc(0, 21))])).toBeNull();
    expect(justMoved(new Map(), [heard('A', 5, cc(0, 21))])).toBeNull();
    expect(justMoved(new Map([['A', 1]]), [heard('A', 2, null)])).toBeNull();
  });
  it('takes the last device when several grew', () => {
    const prev = new Map([['A', 0], ['B', 0]]);
    expect(justMoved(prev, [heard('A', 1, cc(0, 1)), heard('B', 1, cc(0, 2))])?.device).toBe('B');
  });
});

describe('newOs2lInput', () => {
  it('trims the name before checking it is free and before saving it', () => {
    expect(newOs2lInput('VirtualDJ ', OS2L_PORT, [dev('VirtualDJ')])).toEqual({ error: 'taken' });
    expect(newOs2lInput('  Rekordbox ', 9000, [dev('VirtualDJ')])).toEqual({ device: newDevice('Rekordbox', 'os2l', 9000) });
  });
  it('refuses an empty name and a port out of range', () => {
    expect(newOs2lInput('   ', OS2L_PORT, [])).toEqual({ error: 'name' });
    for (const p of [0, 65536, 80.5, Number.NaN]) expect(newOs2lInput('VirtualDJ', p, [])).toEqual({ error: 'port' });
  });
});
