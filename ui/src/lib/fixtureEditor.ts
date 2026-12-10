// What the fixture editor (SPEC §13.1) needs besides the core's functions:
// the lists its selects offer, a blank definition, and the library calls.
// The checks, helpers and presets are the core's (core.ts), never redone here.

import type { Attribute, CapabilityKind, DefinitionIssue, FixtureDefinition, FixtureKind, LibraryEntry } from './protocol';

// `satisfies Record<…, true>` makes svelte-check fail when the model gains a
// variant that is not listed here.
const attributes = {
  Dimmer: true, Red: true, Green: true, Blue: true, White: true, Amber: true, Uv: true, Lime: true, Indigo: true,
  Cyan: true, Magenta: true, Yellow: true, ColorTemperature: true, Pan: true, Tilt: true, ColorWheel: true, Gobo: true,
  GoboRotation: true, Prism: true, PrismRotation: true, Shutter: true, Zoom: true, Focus: true, Iris: true, Frost: true,
  Speed: true, Effect: true, Maintenance: true, NoFunction: true, Other: true,
} satisfies Record<Attribute, true>;
export const ATTRIBUTES = Object.keys(attributes) as Attribute[];

const kinds = {
  Dimmer: true, ColorChanger: true, MovingHead: true, Scanner: true, Flower: true, Effect: true, Strobe: true, Smoke: true,
  Hazer: true, Fan: true, Laser: true, LedBarBeams: true, LedBarPixels: true, Other: true,
} satisfies Record<FixtureKind, true>;
export const FIXTURE_KINDS = Object.keys(kinds) as FixtureKind[];

const capabilityKinds = {
  Generic: true, Color: true, Gobo: true, ShutterOpen: true, ShutterClosed: true, Strobe: true, PrismOn: true, Open: true, Dimmer: true, Service: true,
} satisfies Record<CapabilityKind['type'], true>;
export const CAPABILITY_TYPES = Object.keys(capabilityKinds) as CapabilityKind['type'][];

/** A capability of the given type with sensible fields. */
export function capabilityKindOf(type: CapabilityKind['type']): CapabilityKind {
  switch (type) {
    case 'Color':
      return { type, color: { r: 255, g: 255, b: 255 }, color2: null };
    case 'Strobe':
      return { type, hz_min: 1, hz_max: 20 };
    case 'Service':
      return { type, action: 'Reset' };
    case 'Dimmer':
      return { type, reversed: false };
    default:
      return { type } as CapabilityKind;
  }
}

export function blankDefinition(): FixtureDefinition {
  return {
    manufacturer: '',
    model: '',
    kind: 'Other',
    channels: [{ name: 'Dimmer', attribute: 'Dimmer', byte: 'Coarse', default: 0, capabilities: [] }],
    modes: [{ name: 'Default', channels: [0], heads: [], physical: null }],
    physical: { pan_max_deg: 0, tilt_max_deg: 0, zoom_min_deg: 0, zoom_max_deg: 0, width_mm: 0, height_mm: 0, depth_mm: 0 },
  };
}

export const hasErrors = (issues: DefinitionIssue[]): boolean => issues.some((i) => i.severity === 'error');

/** Issues about a field (an exact path) or anything inside it (`channels[2]` covers `channels[2].name`). */
export const issuesAt = (issues: DefinitionIssue[], field: string): DefinitionIssue[] =>
  issues.filter((i) => i.field === field || i.field.startsWith(`${field}.`) || i.field.startsWith(`${field}[`));

export const sourceLabel = (s: LibraryEntry['source']): string => ({ user: 'Yours', folder: 'Your folder', builtin: 'Built in', qlcplus: 'QLC+' })[s];

/** Error text of a failed library call: the issues of a 400, or the body. */
export async function failureText(r: Response): Promise<string> {
  const text = await r.text();
  try {
    const issues = JSON.parse(text) as DefinitionIssue[];
    if (Array.isArray(issues)) return issues.filter((i) => i.severity === 'error').map((i) => `${i.field}: ${i.message}`).join('; ');
  } catch {
    // not JSON: the plain message
  }
  return text || `HTTP ${r.status}`;
}

export async function saveUserDefinition(id: string, def: FixtureDefinition): Promise<{ ok: true; warnings: DefinitionIssue[] } | { ok: false; error: string }> {
  try {
    const r = await fetch(`/api/library/user/${encodeURIComponent(id)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(def),
    });
    return r.ok ? { ok: true, warnings: (await r.json()) as DefinitionIssue[] } : { ok: false, error: await failureText(r) };
  } catch (e) {
    return { ok: false, error: String(e) };
  }
}

export async function deleteUserDefinition(id: string): Promise<string | null> {
  try {
    const r = await fetch(`/api/library/user/${encodeURIComponent(id)}`, { method: 'DELETE' });
    return r.ok ? null : await failureText(r);
  } catch (e) {
    return String(e);
  }
}

/** Starts a download of text in the browser. */
export function downloadText(name: string, text: string, type = 'application/xml'): void {
  const url = URL.createObjectURL(new Blob([text], { type }));
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  a.click();
  URL.revokeObjectURL(url);
}
