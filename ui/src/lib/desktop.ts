// The desktop shell (Tauri) is optional: the same UI runs in any browser.
// The shell exposes eight commands to this page (`src-tauri/build.rs`,
// `src-tauri/capabilities/default.json`): two about the monitor window, the
// system "save as", "open" and "choose a folder" dialogs, the show the app
// was asked to open, the startup log, and opening a crash report's GitHub
// issue in the browser.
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

/**
 * Opens the operating system's "save as" dialog (desktop app only).
 * Resolves the chosen path, `null` if the user cancelled, or `undefined` when
 * there is no native dialog (plain browser, or the shell refused), so the
 * caller can fall back to asking for the path in text.
 */
export async function pickSavePath(defaultPath: string, title?: string): Promise<string | null | undefined> {
  const invoke = invoker();
  if (!invoke) return undefined;
  try {
    const picked = await invoke('pick_save_path', { defaultPath, title });
    return typeof picked === 'string' && picked ? picked : null;
  } catch {
    return undefined;
  }
}

/**
 * Opens the operating system's "open file" dialog for a show (desktop app only).
 * Same answers as `pickSavePath`: the chosen path, `null` if the user
 * cancelled, `undefined` when there is no native dialog.
 */
export async function pickOpenPath(defaultPath: string, title?: string): Promise<string | null | undefined> {
  const invoke = invoker();
  if (!invoke) return undefined;
  try {
    const picked = await invoke('pick_open_path', { defaultPath, title });
    return typeof picked === 'string' && picked ? picked : null;
  } catch {
    return undefined;
  }
}

/**
 * Opens the operating system's "choose a folder" dialog (desktop app only).
 * Same answers as `pickSavePath`: the chosen folder, `null` if the user
 * cancelled, `undefined` when there is no native dialog.
 */
export async function pickFolderPath(defaultPath?: string, title?: string): Promise<string | null | undefined> {
  const invoke = invoker();
  if (!invoke) return undefined;
  try {
    const picked = await invoke('pick_folder_path', { defaultPath, title });
    return typeof picked === 'string' && picked ? picked : null;
  } catch {
    return undefined;
  }
}

/**
 * Opens a GitHub issue page (a crash report) in the system browser: through
 * the shell in the desktop app, which accepts only the project's issue URL, or
 * in a new tab otherwise. False if it could not be opened.
 */
export async function openExternal(url: string): Promise<boolean> {
  const invoke = invoker();
  if (invoke) {
    try {
      await invoke('open_issue_url', { url });
      return true;
    } catch {
      return false;
    }
  }
  if (typeof window === 'undefined' || typeof window.open !== 'function') return false;
  // A blocked popup gives null (noopener makes some browsers give null always).
  window.open(url, '_blank', 'noopener');
  return true;
}

/** The path that makes the UI show only the monitor, full window (the engine
 * serves the UI for any path). A path, not a query, so it is plainly inside
 * the origin the desktop capability allows (`src-tauri/capabilities`). */
export const MONITOR_PATH = '/monitor';

/** True when the page was opened as the monitor window. */
export function isMonitorWindow(pathname: string): boolean {
  return pathname.replace(/\/+$/, '') === MONITOR_PATH;
}

/**
 * The show file the app was asked to open (a `.klight` file opened with it),
 * once: the next call gets nothing until another is asked for.
 */
export async function takePendingShow(): Promise<string | null> {
  const invoke = invoker();
  if (!invoke) return null;
  try {
    const path = await invoke('take_pending_show');
    return typeof path === 'string' && path ? path : null;
  } catch {
    return null;
  }
}

/**
 * Calls `handler` with each show file the app is asked to open: one given at
 * launch, and the ones opened while it runs (the shell tells the page through
 * `window.__klightShowRequested`). Returns the function that stops listening.
 */
export function onShowRequested(handler: (path: string) => void): () => void {
  if (typeof window === 'undefined') return () => {};
  const target = window as unknown as { __klightShowRequested?: () => void };
  const ask = () => {
    void takePendingShow().then((path) => {
      if (path) handler(path);
    });
  };
  target.__klightShowRequested = ask;
  ask();
  return () => {
    if (target.__klightShowRequested === ask) delete target.__klightShowRequested;
  };
}

/**
 * Notes a step of the page's start in the desktop app's startup log
 * (`logs/klight-desktop.log`), so a slow start shows where the time went.
 * Does nothing in a plain browser; never fails.
 */
export function startupMark(stage: string): void {
  const invoke = invoker();
  if (!invoke) return;
  invoke('startup_mark', { stage }).catch(() => {});
}
