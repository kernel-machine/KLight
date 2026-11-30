// Pure helpers of the Devices screen: how controllers and mappings are
// listed. What a mapping does, and whether two of them clash, is the core's
// (see `describeInputTarget` and `mappingConflicts` in `show.ts`).
import type { InputDeviceConfig, InputInfo, InputMapping } from './protocol';

export type ControllerRow = {
  name: string;
  kind: 'midi' | 'osc' | string;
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
      kind: detected?.kind ?? (config ? config.device.kind.type : 'midi'),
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

/** Devices whose event counter grew since `prev` (a device seen for the first time has not grown). */
export function grownDevices(prev: Map<string, number>, inputs: InputInfo[]): string[] {
  return inputs.filter((i) => i.events > (prev.get(i.name) ?? i.events)).map((i) => i.name);
}
