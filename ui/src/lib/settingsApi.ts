// The HTTP calls of the Settings screen (SPEC §12.1). The settings belong to
// the application, not to a show: they are the same whichever show is open.
import type { FolderReport, SettingsView } from './protocol';

async function failure(r: Response): Promise<Error> {
  const text = (await r.text().catch(() => '')).trim();
  return new Error(text || `${r.status} ${r.statusText}`);
}

export async function loadSettings(): Promise<SettingsView> {
  const r = await fetch('/api/settings');
  if (!r.ok) throw await failure(r);
  return r.json();
}

/**
 * Sets the folder of the user's fixture definitions (`null`: none). The engine
 * reads the folder before it answers, so the answer says what it found; a
 * path that is not a folder is refused and nothing changes.
 */
export async function saveFixtureFolder(folder: string | null): Promise<SettingsView> {
  const r = await fetch('/api/settings', {
    method: 'PUT',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ fixture_folder: folder }),
  });
  if (!r.ok) throw await failure(r);
  return r.json();
}

function count(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** The sentence that says what reading the folder gave. */
export function folderSummary(report: FolderReport): string {
  const parts = [`${count(report.found, 'fixture', 'fixtures')} found`];
  if (report.rejected) parts.push(`${count(report.rejected, 'file', 'files')} skipped (not valid .qxf)`);
  if (report.duplicates) parts.push(`${count(report.duplicates, 'duplicate', 'duplicates')} ignored`);
  if (report.skipped_folders) parts.push(`${count(report.skipped_folders, 'subfolder', 'subfolders')} not read`);
  return parts.join(', ');
}
