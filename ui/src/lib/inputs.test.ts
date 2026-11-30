import { describe, expect, it } from 'vitest';
import { controllerRows, grownDevices } from './inputs';
import type { InputDeviceConfig, InputInfo, InputMapping } from './protocol';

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
