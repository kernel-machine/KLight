// Pure helpers of the Devices screen: how controllers and mappings are
// listed. What a mapping does, and whether two of them clash, is the core's
// (see `describeInputTarget` and `mappingConflicts` in `show.ts`).
import { mappingConflicts, nextId } from './show';
import type { InputDeviceConfig, InputInfo, InputMapping, InputMessage, InputTarget, VirtualConsole } from './protocol';

export type ControllerRow = {
  name: string;
  kind: 'midi' | 'os2l' | string;
  /** What the system sees now (`status.inputs`). */
  detected: InputInfo | null;
  /** What the show configures (`show.input_devices`). */
  config: { device: InputDeviceConfig; index: number } | null;
  /** Mappings of the show that use this controller. */
  mappings: number;
};

/**
 * One row per controller: detected, configured, or only named by mappings
 * (an unplugged controller that is still mapped stays visible). Configured
 * first (in config order), then detected only, then mapping only; ties by name.
 */
export function controllerRows(inputs: InputInfo[], devices: InputDeviceConfig[], mappings: InputMapping[]): ControllerRow[] {
  const counts = new Map<string, number>();
  for (const m of mappings) counts.set(m.device, (counts.get(m.device) ?? 0) + 1);
  const row = (name: string): ControllerRow => {
    const detected = inputs.find((i) => i.name === name) ?? null;
    const index = devices.findIndex((d) => d.name === name);
    const config = index >= 0 ? { device: devices[index], index } : null;
    return {
      name,
      kind: detected?.kind ?? config?.device.kind.type ?? kindOfMessage(mappings.find((m) => m.device === name)?.message),
      detected,
      config,
      mappings: counts.get(name) ?? 0,
    };
  };
  const byName = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
  const seen = new Set<string>();
  const take = (names: string[]) => {
    const fresh = [...new Set(names)].filter((n) => !seen.has(n));
    fresh.forEach((n) => seen.add(n));
    return fresh;
  };
  const configured = take(devices.map((d) => d.name));
  const detectedOnly = take(inputs.map((i) => i.name).sort(byName));
  const mappedOnly = take(mappings.map((m) => m.device).sort(byName));
  return [...configured, ...detectedOnly, ...mappedOnly].map(row);
}

/** The kind of device that sends a message. */
function kindOfMessage(m: InputMessage | undefined): string {
  if (m?.type === 'os2l_button' || m?.type === 'os2l_cmd') return 'os2l';
  if (m?.type === 'key') return 'keyboard';
  return 'midi';
}

/** TCP port of a new OS2L input (the range of the reference implementation). */
export const OS2L_PORT = 8010;

/** The settings of a new device of a kind, with its default port. */
export function newDevice(name: string, kind: string, port?: number): InputDeviceConfig {
  const of: InputDeviceConfig['kind'] =
    kind === 'os2l' ? { type: 'os2l', port: port ?? OS2L_PORT } : { type: 'midi' };
  return { name, kind: of, profile: null, feedback_active: null, feedback_inactive: null };
}

/**
 * The OS2L input to add for a typed name and port, or why it cannot be
 * added. The name is trimmed, so " VirtualDJ" is the same as "VirtualDJ".
 */
export function newOs2lInput(
  name: string,
  port: number,
  devices: InputDeviceConfig[],
): { device: InputDeviceConfig } | { error: 'name' | 'taken' | 'port' } {
  const n = name.trim();
  if (n === '') return { error: 'name' };
  if (devices.some((d) => d.name === n)) return { error: 'taken' };
  if (!Number.isInteger(port) || port <= 0 || port >= 65536) return { error: 'port' };
  return { device: newDevice(n, 'os2l', port) };
}

/** Devices whose event counter grew since `prev` (a device seen for the first time has not grown). */
export function grownDevices(prev: Map<string, number>, inputs: InputInfo[]): string[] {
  return inputs.filter((i) => i.events > (prev.get(i.name) ?? i.events)).map((i) => i.name);
}

const KIND_ORDER = { midi_note: 0, midi_cc: 1, os2l_button: 2, os2l_cmd: 3, key: 4 } as const;

const compareText = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

/**
 * Order of controls in a list: notes, CCs, OS2L buttons, OS2L commands;
 * MIDI by channel then number, buttons by page then name.
 */
export function compareMessages(a: InputMessage, b: InputMessage): number {
  if (a.type !== b.type) return KIND_ORDER[a.type] - KIND_ORDER[b.type];
  if (a.type === 'os2l_button' && b.type === 'os2l_button') return compareText(a.page, b.page) || compareText(a.name, b.name);
  if (a.type === 'os2l_cmd' && b.type === 'os2l_cmd') return a.id - b.id;
  if (a.type === 'midi_note' && b.type === 'midi_note') return a.channel - b.channel || a.note - b.note;
  if (a.type === 'midi_cc' && b.type === 'midi_cc') return a.channel - b.channel || a.controller - b.controller;
  if (a.type === 'key' && b.type === 'key') return compareText(a.code, b.code) || Number(a.ctrl) - Number(b.ctrl) || Number(a.shift) - Number(b.shift) || Number(a.alt) - Number(b.alt);
  return 0;
}

/**
 * Mappings of each device, sorted by control (stable). Groups follow `order`
 * (the controller list); devices not in it come last, by name.
 */
export function groupMappings(mappings: InputMapping[], order: string[] = []): Array<{ device: string; mappings: InputMapping[] }> {
  const by = new Map<string, InputMapping[]>();
  for (const m of mappings) by.set(m.device, [...(by.get(m.device) ?? []), m]);
  const rest = [...by.keys()].filter((d) => !order.includes(d)).sort();
  return [...order.filter((d) => by.has(d)), ...rest].map((device) => ({
    device,
    mappings: [...(by.get(device) ?? [])].sort((x, y) => compareMessages(x.message, y.message)),
  }));
}

/** Case-insensitive; every word of the query must appear in the text. */
export function matchesQuery(text: string, query: string): boolean {
  const t = text.toLowerCase();
  return query
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .every((w) => t.includes(w));
}

/**
 * The other mappings of the same control that are shown at the same time as
 * `m` (a control used on different pages of one frame is not shared). The rule
 * is the core's, through `mappingConflicts`.
 */
export function sharedWith(mappings: InputMapping[], m: InputMapping, console?: VirtualConsole): InputMapping[] {
  return mappingConflicts(mappings, m.device, m.message, m.target, console).others;
}

/**
 * The mappings after learning `learned` for `target`: appended with a new id,
 * or, with `replace` (a mapping id), that mapping takes the new control and
 * keeps its id and target.
 */
export function withLearned(mappings: InputMapping[], learned: { device: string; message: InputMessage }, target: InputTarget, replace?: number): InputMapping[] {
  if (replace !== undefined) {
    return mappings.map((m) => (m.id === replace ? { ...m, device: learned.device, message: learned.message } : m));
  }
  return [...mappings, { id: nextId(mappings), device: learned.device, message: learned.message, target }];
}

/** Mappings that drive a widget: itself, its release button, its animation controls and its page buttons. */
export function mappingsOfWidget(mappings: InputMapping[], id: number): InputMapping[] {
  return mappings.filter((m) => {
    const t = m.target;
    return (t.type === 'widget' && t.id === id) || (t.type === 'fader_release' && t.fader === id) || ((t.type === 'animation' || t.type === 'step_list') && t.widget === id) || ((t.type === 'frame_page_next' || t.type === 'frame_page_previous') && t.frame === id);
  });
}

/**
 * The control just moved: the last message of the device whose counter grew
 * since `prev` (the last such device if several did).
 */
export function justMoved(prev: Map<string, number>, inputs: InputInfo[]): { device: string; message: InputMessage } | null {
  const grown = inputs.filter((i) => i.events > (prev.get(i.name) ?? i.events) && i.last_message !== null);
  const i = grown[grown.length - 1];
  return i?.last_message ? { device: i.name, message: i.last_message } : null;
}
