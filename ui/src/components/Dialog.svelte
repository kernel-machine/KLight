<script lang="ts">
  // A modal dialog: title bar with a close button, a body and an optional
  // footer for the buttons. Closes on Escape and on a click outside it.
  import type { Snippet } from 'svelte';

  let {
    title,
    subtitle,
    width = 520,
    onclose,
    children,
    footer,
  }: {
    title: string;
    subtitle?: string;
    /** Preferred width in px; never wider than the window. */
    width?: number;
    onclose: () => void;
    children: Snippet;
    footer?: Snippet;
  } = $props();
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && onclose()} />

<div class="backdrop" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={title} style:width={`min(${width}px, 94vw)`}>
    <header>
      <div class="grow">
        <div class="title">{title}</div>
        {#if subtitle}<div class="muted sub">{subtitle}</div>{/if}
      </div>
      <button class="close" aria-label="Close" onclick={onclose}>✕</button>
    </header>
    <div class="body">{@render children()}</div>
    {#if footer}<footer>{@render footer()}</footer>{/if}
  </div>
</div>

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); display: flex; align-items: flex-start; justify-content: center; padding-top: 12vh; z-index: 40; }
  .dialog { max-height: 82vh; display: flex; flex-direction: column; background: var(--panel); border: 1px solid var(--border); border-radius: 10px; box-shadow: 0 16px 48px rgba(0, 0, 0, 0.6); }
  header { display: flex; align-items: center; gap: 10px; padding: 12px 16px; border-bottom: 1px solid var(--border); }
  .grow { flex: 1; min-width: 0; }
  .title { font-size: 16px; font-weight: 600; }
  .sub { font-size: 12px; }
  .close { background: none; border: none; color: var(--muted); font-size: 16px; width: 34px; height: 34px; padding: 0; }
  .body { padding: 14px 16px; display: flex; flex-direction: column; gap: 12px; overflow: auto; }
  footer { display: flex; align-items: center; gap: 8px; padding: 10px 16px; border-top: 1px solid var(--border); }
</style>
