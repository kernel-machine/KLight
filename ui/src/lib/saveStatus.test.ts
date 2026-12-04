import { describe, expect, it } from 'vitest';
import { saveStatus } from './saveStatus';

const NOW = 1_000_000_000_000;

describe('save status', () => {
  it('says everything is saved when nothing changed since the show was opened', () => {
    expect(saveStatus(null, null, NOW)).toEqual({ text: 'All changes saved', tone: 'ok' });
    expect(saveStatus(undefined, undefined, NOW).text).toBe('All changes saved');
  });

  it('says how long ago the last save was', () => {
    expect(saveStatus(NOW - 1_000, null, NOW).text).toBe('Saved just now');
    expect(saveStatus(NOW - 12_000, null, NOW).text).toBe('Saved 12 s ago');
    expect(saveStatus(NOW - 3 * 60_000, null, NOW).text).toBe('Saved 3 min ago');
    expect(saveStatus(NOW - 2 * 3_600_000, null, NOW).text).toBe('Saved 2 h ago');
  });

  it('does not go negative when the clocks differ a little', () => {
    expect(saveStatus(NOW + 5_000, null, NOW).text).toBe('Saved just now');
  });

  it('warns when saving failed, whatever it saved before', () => {
    expect(saveStatus(NOW - 1_000, 'disk full', NOW)).toEqual({ text: 'Not saved', tone: 'danger' });
    expect(saveStatus(null, 'disk full', NOW).tone).toBe('danger');
  });
});
