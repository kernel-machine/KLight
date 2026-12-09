// The crash reports of the engine (SPEC §12.2): the HTTP calls, the wording,
// and what "Report on GitHub" does. The engine builds the report text and the
// issue URL; nothing is sent anywhere unless the user opens the issue.
import { openExternal } from './desktop';
import type { CrashReportInfo, CrashReportText } from './protocol';

async function failure(r: Response): Promise<Error> {
  const text = (await r.text().catch(() => '')).trim();
  return new Error(text || `${r.status} ${r.statusText}`);
}

export async function listReports(): Promise<CrashReportInfo[]> {
  const r = await fetch('/api/crash-reports');
  if (!r.ok) throw await failure(r);
  return r.json();
}

export async function loadReport(id: string): Promise<CrashReportText> {
  const r = await fetch(`/api/crash-reports/${encodeURIComponent(id)}`);
  if (!r.ok) throw await failure(r);
  return r.json();
}

/** Deletes one report (the engine forgets it for good). */
export async function dismissReport(id: string): Promise<void> {
  const r = await fetch(`/api/crash-reports/${encodeURIComponent(id)}`, { method: 'DELETE' });
  if (!r.ok && r.status !== 404) throw await failure(r);
}

export async function dismissAllReports(): Promise<void> {
  const r = await fetch('/api/crash-reports', { method: 'DELETE' });
  if (!r.ok) throw await failure(r);
}

/** Where the text file of a report is downloaded from. */
export const downloadUrl = (id: string) => `/api/crash-reports/${encodeURIComponent(id)}/download`;

/** The badge is for the engine's own computer, and only when there is a report. */
export function showCrashBadge(count: number | undefined, local: boolean): boolean {
  return local && (count ?? 0) > 0;
}

/** Preference holding the time of the newest report the user has seen or put off. */
export const CRASH_SEEN_KEY = 'crashSeenMs';

/**
 * Whether the banner offers the newest report: only on the engine's own
 * computer, and only for a report newer than the last one seen or put off.
 */
export function offerReport(latestMs: number | null | undefined, seenMs: number | null | undefined, local: boolean): boolean {
  return local && latestMs != null && latestMs > (seenMs ?? 0);
}

/** The newest time among listed reports, to remember as seen. */
export const newestReportMs = (reports: Pick<CrashReportInfo, 'at_ms'>[]): number | null =>
  reports.length ? Math.max(...reports.map((r) => r.at_ms)) : null;

export const crashBadgeLabel = (count: number) => (count === 1 ? 'Crash report' : `${count} crash reports`);

export function kindLabel(kind: CrashReportInfo['kind']): string {
  return kind === 'panic' ? 'Panic' : kind === 'hang' ? 'Engine hung' : 'Engine stopped';
}

/** Reports of the same failure (same signature), newest first. */
export interface ReportGroup {
  signature: string;
  latest: CrashReportInfo;
  ids: string[];
}

/** Groups repeats of one failure under its newest report, keeping the order of the list. */
export function groupReports(reports: CrashReportInfo[]): ReportGroup[] {
  const groups = new Map<string, ReportGroup>();
  for (const r of reports) {
    const g = groups.get(r.signature);
    if (g) g.ids.push(r.id);
    else groups.set(r.signature, { signature: r.signature, latest: r, ids: [r.id] });
  }
  return [...groups.values()];
}

/** The one line shown for a report in the list. */
export function summaryLine(r: Pick<CrashReportInfo, 'message' | 'exit' | 'location'>): string {
  const line = (r.message ?? r.exit ?? '').split('\n')[0]?.trim() ?? '';
  return line || r.location || '';
}

export const COPY_FAILED = 'Could not copy the report: use Download and attach the file.';
export const OPEN_FAILED = 'Could not open the browser: copy the report and open an issue on GitHub by hand.';

export async function copyText(text: string): Promise<void> {
  if (typeof navigator === 'undefined' || !navigator.clipboard) throw new Error('no clipboard');
  await navigator.clipboard.writeText(text);
}

/**
 * "Report on GitHub": copies the full report to the clipboard, then opens the
 * pre-filled issue. A failed copy does not stop the issue from opening. The
 * result is the note to show the user, or null when all went well.
 */
export async function reportOnGitHub(
  report: CrashReportText,
  io: { copy: (text: string) => Promise<void>; open: (url: string) => Promise<boolean> } = { copy: copyText, open: openExternal },
): Promise<string | null> {
  let note: string | null = null;
  try {
    await io.copy(report.text);
  } catch {
    note = COPY_FAILED;
  }
  const opened = await io.open(report.issue_url);
  return opened ? note : [note, OPEN_FAILED].filter(Boolean).join(' ');
}
