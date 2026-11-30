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
  <div class="row"><h2>Outputs</h2><button onclick={refreshPorts}>Rescan USB</button></div>
  <table>
    <thead><tr><th>Universe</th><th>Interface</th><th>Serial number</th><th>Status</th></tr></thead>
    <tbody>
      {#each show.universes as u (u.id)}
        {@const st = outStatus(u.id)}
        <tr>
          <td>{u.id}: {u.name}</td>
          <td>
            <select value={u.output?.kind ?? ''} onchange={(e) => assign(u, e.currentTarget.value as OutputKind | '', u.output?.serial_number ?? ports[0]?.serial_number ?? '')}>
              <option value="">— none —</option>
              <option value="EnttecPro">Enttec DMX USB Pro</option>
              <option value="OpenDmx">Enttec Open DMX</option>
              <option value="Fake">Simulated</option>
            </select>
          </td>
          <td>
            <select value={u.output?.serial_number ?? ''} disabled={!u.output} onchange={(e) => u.output && assign(u, u.output.kind, e.currentTarget.value)}>
              <option value="">—</option>
              {#each ports.filter((p) => p.serial_number) as p (p.port)}
                <option value={p.serial_number}>{p.serial_number} ({p.product ?? p.port}){p.is_ftdi ? '' : ' · not FTDI'}</option>
              {/each}
              {#if u.output?.serial_number && !ports.some((p) => p.serial_number === u.output?.serial_number)}
                <option value={u.output.serial_number}>{u.output.serial_number} (not connected)</option>
              {/if}
            </select>
          </td>
          <td>
            {#if st}
              <span class="badge {st.state === 'ok' ? 'ok' : 'danger'}">{st.state}</span>
              {#if !st.hardware_buffer}<span class="badge warn" title="If the engine stops, the output stops">no hardware buffer</span>{/if}
              <span class="muted">{st.frames_sent} frames · {st.errors} errors</span>
              {#if st.last_error}<div class="muted">{st.last_error}</div>{/if}
            {:else}<span class="muted">—</span>{/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
  <p class="muted">Interfaces are matched by USB serial number: plugging them into another port keeps the universe.</p>
</section>
