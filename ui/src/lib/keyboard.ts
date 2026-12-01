// Keyboard bindings of widgets in Show mode (SPEC §10.4). The UI only
// forwards key events: the core maps them to widgets, with the same press and
// release semantics as any other control. What the UI decides is local to the
// keyboard: whether the key is one the operator is typing, and which events
// to swallow.
import type { InputMapping, InputMessage } from './protocol';

/** The device name of every keyboard binding (`KEYBOARD_DEVICE` of the core). */
export const KEYBOARD_DEVICE = 'keyboard';

export type KeyMessage = Extract<InputMessage, { type: 'key' }>;

type KeyLike = Pick<KeyboardEvent, 'code' | 'ctrlKey' | 'shiftKey' | 'altKey' | 'metaKey'>;

const MODIFIER_KEYS = /^(Shift|Control|Alt|Meta|OS|AltGraph)(Left|Right)?$/;

/**
 * The binding a key event stands for; null for a modifier on its own and for
 * anything with the Meta (Windows/Command) key, which the system keeps.
 */
export function keyMessage(e: KeyLike): KeyMessage | null {
  if (e.metaKey || !e.code || e.code === 'Unidentified' || MODIFIER_KEYS.test(e.code)) return null;
  return { type: 'key', code: e.code, ctrl: e.ctrlKey, shift: e.shiftKey, alt: e.altKey };
}

/** Whether keys typed now belong to a field or a control that uses them, not to the console. */
export function keyIsForField(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el || typeof el.tagName !== 'string') return false;
  return ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName) || el.isContentEditable === true;
}

type Send = (code: string, mods: { ctrl: boolean; shift: boolean; alt: boolean }, down: boolean) => void;

const sameKey = (a: KeyMessage, b: KeyMessage) => a.code === b.code && a.ctrl === b.ctrl && a.shift === b.shift && a.alt === b.alt;

/**
 * Forwards the keys bound to something. Remembers each key held with the
 * modifiers it went down with, so its release matches its press even if a
 * modifier was let go first, and lets go of everything on request (the
 * window lost the focus, Design mode began).
 */
export class KeyForwarder {
  private held = new Map<string, KeyMessage>();

  constructor(
    private send: Send,
    /** The keyboard mappings of the show now. */
    private bindings: () => InputMapping[],
    /** Whether keys act now: Show mode, and the operator may play. */
    private active: () => boolean,
  ) {}

  private bound(m: KeyMessage): boolean {
    return this.bindings().some((b) => b.device === KEYBOARD_DEVICE && b.message.type === 'key' && sameKey(b.message, m));
  }

  private emit(m: KeyMessage, down: boolean) {
    this.send(m.code, { ctrl: m.ctrl, shift: m.shift, alt: m.alt }, down);
  }

  /** Returns true if the event was taken (the caller stops its default). */
  keydown(e: KeyLike & { repeat: boolean; target: EventTarget | null }): boolean {
    if (!this.active() || keyIsForField(e.target)) return false;
    // A key held down repeats: it is the same press.
    if (e.repeat && this.held.has(e.code)) return true;
    const m = keyMessage(e);
    if (!m || !this.bound(m)) return false;
    this.held.set(e.code, m);
    this.emit(m, true);
    return true;
  }

  keyup(e: Pick<KeyboardEvent, 'code'>): boolean {
    const m = this.held.get(e.code);
    if (!m) return false;
    this.held.delete(e.code);
    this.emit(m, false);
    return true;
  }

  /** Lets go of every key held. */
  releaseAll() {
    for (const m of this.held.values()) this.emit(m, false);
    this.held.clear();
  }
}
