import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  dialogStart,
  inDesktop,
  isMonitorWindow,
  openMonitorWindow,
  pickShowToOpen,
  pickShowToSave,
  setMonitorAlwaysOnTop,
} from './desktop';

type Internals = { invoke: (c: string, a?: Record<string, unknown>) => Promise<unknown> };
// The tests run in Node: the page's `window` is stubbed.
const shell = (internals?: Internals) => vi.stubGlobal('window', internals ? { __TAURI_INTERNALS__: internals } : {});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('desktop shell bridge', () => {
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

  // A path, not a query: the desktop capability allows `http://127.0.0.1:9400/*`,
  // and whether that pattern also admits a query depends on Tauri's URL matching.
  it('recognises the monitor window by its path', () => {
    expect(isMonitorWindow('/monitor')).toBe(true);
    expect(isMonitorWindow('/monitor/')).toBe(true);
    expect(isMonitorWindow('/')).toBe(false);
    expect(isMonitorWindow('/monitors')).toBe(false);
  });

  it('starts the file dialogs in the folder of the current show', () => {
    expect(dialogStart('/home/me/shows/club.klight.json', 'copy.klight.json')).toEqual({
      directory: '/home/me/shows',
      fileName: 'copy.klight.json',
    });
    expect(dialogStart('C:\\Shows\\club.klight.json').directory).toBe('C:\\Shows');
    expect(dialogStart('C:\\club.klight.json').directory).toBe('C:\\');
    expect(dialogStart('/club.klight.json').directory).toBe('/');
    expect(dialogStart('')).toEqual({ directory: null, fileName: null });
  });

  it('asks the shell which show to open', async () => {
    const invoke = vi.fn().mockResolvedValue('/shows/club.klight.json');
    shell({ invoke });
    expect(await pickShowToOpen('/shows/old.klight.json')).toBe('/shows/club.klight.json');
    expect(invoke).toHaveBeenCalledWith('pick_show_to_open', { directory: '/shows' });
  });

  it('asks the shell where to save, and whether the dialog confirmed the replace', async () => {
    const invoke = vi.fn().mockResolvedValue({ path: '/shows/new.klight.json', replace_confirmed: true });
    shell({ invoke });
    expect(await pickShowToSave('Save show as', '/shows/old.klight.json', 'old.klight.json')).toEqual({
      path: '/shows/new.klight.json',
      replaceConfirmed: true,
    });
    expect(invoke).toHaveBeenCalledWith('pick_show_to_save', {
      title: 'Save show as',
      directory: '/shows',
      fileName: 'old.klight.json',
    });
  });

  it('reads a cancelled dialog as no choice', async () => {
    shell({ invoke: vi.fn().mockResolvedValue(null) });
    expect(await pickShowToOpen('/shows/a.klight.json')).toBeNull();
    expect(await pickShowToSave('New show', '/shows/a.klight.json', 'b.klight.json')).toBeNull();
  });

  it('refuses the file dialogs outside the desktop app', async () => {
    shell();
    await expect(pickShowToOpen('/shows/a.klight.json')).rejects.toThrow('desktop app');
    await expect(pickShowToSave('New show', '', 'b.klight.json')).rejects.toThrow('desktop app');
  });
});
