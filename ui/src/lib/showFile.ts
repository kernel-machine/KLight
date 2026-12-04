// Names of show files. A show is saved as `<name>.klight`: the desktop app
// registers that extension with the system, so that opening such a file starts
// KLight. Older shows are `<name>.klight.json` and still open.

export const SHOW_EXTENSION = '.klight';

/** File name for a show called `name` (characters a file name cannot hold become `_`). */
export function showFileName(name: string): string {
  const safe = name.replace(/[\\/:*?"<>|]/g, '_').trim() || 'show';
  return `${safe}${SHOW_EXTENSION}`;
}

/** File name to save an imported file under: its own, with the show extension. */
export function importedShowName(fileName: string): string {
  const base = fileName.replace(/\.klight\.json$|\.klight$|\.json$/i, '');
  return `${base || 'show'}${SHOW_EXTENSION}`;
}
