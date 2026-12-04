// How the app tells the user that the show is saved. There is no Save button:
// the engine saves after every change (the autosave), so what the user needs
// is to see that it happened.

export type SaveTone = 'ok' | 'danger';

export type SaveStatus = {
  text: string;
  tone: SaveTone;
};

/**
 * The words for the state of the autosave.
 *
 * `lastSaveMs` is the Unix time of the last save the engine made since it
 * started (`null`: nothing changed since the show was opened, so the file on
 * disk is already what is on screen).
 */
export function saveStatus(lastSaveMs: number | null | undefined, error: string | null | undefined, nowMs: number): SaveStatus {
  if (error) return { text: 'Not saved', tone: 'danger' };
  if (!lastSaveMs) return { text: 'All changes saved', tone: 'ok' };
  const seconds = Math.max(0, Math.round((nowMs - lastSaveMs) / 1000));
  if (seconds < 5) return { text: 'Saved just now', tone: 'ok' };
  if (seconds < 60) return { text: `Saved ${seconds} s ago`, tone: 'ok' };
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return { text: `Saved ${minutes} min ago`, tone: 'ok' };
  return { text: `Saved ${Math.round(minutes / 60)} h ago`, tone: 'ok' };
}
