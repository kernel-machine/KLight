<script lang="ts">
  // Adds DJ software (OS2L): it connects over the network, so unlike a MIDI
  // controller it does not appear by itself.
  import Dialog from '../Dialog.svelte';
  import { newOs2lInput, OS2L_PORT } from '../../lib/inputs';
  import type { InputDeviceConfig } from '../../lib/protocol';

  let {
    devices,
    onadd,
    onclose,
  }: {
    devices: InputDeviceConfig[];
    /** Saves the new device; resolves to false if the engine refused it. */
    onadd: (device: InputDeviceConfig) => Promise<boolean>;
    onclose: () => void;
  } = $props();

  let name = $state('VirtualDJ');
  let port = $state(OS2L_PORT);
  let saving = $state(false);
  const result = $derived(newOs2lInput(name, port, devices));
  async function add() {
    if (!('device' in result) || saving) return;
    saving = true;
    try {
      // Stays open on a refusal, so what was typed is not lost.
      if (await onadd(result.device)) onclose();
    } finally {
      saving = false;
    }
  }
</script>

<Dialog title="Add DJ software (OS2L)" width={480} {onclose}>
  <p class="muted intro">MIDI controllers appear by themselves when plugged in. DJ software such as VirtualDJ connects over the network and has to be added here.</p>
  <div class="fields">
    <label class="field">Name <input bind:value={name} aria-label="OS2L input name" /></label>
    <label class="field">Port <input type="number" bind:value={port} aria-label="OS2L port" /></label>
  </div>
  {#if 'error' in result && result.error === 'taken'}<span class="muted">An input with this name already exists.</span>{/if}

  {#snippet footer()}
    <span class="grow"></span>
    <button onclick={onclose}>Cancel</button>
    <button class="primary" disabled={!('device' in result) || saving} onclick={add}>Add</button>
  {/snippet}
</Dialog>

<style>
  .intro { margin: 0; font-size: 13px; }
  .fields { display: grid; grid-template-columns: 2fr 1fr; gap: 12px; }
  .field { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 13px; }
  .field input { color: var(--text); }
  .grow { flex: 1; }
</style>
