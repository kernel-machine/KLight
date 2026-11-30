<script lang="ts">
  import { app, run } from '../lib/app.svelte';
  import { useActivity } from '../lib/activity.svelte';
  import { syncState } from '../lib/core';
  import { SYNC_SOURCES, tempoLabel } from '../lib/tempo';
  import type { SyncSource } from '../lib/protocol';

  const st = $derived(app.s.status);
  const rt = $derived(app.s.runtime?.state);
  const conn = $derived(app.s.connection);
  const disabled = $derived(app.s.connection !== 'connected' || app.s.permission === 'read_only');
  const sync = $derived(rt ? syncState(rt.tempo) : 'Off');
  const tempo = $derived(rt ? tempoLabel(rt.tempo, sync, st?.link) : null);

  function ago(ms: number | null | undefined): string {
    if (!ms) return 'never';
    const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
    return s < 60 ? `${s}s ago` : `${Math.round(s / 60)} min ago`;
  }
  // MIDI/OSC activity lamp: lit for a moment whenever a controller sends a message.
  const activity = useActivity(() => st?.inputs ?? []);

  const outClass = (state: string) => (state === 'ok' ? 'ok' : state === 'connecting' ? 'warn' : 'danger');
</script>

<footer>
  <span class="badge {conn === 'connected' ? 'ok' : 'danger'}">Engine: {conn}</span>
  {#if st}
    {#each st.outputs as o (o.universe)}
      <span class="badge {outClass(o.state)}" title={o.last_error ?? ''}>
        U{o.universe} {o.kind}: {o.state}{o.hardware_buffer ? '' : ' · no hardware buffer'}
      </span>
    {:else}
      <span class="badge warn">No outputs assigned</span>
    {/each}
    <span class="badge">{st.inputs.filter((i) => i.connected).length} controllers</span>
    <span class="badge" title="Lights up when a controller sends MIDI/OSC messages" aria-label="Input activity">
      <i class="lamp" class:on={activity.any}></i> MIDI
    </span>
    <span class="badge {st.jitter.p99_us > 5000 ? 'warn' : ''}" title="min/avg/max {st.jitter.min_us}/{st.jitter.avg_us}/{st.jitter.max_us} µs">
      Jitter p99 {(st.jitter.p99_us / 1000).toFixed(1)} ms
    </span>
    <span class="badge {st.autosave_error ? 'danger' : ''}" title={st.autosave_error ?? ''}>Saved {ago(st.last_autosave_ms)}</span>
    <span class="badge">{st.clients} clients</span>
  {/if}
  {#if rt && tempo}
    <span class="badge {rt.mode === 'Show' ? 'warn' : ''}">{rt.mode}</span>
    <!-- Together, so the Sync button never wraps away from what it resumes. -->
    <span class="tempo">
      <span class="badge {tempo.warn ? 'warn' : ''}">{rt.tempo.bpm.toFixed(1)} BPM · {tempo.text}</span>
      <label class="source">
        Tempo
        <select
          aria-label="Tempo source"
          {disabled}
          value={rt.tempo.sync ?? 'Tap'}
          onchange={(e) => run({ type: 'set_tempo_source', source: e.currentTarget.value as SyncSource })}
        >
          {#each SYNC_SOURCES as s (s.value)}
            {@const missing = s.value === 'Link' && !!st && !st.link}
            <option value={s.value} disabled={missing}>{s.label}{missing ? ' (not in this build)' : ''}</option>
          {/each}
        </select>
      </label>
      {#if sync === 'Suspended'}
        <button class="sync" {disabled} title="Follow the tempo source again" onclick={() => run({ type: 'resume_sync' })}>Sync</button>
      {/if}
    </span>
  {/if}
  {#if app.s.runtime?.warnings.length}
    <span class="badge warn" title={app.s.runtime.warnings.join('\n')}>{app.s.runtime.warnings.length} warnings</span>
  {/if}
</footer>

<style>
  .lamp { display: inline-block; width: 9px; height: 9px; border-radius: 50%; background: var(--border); margin-right: 4px; vertical-align: middle; transition: background 0.1s, box-shadow 0.1s; }
  .lamp.on { background: var(--ok, #3ecf6e); box-shadow: 0 0 6px var(--ok, #3ecf6e); }
  .tempo { display: flex; align-items: center; gap: 6px; }
  .source { display: flex; align-items: center; gap: 4px; }
  .source select { font-size: 12px; padding: 0 4px; }
  .sync { font-size: 12px; font-weight: 700; padding: 1px 12px; border-radius: 999px; background: var(--warn); border-color: var(--warn); color: #000; }
  footer { align-items: center; display: flex; gap: 6px; flex-wrap: wrap; padding: 6px 12px; background: var(--panel); border-top: 1px solid var(--border); font-size: 12px; }
</style>
