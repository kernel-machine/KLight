<script lang="ts">
  // Offers a crash report left by an earlier run (SPEC §13, §12.2). It is
  // decided once, on the first status after the UI loaded: a crash while the
  // UI is in use (during a show) only lights the badge, never this banner.
  import { app, pref, setPref } from '../lib/app.svelte';
  import { isLocalClient } from '../lib/localClient';
  import { CRASH_SEEN_KEY, offerReport } from '../lib/crashReports';
  import CrashReportsDialog from './CrashReportsDialog.svelte';

  let offered = $state<number | null>(null);
  let open = $state(false);
  let decided = false;

  $effect(() => {
    const st = app.s.status;
    if (decided || !st) return;
    decided = true;
    const latest = st.crash_latest_ms ?? null;
    if (offerReport(latest, pref<number | null>(CRASH_SEEN_KEY, null), isLocalClient())) offered = latest;
  });

  function later() {
    if (offered !== null) setPref(CRASH_SEEN_KEY, offered);
    offered = null;
  }

  function view() {
    // The dialog marks the reports it lists as seen.
    offered = null;
    open = true;
  }
</script>

{#if offered !== null}
  <div class="banner" role="status">
    <span>KLight stopped unexpectedly last time. A crash report is ready: nothing is sent unless you choose to.</span>
    <button class="primary" onclick={view}>View report</button>
    <button onclick={later}>Later</button>
  </div>
{/if}
{#if open}
  <CrashReportsDialog onclose={() => (open = false)} />
{/if}

<style>
  .banner { display: flex; align-items: center; gap: 10px; padding: 6px 12px; background: color-mix(in srgb, var(--warn) 25%, var(--panel)); border-bottom: 1px solid var(--border); font-size: 13px; }
  .banner span { flex: 1; }
</style>
