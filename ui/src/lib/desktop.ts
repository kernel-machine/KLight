// The desktop shell (Tauri) is optional: the same UI runs in any browser.
// The shell exposes exactly two commands to this page (`src-tauri/build.rs`,
// `src-tauri/capabilities/default.json`), both about the monitor window.
// Nothing else of Tauri is used, so there is no npm dependency on it.

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;

function invoker(): Invoke | null {
  if (typeof window === 'undefined') return null;
  const internals = (window as unknown as { __TAURI_INTERNALS__?: { invoke?: Invoke } }).__TAURI_INTERNALS__;
  return typeof internals?.invoke === 'function' ? internals.invoke.bind(internals) : null;
}

/** True when the page runs inside the desktop app. */
export function inDesktop(): boolean {
  return invoker() !== null;
}

/**
 * Opens the monitor in its own window of the desktop app (or brings the open
 * one to the front). Resolves false outside the desktop app or when the shell
 * refuses, so the caller can fall back to the floating panel.
 */
export async function openMonitorWindow(): Promise<boolean> {
  const invoke = invoker();
  if (!invoke) return false;
  try {
    await invoke('open_monitor_window');
    return true;
  } catch {
    return false;
  }
}

/** Keeps the monitor window above the others (or not). False if it could not be done. */
export async function setMonitorAlwaysOnTop(on: boolean): Promise<boolean> {
  const invoke = invoker();
  if (!invoke) return false;
  try {
    await invoke('set_monitor_always_on_top', { on });
    return true;
  } catch {
    return false;
  }
}

/** The path that makes the UI show only the monitor, full window (the engine
 * serves the UI for any path). A path, not a query, so it is plainly inside
 * the origin the desktop capability allows (`src-tauri/capabilities`). */
export const MONITOR_PATH = '/monitor';

/** True when the page was opened as the monitor window. */
export function isMonitorWindow(pathname: string): boolean {
  return pathname.replace(/\/+$/, '') === MONITOR_PATH;
}
