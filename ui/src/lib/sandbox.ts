// The sandbox as the screens see it (SPEC §8.5). What is read-only is the
// core's call (it arrives in the status); this only tells who works where.
import type { SandboxReadOnly, SystemStatus } from './protocol';

const NONE: SandboxReadOnly = { functions: [], groups: [], palettes: [], widgets: [] };

export interface SandboxView {
  /** A sandbox is open, whoever works in it. */
  open: boolean;
  /** This client works in it: the screens show and edit the sandbox. */
  mine: boolean;
  /** Somebody else works in it: this client stays on the live. */
  other: boolean;
  /** Its owner went away: a client with full permission can discard it. */
  orphaned: boolean;
  edits: number;
  committing: boolean;
  /** Edits of a sandbox left open when the engine stopped, offered for reopening. */
  restore: number | null;
  /** Why a saved sandbox was dropped. */
  notice: string | null;
  /** What plays on the live: read-only here. */
  readOnly: SandboxReadOnly;
}

export function sandboxView(status: SystemStatus | null | undefined, clientId: number | null): SandboxView {
  const s = status?.sandbox;
  const open = s?.open ?? false;
  const mine = open && s?.owner != null && s.owner === clientId;
  return {
    open,
    mine,
    other: open && !mine,
    orphaned: open && (s?.orphaned ?? false),
    edits: s?.edits ?? 0,
    committing: s?.committing ?? false,
    restore: s?.restore ?? null,
    notice: s?.notice ?? null,
    readOnly: mine ? (s?.read_only ?? NONE) : NONE,
  };
}

/** The widget is bound to a function that plays on the live: disabled in the sandbox. */
export const widgetLocked = (v: SandboxView, id: number) => v.readOnly.widgets.includes(id);

/** The function plays on the live (or is used by what does): read-only in the sandbox. */
export const functionLocked = (v: SandboxView, id: number) => v.readOnly.functions.includes(id);

/** What the status bar says in place of Design/Show. */
export function modeBadge(mode: 'Design' | 'Show', v: SandboxView): string {
  return v.mine ? 'Sandbox' : mode;
}
