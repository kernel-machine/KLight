<script lang="ts">
  // Shows the question asked through `lib/dialogs.svelte.ts`, if any.
  import { questions } from '../lib/dialogs.svelte';
  import Dialog from './Dialog.svelte';

  const q = $derived(questions.current);
  let text = $state('');
  // Each new text question starts from its own suggested value.
  $effect(() => {
    if (q?.kind === 'text') text = q.value;
  });

  function cancel() {
    if (q?.kind === 'text') q.resolve(null);
    else q?.resolve(false);
  }
  function accept() {
    if (q?.kind === 'text') q.resolve(text);
    else q?.resolve(true);
  }
  // Escape answers this question only, not the dialog underneath it.
  function onkeydown(e: KeyboardEvent) {
    if (q && e.key === 'Escape') {
      e.stopPropagation();
      cancel();
    }
  }
  const focus = (node: HTMLInputElement) => {
    node.focus();
    node.select();
  };
</script>

<svelte:window onkeydowncapture={onkeydown} />

{#if q}
  {#key q}
    <Dialog title={q.title} width={440} onclose={cancel}>
      {#if q.kind === 'text'}
        <form onsubmit={(e) => { e.preventDefault(); accept(); }}>
          {#if q.label}<label for="ask-text">{q.label}</label>{/if}
          <input id="ask-text" type={q.secret ? 'password' : 'text'} bind:value={text} use:focus autocomplete="off" />
        </form>
      {:else}
        <div class="message">{q.message}</div>
      {/if}
      {#snippet footer()}
        <span class="grow"></span>
        <button onclick={cancel}>Cancel</button>
        <button class="primary" onclick={accept}>{q.kind === 'confirm' ? q.okLabel : 'OK'}</button>
      {/snippet}
    </Dialog>
  {/key}
{/if}

<style>
  form { display: flex; flex-direction: column; gap: 6px; }
  .message { white-space: pre-line; }
  .grow { flex: 1; }
</style>
