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
