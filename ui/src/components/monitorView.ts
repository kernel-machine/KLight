// The views of the monitor and the one chosen, shared by the floating panel
// and the monitor window of the desktop app (same browser storage, same choice).
export type MonitorViewId = 'dmx' | 'stage' | 'stage3d';

export const monitorViews: Array<{ id: MonitorViewId; label: string }> = [
  { id: 'dmx', label: 'DMX monitor' },
  { id: 'stage', label: '2D view' },
  { id: 'stage3d', label: '3D view' },
];

export const MONITOR_VIEW_PREF = 'monitor.view';

/** A saved value, or the DMX view for anything unknown. */
export function validMonitorView(saved: unknown): MonitorViewId {
  return saved === 'stage' || saved === 'stage3d' ? saved : 'dmx';
}

/**
 * What the monitor window shows instead of its views (no show yet) or above
 * them (`stale`: the engine is gone and the values are the last ones it sent).
 */
export function monitorNotice(
  connection: 'connecting' | 'connected' | 'disconnected',
  hasShow: boolean,
): { text: string; stale: boolean } | null {
  if (connection === 'connected') return hasShow ? null : { text: 'Loading show…', stale: false };
  if (!hasShow) return { text: 'Connecting to the engine…', stale: false };
  return { text: 'Not connected to the engine: these values are not live.', stale: true };
}

/** The theme another window of the app just chose (a `storage` event), or null. */
export function themeChange(e: { key: string | null; newValue: string | null }): 'dark' | 'light' | null {
  if (e.key !== 'klight.theme' || e.newValue === null) return null;
  try {
    const v: unknown = JSON.parse(e.newValue);
    return v === 'dark' || v === 'light' ? v : null;
  } catch {
    return null;
  }
}

/** The switch after asking the system for "always on top": refused, it goes back off. */
export function onTopOutcome(wanted: boolean, ok: boolean): { onTop: boolean; failed: boolean } {
  return wanted && !ok ? { onTop: false, failed: true } : { onTop: wanted, failed: false };
}

/**
 * A window too small for the views and their controls together (a preview
 * corner beside another app): it shows the view alone, and the controls only
 * while the pointer is over it.
 */
export function compactMonitor(width: number, height: number): boolean {
  return width < 600 || height < 450;
}
