// Short messages shown to the operator for a few seconds.

export type NoticeKind = 'error' | 'warning' | 'info';
export type Notice = { id: number; text: string; kind: NoticeKind };

/** At most this many notices are shown; the oldest go first. */
export const MAX_NOTICES = 5;

/**
 * The notices once `text` is reported. A notice already shown with the same
 * text and kind stays where it is, under its own id, and only its time is
 * renewed: a control dragged on a light that refuses it reports the same
 * thing many times a second and must not fill the screen with copies.
 * `id` is the id of the notice to time, the one given as `nextId` when new.
 */
export function withNotice(notices: Notice[], text: string, kind: NoticeKind, nextId: number): { notices: Notice[]; id: number } {
  const shown = notices.find((n) => n.text === text && n.kind === kind);
  if (shown) return { notices, id: shown.id };
  return { notices: [...notices, { id: nextId, text, kind }].slice(-MAX_NOTICES), id: nextId };
}
