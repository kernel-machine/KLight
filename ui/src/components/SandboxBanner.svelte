<script lang="ts">
  // What the sandbox needs said outside its own buttons (SPEC §8.5): a sandbox
  // left open when the engine stopped can be reopened, one whose owner went
  // away can be discarded by any client with full permission.
  import { app, client } from '../lib/app.svelte';
  import { discardSandbox, restoreSandbox, takeOverSandbox } from '../lib/sandboxActions';

  const sb = $derived(app.sandbox);
  const full = $derived(app.s.permission === 'full');
</script>

{#if full && !sb.open && sb.restore !== null}
  <div class="banner" role="status">
    <span>A sandbox with {sb.restore} edit{sb.restore === 1 ? '' : 's'} was left open when the engine stopped.</span>
    <button class="primary" onclick={restoreSandbox}>Reopen it</button>
    <button onclick={() => client.sandboxDismissRestore()}>Drop it</button>
  </div>
{:else if full && !sb.open && sb.notice}
  <div class="banner warn" role="status">
    <span>{sb.notice}</span>
    <button onclick={() => client.sandboxDismissRestore()}>OK</button>
  </div>
{:else if full && sb.orphaned}
  <div class="banner warn" role="status">
    <span>The client that opened the sandbox went away ({sb.edits} edit{sb.edits === 1 ? '' : 's'}).</span>
    <button class="primary" onclick={takeOverSandbox}>Take it over</button>
    <button onclick={() => discardSandbox(sb.edits)}>Discard it</button>
  </div>
{/if}

<style>
  .banner { display: flex; align-items: center; gap: 10px; padding: 6px 12px; background: color-mix(in srgb, var(--accent) 18%, var(--panel)); border-bottom: 1px solid var(--border); font-size: 13px; }
  .banner.warn { background: color-mix(in srgb, var(--warn) 25%, var(--panel)); }
  .banner span { flex: 1; }
</style>
