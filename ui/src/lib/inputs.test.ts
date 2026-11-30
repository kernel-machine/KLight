import { describe, expect, it } from 'vitest';
import { compareMessages, controllerRows, groupMappings, grownDevices, matchesQuery } from './inputs';
import type { InputDeviceConfig, InputInfo, InputMapping, InputMessage } from './protocol';

const info = (name: string, over: Partial<InputInfo> = {}): InputInfo => ({ name, kind: 'midi', connected: true, events: 0, ...over });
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

  it('takes the kind from the detected input, else from the config, else midi', () => {
    const osc = dev('O', { kind: { type: 'osc', port: 9000 } });
    expect(controllerRows([], [osc], [])[0].kind).toBe('osc');
    expect(controllerRows([info('O', { kind: 'osc' })], [], [])[0].kind).toBe('osc');
    expect(controllerRows([], [], [map(1, 'X')])[0].kind).toBe('midi');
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
const osc = (path: string): InputMessage => ({ type: 'osc', path });
const sortMsgs = (ms: InputMessage[]) => [...ms].sort(compareMessages);

describe('compareMessages', () => {
  it('puts notes before CCs before OSC', () => {
    expect(sortMsgs([osc('/a'), cc(0, 1), note(0, 60)])).toEqual([note(0, 60), cc(0, 1), osc('/a')]);
  });
  it('compares numbers numerically', () => {
    expect(sortMsgs([cc(0, 10), cc(0, 2)])).toEqual([cc(0, 2), cc(0, 10)]);
    expect(sortMsgs([note(0, 100), note(0, 9)])).toEqual([note(0, 9), note(0, 100)]);
  });
  it('orders by channel first, then number', () => {
    expect(sortMsgs([cc(1, 1), cc(0, 9)])).toEqual([cc(0, 9), cc(1, 1)]);
  });
  it('orders OSC by path', () => {
    expect(sortMsgs([osc('/b'), osc('/a')])).toEqual([osc('/a'), osc('/b')]);
  });
  it('keeps the original order of equal messages (stable)', () => {
    const a: InputMapping = { ...map(1, 'A'), message: cc(0, 5) };
    const b: InputMapping = { ...map(2, 'A'), message: cc(0, 5) };
    const sorted = [a, b].sort((x, y) => compareMessages(x.message, y.message));
    expect(sorted.map((m) => m.id)).toEqual([1, 2]);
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
