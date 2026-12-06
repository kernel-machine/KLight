// The HTTP calls of the Settings screen (SPEC §12.1). The settings belong to
// the application, not to a show: they are the same whichever show is open.
import type { SettingsView } from './protocol';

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

/** The sentence that says what reading the folder gave. */
export function folderSummary(found: number, rejected: number): string {
  const fixtures = `${found} ${found === 1 ? 'fixture' : 'fixtures'} found`;
  return rejected ? `${fixtures}, ${rejected} ${rejected === 1 ? 'file' : 'files'} skipped (not valid .qxf)` : fixtures;
}
