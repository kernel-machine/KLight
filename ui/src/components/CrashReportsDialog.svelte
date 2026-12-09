<script lang="ts">
  // The crash reports of the engine (SPEC §12.2): read one, copy it, download
  // it, open a pre-filled GitHub issue, or dismiss it. Nothing is sent unless
  // the user opens the issue and submits it there.
  import Dialog from './Dialog.svelte';
  import { pref, setPref } from '../lib/app.svelte';
  import type { CrashReportInfo, CrashReportText } from '../lib/protocol';
  import {
    copyText,
    dismissAllReports,
    dismissReport,
    downloadUrl,
    CRASH_SEEN_KEY,
    groupReports,
    newestReportMs,
    kindLabel,
    listReports,
    loadReport,
    reportOnGitHub,
    summaryLine,
  } from '../lib/crashReports';

  let { onclose }: { onclose: () => void } = $props();

  let reports = $state<CrashReportInfo[]>([]);
  // One row per failure: repeats are counted, not listed.
  const groups = $derived(groupReports(reports));
  let selected = $state<string | null>(null);
  let detail = $state<CrashReportText | null>(null);
  let error = $state<string | null>(null);
  let note = $state<string | null>(null);
  let loading = $state(true);

  const when = (ms: number) => new Date(ms).toLocaleString();

  async function refresh() {
    try {
      reports = await listReports();
      error = null;
      // What is listed has been seen: the banner does not offer it again.
      const newest = newestReportMs(reports);
      if (newest !== null && newest > pref<number>(CRASH_SEEN_KEY, 0)) setPref(CRASH_SEEN_KEY, newest);
    } catch (e) {
      error = (e as Error).message;
    }
    loading = false;
    if (!reports.some((r) => r.id === selected)) {
      selected = null;
      detail = null;
    }
    if (selected && !groups.some((g) => g.latest.id === selected)) {
      selected = null;
      detail = null;
    }
    if (!selected && groups[0]) await select(groups[0].latest.id);
  }

  async function select(id: string) {
    selected = id;
    detail = null;
    note = null;
    try {
      const d = await loadReport(id);
      if (selected === id) detail = d;
    } catch (e) {
      error = (e as Error).message;
    }
  }

  async function copy() {
    if (!detail) return;
    try {
      await copyText(detail.text);
      note = 'Copied.';
    } catch {
      note = 'Could not copy: use Download.';
    }
  }

  async function github() {
    if (detail) note = await reportOnGitHub(detail);
  }

  // Dismisses the failure: every repeat of it.
  async function dismiss() {
    const group = groups.find((g) => g.latest.id === selected);
    if (!group) return;
    try {
      for (const id of group.ids) await dismissReport(id);
    } catch (e) {
      error = (e as Error).message;
    }
    await refresh();
  }

  async function dismissAll() {
    try {
      await dismissAllReports();
    } catch (e) {
      error = (e as Error).message;
    }
    await refresh();
    if (reports.length === 0) onclose();
  }

  $effect(() => {
    void refresh();
  });
</script>

<Dialog title="Crash reports" subtitle="Nothing is sent automatically" width={820} {onclose}>
  {#if error}<div class="err" role="alert">{error}</div>{/if}
  {#if !loading && reports.length === 0}
    <div class="muted">No crash reports.</div>
  {:else}
    <div class="layout">
      <ul class="list" aria-label="Crash reports">
        {#each groups as g (g.signature)}
          {@const r = g.latest}
          <li>
            <button class="item" class:on={r.id === selected} onclick={() => select(r.id)}>
              <span class="kind">
                {kindLabel(r.kind)}
                {#if g.ids.length > 1}<span class="muted times">{g.ids.length} times</span>{/if}
              </span>
              <span class="muted when">{when(r.at_ms)}</span>
              <span class="line">{summaryLine(r)}</span>
            </button>
          </li>
        {/each}
      </ul>
      <pre class="text" aria-label="Report text">{detail ? detail.text : selected ? 'Loading…' : ''}</pre>
    </div>
  {/if}
  <p class="muted privacy">
    Nothing is sent automatically. The report contains the version, the system, the error, the number of fixtures and
    universes, the kinds of output and the last log lines, and no show content.
  </p>
  {#if note}<div class="muted" role="status">{note}</div>{/if}
  {#snippet footer()}
    <button disabled={!detail} onclick={copy}>Copy</button>
    {#if detail}
      <a class="btn" href={downloadUrl(detail.id)} download>Download</a>
    {:else}
      <button disabled>Download</button>
    {/if}
    <button class="primary" disabled={!detail} onclick={github}>Report on GitHub</button>
    <span class="grow"></span>
    <button disabled={!selected} onclick={dismiss}>Dismiss</button>
    <button disabled={reports.length === 0} onclick={dismissAll}>Dismiss all</button>
  {/snippet}
</Dialog>

<style>
  .layout { display: flex; gap: 12px; min-height: 260px; }
  .list { list-style: none; margin: 0; padding: 0; width: 260px; flex: none; display: flex; flex-direction: column; gap: 4px; overflow: auto; max-height: 50vh; }
  .item { width: 100%; text-align: left; display: flex; flex-direction: column; gap: 2px; padding: 6px 8px; }
  .item.on { border-color: var(--accent, #4a9eff); }
  .kind { font-weight: 600; }
  .times { font-weight: 400; font-size: 12px; margin-left: 6px; }
  .when { font-size: 12px; }
  .line { font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .text { flex: 1; min-width: 0; margin: 0; padding: 8px; overflow: auto; max-height: 50vh; font-family: ui-monospace, monospace; font-size: 12px; white-space: pre; background: var(--bg, #111); border: 1px solid var(--border); border-radius: 6px; }
  .err { color: var(--danger, #e66); }
  .privacy { font-size: 12px; margin: 0; }
  .grow { flex: 1; }
  .btn { display: inline-flex; align-items: center; padding: 6px 12px; border: 1px solid var(--border); border-radius: 6px; color: inherit; text-decoration: none; }
</style>
