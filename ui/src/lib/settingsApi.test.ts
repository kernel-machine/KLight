import { afterEach, describe, expect, it, vi } from 'vitest';
import { folderSummary, loadSettings, saveFixtureFolder } from './settingsApi';

afterEach(() => vi.unstubAllGlobals());

describe('folderSummary', () => {
  const report = (found: number, rejected = 0, duplicates = 0, skipped_folders = 0) => ({ found, rejected, duplicates, skipped_folders });
  it('counts what was found and what was skipped', () => {
    expect(folderSummary(report(0))).toBe('0 fixtures found');
    expect(folderSummary(report(1))).toBe('1 fixture found');
    expect(folderSummary(report(12, 1))).toBe('12 fixtures found, 1 file skipped (not valid .qxf)');
    expect(folderSummary(report(3, 2))).toBe('3 fixtures found, 2 files skipped (not valid .qxf)');
  });
  it('says what else was not used', () => {
    expect(folderSummary(report(4, 0, 1, 2))).toBe('4 fixtures found, 1 duplicate ignored, 2 subfolders not read');
  });
});

describe('settings calls', () => {
  it('sends the folder, or null to remove it', async () => {
    const fetchMock = vi.fn().mockImplementation(async () => new Response('{"settings":{"fixture_folder":null},"folder":{"found":0,"rejected":0},"persistent":true}'));
    vi.stubGlobal('fetch', fetchMock);
    await saveFixtureFolder('/home/me/fixtures');
    expect(fetchMock).toHaveBeenLastCalledWith('/api/settings', expect.objectContaining({ method: 'PUT', body: '{"fixture_folder":"/home/me/fixtures"}' }));
    await saveFixtureFolder(null);
    expect(fetchMock).toHaveBeenLastCalledWith('/api/settings', expect.objectContaining({ body: '{"fixture_folder":null}' }));
  });

  it('turns a refusal into an error with the engine\'s reason', async () => {
    vi.stubGlobal('fetch', vi.fn().mockImplementation(async () => new Response("'/x' is not a folder", { status: 400 })));
    await expect(saveFixtureFolder('/x')).rejects.toThrow("'/x' is not a folder");
    await expect(loadSettings()).rejects.toThrow("is not a folder");
  });
});
