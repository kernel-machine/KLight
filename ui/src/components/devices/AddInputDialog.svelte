<script lang="ts">
  // Adds DJ software (OS2L): it connects over the network, so unlike a MIDI
  // controller it does not appear by itself.
  import Dialog from '../Dialog.svelte';
  import { OS2L_PORT } from '../../lib/inputs';

  let { taken, onadd, onclose }: { taken: (name: string) => boolean; onadd: (name: string, port: number) => void; onclose: () => void } = $props();

  let name = $state('VirtualDJ');
  let port = $state(OS2L_PORT);
  const valid = $derived(name.trim() !== '' && !taken(name) && Number.isInteger(port) && port > 0 && port < 65536);
  function add() {
    if (!valid) return;
    onadd(name, port);
    onclose();
  }
</script>

<Dialog title="Add DJ software (OS2L)" width={480} {onclose}>
  <p class="muted intro">MIDI controllers appear by themselves when plugged in. DJ software such as VirtualDJ connects over the network and has to be added here.</p>
  <div class="fields">
    <label class="field">Name <input bind:value={name} aria-label="OS2L input name" /></label>
    <label class="field">Port <input type="number" bind:value={port} aria-label="OS2L port" /></label>
  </div>
  {#if taken(name)}<span class="muted">An input with this name already exists.</span>{/if}

  {#snippet footer()}
    <span class="grow"></span>
    <button onclick={onclose}>Cancel</button>
    <button class="primary" disabled={!valid} onclick={add}>Add</button>
  {/snippet}
</Dialog>

<style>
  .intro { margin: 0; font-size: 13px; }
  .fields { display: grid; grid-template-columns: 2fr 1fr; gap: 12px; }
  .field { display: flex; flex-direction: column; gap: 4px; color: var(--muted); font-size: 13px; }
  .field input { color: var(--text); }
  .grow { flex: 1; }
</style>
