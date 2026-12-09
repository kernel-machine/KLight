import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  COPY_FAILED,
  OPEN_FAILED,
  crashBadgeLabel,
  dismissAllReports,
  dismissReport,
  downloadUrl,
  groupReports,
  kindLabel,
  newestReportMs,
  offerReport,
  listReports,
  loadReport,
  reportOnGitHub,
  showCrashBadge,
  summaryLine,
} from './crashReports';

const report = { id: '1-2-3', text: 'the full report', issue_url: 'https://github.com/kernel-machine/KLight/issues/new?x=1' };

afterEach(() => vi.unstubAllGlobals());

describe('crash badge', () => {
  it('is hidden for remote clients and when there is nothing to report', () => {
    expect(showCrashBadge(2, false)).toBe(false);
    expect(showCrashBadge(0, true)).toBe(false);
    expect(showCrashBadge(undefined, true)).toBe(false);
    expect(showCrashBadge(1, true)).toBe(true);
  });

  it('says how many', () => {
    expect(crashBadgeLabel(1)).toBe('Crash report');
    expect(crashBadgeLabel(3)).toBe('3 crash reports');
  });
});

describe('wording', () => {
  it('names the kinds and takes one line', () => {
    expect(kindLabel('panic')).toBe('Panic');
    expect(kindLabel('exit')).toBe('Engine stopped');
    expect(kindLabel('hang')).toBe('Engine hung');
    expect(summaryLine({ message: 'boom\nmore', exit: null, location: 'a.rs:1:1' })).toBe('boom');
    expect(summaryLine({ message: null, exit: 'signal 9 (SIGKILL)', location: null })).toBe('signal 9 (SIGKILL)');
    expect(summaryLine({ message: null, exit: null, location: 'a.rs:1:1' })).toBe('a.rs:1:1');
  });
});

describe('endpoints', () => {
  it('calls the right ones', async () => {
    const fetchMock = vi.fn().mockResolvedValue({ ok: true, status: 200, json: async () => [] });
    vi.stubGlobal('fetch', fetchMock);
    await listReports();
    await loadReport('a-1');
    await dismissReport('a-1');
    await dismissAllReports();
    expect(fetchMock.mock.calls).toEqual([
      ['/api/crash-reports'],
      ['/api/crash-reports/a-1'],
      ['/api/crash-reports/a-1', { method: 'DELETE' }],
      ['/api/crash-reports', { method: 'DELETE' }],
    ]);
    expect(downloadUrl('a-1')).toBe('/api/crash-reports/a-1/download');
  });

  it('reports a refusal with the text of the engine', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: false, status: 403, statusText: 'Forbidden', text: async () => 'local only' }));
    await expect(listReports()).rejects.toThrow('local only');
  });

  it('does not mind a report that is already gone', async () => {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ ok: false, status: 404, statusText: 'Not Found', text: async () => '' }));
    await expect(dismissReport('a-1')).resolves.toBeUndefined();
  });
});

describe('Report on GitHub', () => {
  it('copies the full report and then opens the issue', async () => {
    const order: string[] = [];
    const copy = vi.fn(async (t: string) => void order.push(`copy:${t}`));
    const open = vi.fn(async (u: string) => (order.push(`open:${u}`), true));
    expect(await reportOnGitHub(report, { copy, open })).toBeNull();
    expect(order).toEqual([`copy:${report.text}`, `open:${report.issue_url}`]);
  });

  it('still opens the issue when the copy fails, and says so', async () => {
    const open = vi.fn(async () => true);
    const note = await reportOnGitHub(report, { copy: async () => Promise.reject(new Error('denied')), open });
    expect(open).toHaveBeenCalledWith(report.issue_url);
    expect(note).toBe(COPY_FAILED);
  });

  it('says when the browser could not be opened', async () => {
    const note = await reportOnGitHub(report, { copy: async () => {}, open: async () => false });
    expect(note).toBe(OPEN_FAILED);
  });
});

describe('grouping', () => {
  const info = (id: string, signature: string) =>
    ({ id, signature, kind: 'panic', at_ms: 0, message: null, location: null, exit: null }) as const;

  it('puts repeats of a failure under its newest report, in list order', () => {
    const groups = groupReports([info('c', 'aa'), info('b', 'bb'), info('a', 'aa')]);
    expect(groups.map((g) => [g.latest.id, g.ids])).toEqual([
      ['c', ['c', 'a']],
      ['b', ['b']],
    ]);
  });

  it('gives nothing for no reports', () => {
    expect(groupReports([])).toEqual([]);
  });
});

describe('banner', () => {
  it('offers a report newer than the one seen, on the local computer only', () => {
    expect(offerReport(2000, null, true)).toBe(true);
    expect(offerReport(2000, 1000, true)).toBe(true);
    expect(offerReport(2000, 2000, true)).toBe(false);
    expect(offerReport(2000, 3000, true)).toBe(false);
    expect(offerReport(2000, null, false)).toBe(false);
    expect(offerReport(null, null, true)).toBe(false);
    expect(offerReport(undefined, null, true)).toBe(false);
  });

  it('remembers the newest listed report as seen', () => {
    expect(newestReportMs([{ at_ms: 5 }, { at_ms: 9 }, { at_ms: 7 }])).toBe(9);
    expect(newestReportMs([])).toBeNull();
  });
});
