// The controller profile wizard: what the user answers, and the profile those
// answers make. The wizard only collects answers and sends them to the engine,
// which builds and checks the profile and renders the bytes (SPEC §10.1): there
// is no profile logic here.
import type { InputMessage, InputProfileDraft, InputProfileInfo, ProfileColorDraft, ProfileProbe, SimpleLedDraft } from './protocol';

export type WizardKind = 'palette' | 'on_off' | 'sysex';

/** Where the wizard says a profile comes from. */
export const WIZARD_SOURCE = 'created with the KLight profile wizard';

/** Colors offered as answers, in the order of the rainbow. */
export const SWATCHES: ReadonlyArray<{ name: string; hex: string }> = [
  { name: 'Red', hex: '#ff0000' },
  { name: 'Orange', hex: '#ff8000' },
  { name: 'Yellow', hex: '#ffff00' },
  { name: 'Green', hex: '#00ff00' },
  { name: 'Cyan', hex: '#00ffff' },
  { name: 'Blue', hex: '#0000ff' },
  { name: 'Purple', hex: '#8000ff' },
  { name: 'Pink', hex: '#ff40a0' },
  { name: 'White', hex: '#ffffff' },
];

/** Colors the engine is asked to render when testing a SysEx template. */
export const TEST_COLORS = SWATCHES.filter((s) => ['Red', 'Green', 'Blue', 'White'].includes(s.name));

// ---- The palette scan: value 0, 1, 2… is sent to the pad, and the user says what it shows.

/** What the user saw for one value; `hex` is null for a dark LED. */
export interface ScanAnswer {
  value: number;
  hex: string | null;
}

export interface Scan {
  /** The value to try now. */
  next: number;
  answers: ScanAnswer[];
  done: boolean;
}

/** MIDI values go up to 127. */
export const LAST_VALUE = 127;

export type Reply = { type: 'color'; hex: string } | { type: 'off' } | { type: 'same' };

export const newScan = (): Scan => ({ next: 0, answers: [], done: false });

/** Records what `scan.next` showed and moves to the next value. "Same" repeats
 * the previous answer; with no previous answer the LED counts as dark. */
export function answer(scan: Scan, reply: Reply): Scan {
  if (scan.done) return scan;
  const previous = scan.answers.at(-1)?.hex ?? null;
  const hex = reply.type === 'color' ? reply.hex.toLowerCase() : reply.type === 'same' ? previous : null;
  const answers = [...scan.answers, { value: scan.next, hex }];
  const next = scan.next + 1;
  return { next, answers, done: next > LAST_VALUE };
}

/** Ends the scan here: many controllers repeat their colors after a point. */
export const stop = (scan: Scan): Scan => ({ ...scan, done: true });

/** One entry per color, with the lowest value that shows it; a dark LED becomes black. */
export function paletteOf(scan: Scan): ProfileColorDraft[] {
  const seen = new Set<string>();
  const colors: ProfileColorDraft[] = [];
  for (const a of scan.answers) {
    const color = a.hex ?? '#000000';
    if (seen.has(color)) continue;
    seen.add(color);
    colors.push({ value: a.value, color });
  }
  return colors;
}

// ---- What is shown on the device. The engine builds every byte (SPEC §10.1).

/** `value` as the note or controller of `message` (the palette scan). */
export const valueProbe = (message: InputMessage, value: number): ProfileProbe => ({ type: 'value', message, value });

/** A note or a controller: the only controls whose LED the wizard can test. */
export const testable = (message: InputMessage): boolean => message.type === 'midi_note' || message.type === 'midi_cc';

/** The control of a plain LED, on the MIDI channel of the pad. */
export function simpleLedMessage(led: SimpleLedDraft, channel: number): InputMessage {
  return led.note ? { type: 'midi_note', channel, note: led.index } : { type: 'midi_cc', channel, controller: led.index };
}

/** The plain on/off LED of a control (a round button around the pads). */
export function simpleLed(message: InputMessage, on: number): SimpleLedDraft | null {
  if (message.type === 'midi_note') return { note: true, index: message.note, on };
  if (message.type === 'midi_cc') return { note: false, index: message.controller, on };
  return null;
}

// ---- The profile.

export interface WizardData {
  name: string;
  kind: WizardKind;
  scan: Scan;
  on: number;
  off: number;
  template: string;
  max: number;
  simple: SimpleLedDraft[];
  dim: number;
}

export const newWizardData = (): WizardData => ({
  name: '',
  kind: 'palette',
  scan: newScan(),
  on: 127,
  off: 0,
  template: '',
  max: 127,
  simple: [],
  dim: 0.2,
});

/** What the engine is asked to check and save. */
export function buildDraft(d: WizardData): InputProfileDraft {
  const base = {
    name: d.name.trim(),
    source: WIZARD_SOURCE,
    // The user saw it work on the controller.
    tested_on_hardware: true,
    simple_leds: d.kind === 'on_off' ? [] : d.simple,
    inactive_brightness: d.dim,
  };
  if (d.kind === 'on_off') return { ...base, kind: 'on_off', on: d.on, off: d.off };
  if (d.kind === 'sysex') return { ...base, kind: 'rgb_sysex', template: d.template.trim(), max: d.max };
  return { ...base, kind: 'palette', colors: paletteOf(d.scan) };
}

/** The file name of a profile: its name as lowercase words joined by `-` (at most 64), made unique among `taken`. */
export function profileId(name: string, taken: readonly string[]): string {
  const base = name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 56).replace(/-+$/, '') || 'my-controller';
  if (!taken.includes(base)) return base;
  for (let n = 2; ; n++) {
    const id = `${base}-${n}`;
    if (!taken.includes(id)) return id;
  }
}

/** The id the wizard saves `name` under. A user profile wins over a shipped or
 * QLC+ one with the same id (SPEC §10.1), so those ids are never taken: the
 * profile would silently change every controller that uses them. One of the
 * user's own may be replaced. */
export function wizardProfileId(name: string, profiles: readonly Pick<InputProfileInfo, 'id' | 'origin'>[]): string {
  return profileId(name, profiles.filter((p) => p.origin !== 'user').map((p) => p.id));
}

// ---- The steps.

export type WizardStep = 'pad' | 'type' | 'scan' | 'onoff' | 'sysex' | 'buttons' | 'dim' | 'save';

/** What the pad must show again when Back returns to `step`: leaving a step
 * ended its test. The scan starts over, as it does from the choice of type. */
export function onReturnTo(step: WizardStep): 'restart-scan' | 'show-dim' | 'end-test' | null {
  if (step === 'scan') return 'restart-scan';
  if (step === 'dim') return 'show-dim';
  if (step === 'pad' || step === 'type') return 'end-test';
  return null;
}

// ---- The test in progress.

export interface ProbeLink {
  probe(device: string, probe: ProfileProbe): Promise<void>;
  probeEnd(device: string): void;
}

/** The test of one device: it ends once, however often the wizard says so. */
export class ProbeSession {
  private active = false;
  constructor(
    private readonly link: ProbeLink,
    readonly device: string,
  ) {}

  /** Shows `probe`; rejects with the engine's reason when it cannot. */
  send(probe: ProfileProbe): Promise<void> {
    this.active = true;
    return this.link.probe(this.device, probe);
  }

  /** Gives the LEDs back to normal feedback (also on cancel and when the dialog goes away). */
  end() {
    if (!this.active) return;
    this.active = false;
    this.link.probeEnd(this.device);
  }
}
