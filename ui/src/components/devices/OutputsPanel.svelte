<script lang="ts">
  import { app, run } from '../../lib/app.svelte';
  import { artnetDefaultUniverse, artnetUniverseForNode, artnetUniverseFromText, openDmxDefaultHz, openDmxMaxHz, openDmxRefreshFromText } from '../../lib/core';
  import type { ArtNetNodeInfo, OutputAssignment, OutputKind, SerialPortInfo, Universe } from '../../lib/protocol';

  const show = $derived(app.s.show!);
  const status = $derived(app.s.status);
  const canEdit = $derived(
    app.s.connection === 'connected' &&
    app.s.permission === 'full' &&
    app.s.runtime?.state.mode === 'Design',
  );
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

  // Art-Net nodes answer a poll every few seconds: keep the list fresh while the panel is open.
  let nodes = $state<ArtNetNodeInfo[]>([]);
  async function refreshNodes() {
    try {
      const r = await fetch('/api/artnet/nodes');
      nodes = r.ok ? await r.json() : [];
    } catch {
      nodes = [];
    }
  }
  $effect(() => {
    refreshNodes();
    const t = setInterval(refreshNodes, 3000);
    return () => clearInterval(t);
  });

  const BLANK: OutputAssignment = { kind: 'Fake', serial_number: null, port_hint: null, address: null, artnet_universe: null, refresh_hz: null, device_port: null };

  function currentOutput(id: number): OutputAssignment | null {
    return app.s.show?.universes.find((u) => u.id === id)?.output ?? null;
  }

  async function setOutput(
    u: Universe,
    output: OutputAssignment | null,
    control: HTMLSelectElement | HTMLInputElement,
    restoreValue: (current: OutputAssignment | null) => string,
  ) {
    if (!(await run({ type: 'set_universe_output', id: u.id, output }))) control.value = restoreValue(currentOutput(u.id));
  }

  function assign(
    u: Universe,
    kind: OutputKind | '',
    serial: string,
    control: HTMLSelectElement,
    restoreValue: (current: OutputAssignment | null) => string = (current) => current?.kind ?? '',
  ) {
    if (kind === '') return setOutput(u, null, control, restoreValue);
    if (kind === 'ArtNet') {
      return setOutput(
        u,
        { ...BLANK, kind, address: u.output?.address ?? null, artnet_universe: u.output?.artnet_universe ?? null },
        control,
        restoreValue,
      );
    }
    return setOutput(
      u,
      {
        ...BLANK,
        kind,
        serial_number: serial || null,
        device_port: kind === 'EnttecProMk2' ? (u.output?.device_port ?? 1) : null,
        // The rate belongs to the interface: switching serial number keeps it.
        refresh_hz: kind === 'OpenDmx' ? (u.output?.refresh_hz ?? null) : null,
      },
      control,
      restoreValue,
    );
  }

  function setNode(u: Universe, ip: string, control: HTMLSelectElement) {
    if (!u.output) return;
    const artnet_universe = artnetUniverseForNode(nodes.find((n) => n.ip === ip)?.output_universes ?? [], u.output.artnet_universe);
    return setOutput(u, { ...u.output, address: ip || null, artnet_universe }, control, (current) => current?.address ?? '');
  }

  // Text the engine would refuse is not sent: the field goes back to the current universe.
  function setPortAddress(u: Universe, input: HTMLInputElement) {
    if (!u.output) return;
    // A number field reports text it cannot parse as "", which would read as
    // a blank field (back to the default): refuse it instead.
    const typed = input.validity.badInput ? null : artnetUniverseFromText(input.value);
    if (!typed) {
      input.value = String(u.output.artnet_universe ?? '');
      return;
    }
    void setOutput(u, { ...u.output, artnet_universe: typed.value }, input, (current) => String(current?.artnet_universe ?? ''));
  }

  // Blank goes back to the fastest rate; text the engine would refuse is not sent: the field goes back to the current rate.
  function setRefresh(u: Universe, input: HTMLInputElement) {
    if (!u.output) return;
    const typed = input.validity.badInput ? null : openDmxRefreshFromText(input.value);
    if (!typed) {
      input.value = String(u.output.refresh_hz ?? '');
      return;
    }
    void setOutput(u, { ...u.output, refresh_hz: typed.value }, input, (current) => String(current?.refresh_hz ?? ''));
  }

  function nodeLabel(n: ArtNetNodeInfo) {
    return `${n.short_name || n.long_name || 'Node'} · ${n.ip}`;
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
          {#if !st.hardware_buffer && st.kind !== 'ArtNet'}<span class="badge warn" title="If the engine stops, the output stops">no hardware buffer</span>{/if}
        {:else if u.output}<span class="badge muted" title="The engine has not reported on this output yet">waiting</span>
        {:else}<span class="badge muted">no output</span>{/if}
      </div>
      <div class="pair">
        <select aria-label="Interface of universe {u.id}" value={u.output?.kind ?? ''} disabled={!canEdit} title={!canEdit ? 'Switch to Design mode with full permission to change outputs' : undefined} onchange={(e) => assign(u, e.currentTarget.value as OutputKind | '', u.output?.serial_number ?? ports[0]?.serial_number ?? '', e.currentTarget)}>
          <option value="">— none —</option>
          <option value="EnttecPro">Enttec DMX USB Pro</option>
          <option value="EnttecProMk2">Enttec DMX USB Pro Mk2 (2 outputs)</option>
          <option value="OpenDmx">Enttec Open DMX</option>
          <option value="ArtNet">Art-Net</option>
          <option value="Fake">Simulated</option>
        </select>
        {#if u.output?.kind === 'ArtNet'}
          <select aria-label="Art-Net node of universe {u.id}" value={u.output.address ?? ''} disabled={!canEdit} title={!canEdit ? 'Switch to Design mode with full permission to change outputs' : undefined} onchange={(e) => setNode(u, e.currentTarget.value, e.currentTarget)}>
            <option value="">Broadcast (every node)</option>
            {#each nodes as n (n.ip)}
              <option value={n.ip}>{nodeLabel(n)}</option>
            {/each}
            {#if u.output.address && !nodes.some((n) => n.ip === u.output?.address)}
              <option value={u.output.address}>{u.output.address} (not seen)</option>
            {/if}
          </select>
        {:else}
          <select aria-label="Serial number of universe {u.id}" value={u.output?.serial_number ?? ''} disabled={!canEdit || !u.output} title={!canEdit ? 'Switch to Design mode with full permission to change outputs' : undefined} onchange={(e) => u.output && assign(u, u.output.kind, e.currentTarget.value, e.currentTarget, (current) => current?.serial_number ?? '')}>
            <option value="">—</option>
            {#each ports.filter((p) => p.serial_number) as p (p.port)}
              <option value={p.serial_number}>{p.serial_number} ({p.product ?? p.port}){p.is_ftdi ? '' : ' · not FTDI'}</option>
            {/each}
            {#if u.output?.serial_number && !ports.some((p) => p.serial_number === u.output?.serial_number)}
              <option value={u.output.serial_number}>{u.output.serial_number} (not connected)</option>
            {/if}
          </select>
        {/if}
      </div>
      {#if u.output?.kind === 'ArtNet'}
        <label class="muted detail">
          Art-Net universe
          <input type="number" aria-label="Art-Net universe of universe {u.id}" placeholder={String(artnetDefaultUniverse(u.id))} value={u.output.artnet_universe ?? ''} min="0" max="32767" step="1" disabled={!canEdit} title={!canEdit ? 'Switch to Design mode with full permission to change outputs' : undefined} onchange={(e) => setPortAddress(u, e.currentTarget)} />
          {#if u.output.artnet_universe == null}<span>(default: {artnetDefaultUniverse(u.id)})</span>{/if}
        </label>
      {/if}
      {#if u.output?.kind === 'OpenDmx'}
        <label class="muted detail">
          Refresh rate
          <input type="number" aria-label="Refresh rate of universe {u.id}" placeholder={String(openDmxDefaultHz())} value={u.output.refresh_hz ?? ''} min="1" max={openDmxMaxHz()} step="1" disabled={!canEdit} title={!canEdit ? 'Switch to Design mode with full permission to change outputs' : undefined} onchange={(e) => setRefresh(u, e.currentTarget)} />
          Hz
          {#if u.output.refresh_hz == null}<span>(default: {openDmxDefaultHz()} Hz, at most {openDmxMaxHz()})</span>{/if}
        </label>
      {/if}
      {#if u.output?.kind === 'EnttecProMk2'}
        <label class="muted detail">
          Output of the Mk2
          <select aria-label="Mk2 output of universe {u.id}" value={String(u.output.device_port ?? 1)} disabled={!canEdit} title={!canEdit ? 'Switch to Design mode with full permission to change outputs' : undefined} onchange={(e) => u.output && setOutput(u, { ...u.output, device_port: Number(e.currentTarget.value) }, e.currentTarget, (current) => String(current?.device_port ?? 1))}>
            <option value="1">1</option>
            <option value="2">2</option>
          </select>
        </label>
      {/if}
      {#if st}
        <div class="muted detail">{st.frames_sent} frames · {st.errors} errors</div>
        {#if st.last_error}<div class="muted detail">{st.last_error}</div>{/if}
      {/if}
    </div>
  {/each}
  <h3>Art-Net nodes on the network</h3>
  {#if nodes.length === 0}
    <p class="muted">No node answered yet. Nodes must be on the same network and subnet as this computer.</p>
  {:else}
    {#each nodes as n (n.ip)}
      <div class="node">
        <span class="badge ok">online</span>
        <b>{n.short_name || n.long_name || 'Node'}</b>
        <span class="muted">{n.ip}</span>
        <span class="muted grow">
          {#if n.output_universes.length}outputs universe {n.output_universes.join(', ')}{:else}no outputs{/if}
        </span>
      </div>
    {/each}
  {/if}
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
  h3 { font-size: 13px; margin: 16px 0 8px; }
  .node { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; border: 1px solid var(--border); border-radius: 6px; padding: 6px 12px; margin-bottom: 6px; font-size: 13px; }
  label.detail input { width: 80px; margin: 0 6px; }
</style>
