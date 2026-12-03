// The desktop shell (Tauri) is optional: the same UI runs in any browser.
// The shell exposes exactly four commands to this page (`src-tauri/build.rs`,
// `src-tauri/capabilities/`): two about the monitor window, two that ask the
// system's file dialog for a show file path. Nothing else of Tauri is used, so
// there is no npm dependency on it.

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

/** A path chosen in the system's save dialog. */
export type SaveTarget = {
  path: string;
  /** The dialog already asked whether to replace this file: do not ask again. */
  replaceConfirmed: boolean;
};

/** Where a file dialog starts: the folder of the current show, and a suggested name. */
export function dialogStart(currentShowPath: string, fileName?: string): { directory: string | null; fileName: string | null } {
  const slash = Math.max(currentShowPath.lastIndexOf('/'), currentShowPath.lastIndexOf('\\'));
  let directory = slash > 0 ? currentShowPath.slice(0, slash) : slash === 0 ? currentShowPath.slice(0, 1) : null;
  // `C:\show.klight.json`: the folder is the drive's root, not the drive.
  if (directory && /^[A-Za-z]:$/.test(directory)) directory += '\\';
  return {
    directory,
    fileName: fileName ?? null,
  };
}

function shell(): Invoke {
  const invoke = invoker();
  if (!invoke) throw new Error('The system file dialog is only available in the desktop app.');
  return invoke;
}

/**
 * Asks, with the system's file dialog, which show file to open. Resolves null
 * when the user cancels; rejects outside the desktop app or when the shell fails.
 */
export async function pickShowToOpen(currentShowPath: string): Promise<string | null> {
  const { directory } = dialogStart(currentShowPath);
  const picked = await shell()('pick_show_to_open', { directory });
  return typeof picked === 'string' ? picked : null;
}

/**
 * Asks, with the system's file dialog, where to save a show file. Resolves null
 * when the user cancels; rejects outside the desktop app or when the shell fails.
 */
export async function pickShowToSave(title: string, currentShowPath: string, suggestedName: string): Promise<SaveTarget | null> {
  const { directory, fileName } = dialogStart(currentShowPath, suggestedName);
  const picked = (await shell()('pick_show_to_save', { title, directory, fileName })) as
    | { path?: unknown; replace_confirmed?: unknown }
    | null;
  if (!picked || typeof picked.path !== 'string') return null;
  return { path: picked.path, replaceConfirmed: picked.replace_confirmed === true };
}
