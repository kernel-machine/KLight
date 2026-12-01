<script lang="ts">
  // Which source drives the musical clock; the Sync button is in the master bar.
  import { app, run } from '../../lib/app.svelte';
  import { syncState } from '../../lib/core';
  import { SYNC_SOURCES, tempoLabel } from '../../lib/tempo';
  import type { SyncSource } from '../../lib/protocol';

  const status = $derived(app.s.status);
  const tempo = $derived(app.s.runtime?.state.tempo);
  const disabled = $derived(app.s.connection !== 'connected' || app.s.permission === 'read_only');
  const label = $derived(tempo ? tempoLabel(tempo, syncState(tempo), status?.link) : null);
  /** OS2L chosen with nothing for the DJ software to connect to. */
  const unheard = $derived(tempo?.sync === 'Os2l' && !app.s.show?.input_devices.some((d) => d.kind.type === 'os2l'));
</script>

{#if tempo && label}
  <div class="row tempo" role="group" aria-label="Tempo">
    <label>
      Tempo source
      <select
        {disabled}
        value={tempo.sync ?? 'Tap'}
        onchange={(e) => run({ type: 'set_tempo_source', source: e.currentTarget.value as SyncSource })}
      >
        {#each SYNC_SOURCES as s (s.value)}
          {@const missing = s.value === 'Link' && !!status && !status.link}
          <option value={s.value} disabled={missing}>{s.label}{missing ? ' (not in this build)' : ''}</option>
        {/each}
      </select>
    </label>
    <span class="badge {label.warn ? 'warn' : ''}">{tempo.bpm.toFixed(1)} BPM · {label.text}</span>
    {#if unheard}<span class="muted">Use Add input to add the DJ software and receive its beats.</span>{/if}
  </div>
{/if}

<style>
  .tempo { margin-bottom: 4px; padding: 8px 12px; background: var(--panel-2); border-radius: 6px; }
</style>
