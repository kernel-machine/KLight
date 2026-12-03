// The HTTP calls of the controller profile editor (SPEC §10.1).
import type { InputProfileDraft, InputProfileInfo, ProfilePreviewReply, ProfilePreviewRequest } from './protocol';

async function failure(r: Response): Promise<Error> {
  const text = (await r.text().catch(() => '')).trim();
  return new Error(text || `${r.status} ${r.statusText}`);
}

/** Saves a profile of the user; the engine checks it and uses it at once. */
export async function saveUserProfile(id: string, draft: InputProfileDraft): Promise<InputProfileInfo> {
  const r = await fetch(`/api/input-profiles/user/${encodeURIComponent(id)}`, {
    method: 'PUT',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(draft),
  });
  if (!r.ok) throw await failure(r);
  return r.json();
}

export async function deleteUserProfile(id: string): Promise<void> {
  const r = await fetch(`/api/input-profiles/user/${encodeURIComponent(id)}`, { method: 'DELETE' });
  if (!r.ok && r.status !== 404) throw await failure(r);
}

/** The bytes a profile under construction sends. */
export async function previewProfile(request: ProfilePreviewRequest): Promise<number[]> {
  const r = await fetch('/api/input-profiles/preview', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(request),
  });
  if (!r.ok) throw await failure(r);
  return ((await r.json()) as ProfilePreviewReply).bytes;
}

/** The TOML text of a profile (to export it, or to send it to the project). */
export async function profileToml(id: string): Promise<string> {
  const r = await fetch(`/api/input-profiles/${encodeURIComponent(id)}/toml`);
  if (!r.ok) throw await failure(r);
  return r.text();
}
