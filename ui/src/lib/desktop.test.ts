import { afterEach, describe, expect, it, vi } from 'vitest';
import { inDesktop, isMonitorWindow, openExternal, onShowRequested, openMonitorWindow, pickOpenPath, pickSavePath, setMonitorAlwaysOnTop, startupMark, takePendingShow } from './desktop';

type Internals = { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> };
// The tests run in Node: the page's `window` is stubbed.
const shell = (internals?: Internals) => vi.stubGlobal('window', internals ? { __TAURI_INTERNALS__: internals } : {});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('desktop shell bridge', () => {
  it('opens an issue page through the shell in the desktop app', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    shell({ invoke });
    expect(await openExternal('https://github.com/x')).toBe(true);
    expect(invoke).toHaveBeenCalledWith('open_issue_url', { url: 'https://github.com/x' });
    shell({ invoke: vi.fn().mockRejectedValue('refused') });
    expect(await openExternal('https://evil.example')).toBe(false);
  });

  it('opens an issue page in a new tab in a browser', async () => {
    const open = vi.fn();
    vi.stubGlobal('window', { open });
    expect(await openExternal('https://github.com/x')).toBe(true);
    expect(open).toHaveBeenCalledWith('https://github.com/x', '_blank', 'noopener');
    vi.stubGlobal('window', {});
    expect(await openExternal('https://github.com/x')).toBe(false);
  });

  it('does nothing in a plain browser', async () => {
    shell();
    expect(inDesktop()).toBe(false);
    expect(await openMonitorWindow()).toBe(false);
    expect(await setMonitorAlwaysOnTop(true)).toBe(false);
  });

  it('asks the shell for the monitor window', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    shell({ invoke });
    expect(inDesktop()).toBe(true);
    expect(await openMonitorWindow()).toBe(true);
    expect(invoke).toHaveBeenCalledWith('open_monitor_window');
  });

  it('sends the always-on-top choice', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    shell({ invoke });
    expect(await setMonitorAlwaysOnTop(true)).toBe(true);
    expect(invoke).toHaveBeenCalledWith('set_monitor_always_on_top', { on: true });
  });

  it('reports a refusal so the caller can fall back', async () => {
    shell({ invoke: vi.fn().mockRejectedValue('not allowed') });
    expect(await openMonitorWindow()).toBe(false);
    expect(await setMonitorAlwaysOnTop(false)).toBe(false);
  });

  it('asks the shell for a save path and tells cancel from unavailable', async () => {
    shell();
    expect(await pickSavePath('C:\a.klight.json')).toBeUndefined();
    const invoke = vi.fn().mockResolvedValueOnce('C:\b.klight.json').mockResolvedValueOnce(null);
    shell({ invoke });
    expect(await pickSavePath('C:\a.klight.json')).toBe('C:\b.klight.json');
    expect(invoke).toHaveBeenCalledWith('pick_save_path', { defaultPath: 'C:\a.klight.json', title: undefined });
    expect(await pickSavePath('')).toBeNull();
    shell({ invoke: vi.fn().mockRejectedValue('not allowed') });
    expect(await pickSavePath('')).toBeUndefined();
  });

  it('asks the shell for a show to open and tells cancel from unavailable', async () => {
    shell();
    expect(await pickOpenPath('')).toBeUndefined();
    const invoke = vi.fn().mockResolvedValueOnce('C:\b.klight.json').mockResolvedValueOnce(null);
    shell({ invoke });
    expect(await pickOpenPath('C:\a.klight.json', 'Open show')).toBe('C:\b.klight.json');
    expect(invoke).toHaveBeenCalledWith('pick_open_path', { defaultPath: 'C:\a.klight.json', title: 'Open show' });
    expect(await pickOpenPath('')).toBeNull();
    shell({ invoke: vi.fn().mockRejectedValue('not allowed') });
    expect(await pickOpenPath('')).toBeUndefined();
  });

  // A path, not a query: the desktop capability allows `http://127.0.0.1:9400/*`,
  // and whether that pattern also admits a query depends on Tauri's URL matching.
  it('recognises the monitor window by its path', () => {
    expect(isMonitorWindow('/monitor')).toBe(true);
    expect(isMonitorWindow('/monitor/')).toBe(true);
    expect(isMonitorWindow('/')).toBe(false);
    expect(isMonitorWindow('/monitors')).toBe(false);
  });
});

describe('show files opened with the app', () => {
  it('takes the pending show from the shell, and nothing in a browser', async () => {
    shell();
    expect(await takePendingShow()).toBeNull();
    const invoke = vi.fn().mockResolvedValueOnce('/shows/a.klight').mockResolvedValueOnce(null);
    shell({ invoke });
    expect(await takePendingShow()).toBe('/shows/a.klight');
    expect(await takePendingShow()).toBeNull();
    expect(invoke).toHaveBeenCalledWith('take_pending_show');
  });

  it('hands over the show given at launch and the ones opened later', async () => {
    const invoke = vi.fn().mockResolvedValueOnce('/shows/a.klight').mockResolvedValueOnce('/shows/b.klight').mockResolvedValue(null);
    const win: Record<string, unknown> = { __TAURI_INTERNALS__: { invoke } };
    vi.stubGlobal('window', win);
    const got: string[] = [];
    const stop = onShowRequested((p) => got.push(p));
    await vi.waitFor(() => expect(got).toEqual(['/shows/a.klight']));
    // The shell calls this when a file is opened while the app runs.
    (win.__klightShowRequested as () => void)();
    await vi.waitFor(() => expect(got).toEqual(['/shows/a.klight', '/shows/b.klight']));
    stop();
    expect(win.__klightShowRequested).toBeUndefined();
  });

  it('notes a startup step in the desktop app only, never failing', async () => {
    shell();
    expect(() => startupMark('core ready')).not.toThrow();
    const invoke = vi.fn().mockResolvedValue(null);
    shell({ invoke });
    startupMark('core ready');
    expect(invoke).toHaveBeenCalledWith('startup_mark', { stage: 'core ready' });
    shell({ invoke: vi.fn().mockRejectedValue('not allowed') });
    expect(() => startupMark('mounted')).not.toThrow();
    await Promise.resolve();
  });
});
