import { describe, expect, it } from 'vitest';
import { compactMonitor, monitorNotice, onTopOutcome, themeChange } from './monitorView';

describe('the monitor window', () => {
  it('gives a small window to the view alone, without its controls', () => {
    // A preview corner next to another app (seen at about 490×390).
    expect(compactMonitor(490, 390)).toBe(true);
    expect(compactMonitor(1200, 300)).toBe(true); // a thin strip
    expect(compactMonitor(400, 900)).toBe(true); // a narrow column
    expect(compactMonitor(800, 600)).toBe(false);
  });

  it('says when its values are not live', () => {
    expect(monitorNotice('connected', true)).toBeNull();
    expect(monitorNotice('connected', false)).toEqual({ text: 'Loading show…', stale: false });
    expect(monitorNotice('connecting', false)).toEqual({ text: 'Connecting to the engine…', stale: false });
    // The client keeps the last show after a drop: the views would freeze
    // on old values that look live.
    expect(monitorNotice('disconnected', true)?.stale).toBe(true);
    expect(monitorNotice('connecting', true)?.stale).toBe(true);
  });

  it('follows the theme chosen in the main window', () => {
    expect(themeChange({ key: 'klight.theme', newValue: '"light"' })).toBe('light');
    expect(themeChange({ key: 'klight.theme', newValue: '"dark"' })).toBe('dark');
    expect(themeChange({ key: 'klight.monitor.view', newValue: '"dmx"' })).toBeNull();
    expect(themeChange({ key: 'klight.theme', newValue: 'nonsense' })).toBeNull();
    expect(themeChange({ key: null, newValue: null })).toBeNull();
  });

  it('does not keep "always on top" checked or saved when the system refused it', () => {
    expect(onTopOutcome(true, true)).toEqual({ onTop: true, failed: false });
    expect(onTopOutcome(true, false)).toEqual({ onTop: false, failed: true });
    // Turning it off never reports a failure.
    expect(onTopOutcome(false, false)).toEqual({ onTop: false, failed: false });
  });
});
