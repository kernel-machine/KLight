<script lang="ts">
  import { app, run } from '../../lib/app.svelte';
  import type { OutputKind, SerialPortInfo, Universe } from '../../lib/protocol';

  const show = $derived(app.s.show!);
  const status = $derived(app.s.status);
  let ports = $state<SerialPortInfo[]>([]);

  async function refreshPorts() {
    try {
      const r = await fetch('/api/ports');
      ports = r.ok ? await r.json() : [];
    } catch {
      ports = [];
    }
  }
  $effect(() => {
    refreshPorts();
  });

  function assign(u: Universe, kind: OutputKind | '', serial: string) {
    const output = kind === '' ? null : { kind, serial_number: serial || null, port_hint: null };
    run({ type: 'set_universe_output', id: u.id, output });
  }

  function outStatus(id: number) {
    return status?.outputs.find((o) => o.universe === id);
  }
</script>

<section class="panel">
  <div class="head"><h2 class="grow">Outputs</h2><button onclick={refreshPorts}>Rescan USB</button></div>
  {#each show.universes as u (u.id)}
    {@const st = outStatus(u.id)}
    <div class="universe">
      <div class="title">
        <b class="grow">{u.id}: {u.name}</b>
        {#if st}
          <span class="badge {st.state === 'ok' ? 'ok' : 'danger'}">{st.state}</span>
          {#if !st.hardware_buffer}<span class="badge warn" title="If the engine stops, the output stops">no hardware buffer</span>{/if}
        {:else if u.output}<span class="badge muted" title="The engine has not reported on this output yet">waiting</span>
        {:else}<span class="badge muted">no output</span>{/if}
      </div>
      <div class="pair">
        <select aria-label="Interface of universe {u.id}" value={u.output?.kind ?? ''} onchange={(e) => assign(u, e.currentTarget.value as OutputKind | '', u.output?.serial_number ?? ports[0]?.serial_number ?? '')}>
          <option value="">— none —</option>
          <option value="EnttecPro">Enttec DMX USB Pro</option>
          <option value="OpenDmx">Enttec Open DMX</option>
          <option value="Fake">Simulated</option>
        </select>
        <select aria-label="Serial number of universe {u.id}" value={u.output?.serial_number ?? ''} disabled={!u.output} onchange={(e) => u.output && assign(u, u.output.kind, e.currentTarget.value)}>
          <option value="">—</option>
          {#each ports.filter((p) => p.serial_number) as p (p.port)}
            <option value={p.serial_number}>{p.serial_number} ({p.product ?? p.port}){p.is_ftdi ? '' : ' · not FTDI'}</option>
          {/each}
          {#if u.output?.serial_number && !ports.some((p) => p.serial_number === u.output?.serial_number)}
            <option value={u.output.serial_number}>{u.output.serial_number} (not connected)</option>
          {/if}
        </select>
      </div>
      {#if st}
        <div class="muted detail">{st.frames_sent} frames · {st.errors} errors</div>
        {#if st.last_error}<div class="muted detail">{st.last_error}</div>{/if}
      {/if}
    </div>
  {/each}
  <p class="muted">Interfaces are matched by USB serial number: plugging them into another port keeps the universe.</p>
</section>

<style>
  .head { display: flex; align-items: center; gap: 8px; margin-bottom: 12px; }
  .head h2 { margin: 0; }
  .universe { border: 1px solid var(--border); border-radius: 6px; padding: 10px 12px; margin-bottom: 8px; }
  .title { display: flex; align-items: center; gap: 8px; margin-bottom: 8px; flex-wrap: wrap; }
  .pair { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
  .pair select { min-width: 0; }
  .detail { font-size: 12px; margin-top: 6px; }
  p { font-size: 12px; margin: 8px 0 0; }
</style>
