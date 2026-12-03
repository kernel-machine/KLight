import { afterEach, describe, expect, it, vi } from 'vitest';
import { inDesktop, isMonitorWindow, openMonitorWindow, setMonitorAlwaysOnTop } from './desktop';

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

  it('recognises the monitor window by its URL', () => {
    expect(isMonitorWindow('?view=monitor')).toBe(true);
    expect(isMonitorWindow('?engine=ws://x&view=monitor')).toBe(true);
    expect(isMonitorWindow('')).toBe(false);
    expect(isMonitorWindow('?view=other')).toBe(false);
  });
});
