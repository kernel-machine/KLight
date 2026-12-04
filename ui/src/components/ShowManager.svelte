<script lang="ts">
  import { app, client, notify, setPref, pref } from '../lib/app.svelte';
  import { enterDesignMode } from '../lib/designMode';
  import { isLocalClient } from '../lib/localClient';
  import { inDesktop, pickOpenPath, pickSavePath } from '../lib/desktop';
  import { importedShowName, showFileName } from '../lib/showFile';
  import { saveStatus } from '../lib/saveStatus';
  import { untrack } from 'svelte';
  import { askConfirm, askText } from '../lib/dialogs.svelte';
  import Dialog from './Dialog.svelte';
  import type { Show } from '../lib/protocol/Show';

  type Backup = {
    id: string;
    path: string;
    modified_ms: number | null;
    size_bytes: number;
    valid: boolean;
    error: string | null;
  };
  type OpenedShow = {
    show: Show;
    path: string;
    recovered_from: { backup_path: string; modified_ms: number | null; reason: string } | null;
  };

  /**
   * `open`: a show to switch to (a file opened with the app). A new object is
   * a new request, also for the same path or while the dialog is already open.
   */
  let { onclose, open }: { onclose: () => void; open?: { path: string } } = $props();
  let path = $state(app.s.status?.show_path ?? '');
  let backups = $state<Backup[]>([]);
  let busy = $state(false);
  let fileInput = $state<HTMLInputElement>();

  let recent = $state<string[]>(pref<string[]>('recent-shows', []));
  const localClient = isLocalClient();
  const save = $derived(saveStatus(app.s.status?.last_autosave_ms, app.s.status?.autosave_error, Date.now()));
  // In the desktop app the system dialog opens shows; the typed path comes
  // back if that dialog turns out not to be available.
  let nativeOpen = $state(inDesktop());

  async function request<T>(url: string, init?: RequestInit): Promise<T> {
    const response = await fetch(url, init);
    if (!response.ok) throw new Error(await response.text());
    return (await response.json()) as T;
  }

  function remember(filePath: string) {
    const next = [filePath, ...recent.filter((item) => item !== filePath)].slice(0, 8);
    recent = next;
    setPref('recent-shows', next);
  }

  function siblingPath(fileName: string): string {
    const current = app.s.status?.show_path ?? '';
    const slash = Math.max(current.lastIndexOf('/'), current.lastIndexOf('\\'));
    return slash >= 0 ? `${current.slice(0, slash + 1)}${fileName}` : fileName;
  }

  async function confirmSwitch(): Promise<boolean> {
    const runtime = app.s.runtime?.state;
    const liveOutputs = app.s.status?.outputs.some((output) => output.state === 'ok') ?? false;
    const runningFunctions = (runtime?.active.length ?? 0) > 0;
    if (runtime?.mode !== 'Show' && !liveOutputs && !runningFunctions) return true;
    return askConfirm(
      `Switching shows while ${runtime?.mode === 'Show' ? 'Show mode is active' : liveOutputs ? 'outputs are live' : 'a function is running'} can interrupt the current performance. Continue?`,
      { title: 'Switch show', okLabel: 'Continue' },
    );
  }

  async function prepareSwitch(): Promise<boolean | null> {
    if (!(await confirmSwitch())) return null;
    const wasShow = app.s.runtime?.state.mode === 'Show';
    if (wasShow) {
      try {
        if (!(await enterDesignMode(
          (command) => client.command(command),
          () => askText('Design mode', { label: 'PIN', secret: true }),
        ))) return null;
      } catch (error) {
        notify(String(error), 'error');
        return null;
      }
    }
    return wasShow;
  }

  async function restoreMode(wasShow: boolean) {
    if (!wasShow) return;
    try {
      await client.command({ type: 'set_mode', mode: 'Show', pin: null });
    } catch (error) {
      notify(`Could not restore Show mode: ${String(error)}`, 'error');
    }
  }

  function recordOpened(opened: OpenedShow) {
    path = opened.path;
    remember(opened.path);
    if (opened.recovered_from) {
      const date = opened.recovered_from.modified_ms
        ? new Date(opened.recovered_from.modified_ms).toLocaleString()
        : 'unknown date';
      notify(
        `Recovered "${opened.show.name}" from ${opened.recovered_from.backup_path} (${date}). ${opened.recovered_from.reason}`,
        'warning',
      );
    }
  }

  async function loadShow(
    filePath: string,
    recovery?: OpenedShow['recovered_from'],
  ) {
    const wasShow = await prepareSwitch();
    if (wasShow === null) return false;
    try {
      const opened = await request<OpenedShow>('/api/show/path', {
        method: 'PUT',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ path: filePath }),
      });
      recordOpened({ ...opened, recovered_from: opened.recovered_from ?? recovery ?? null });
      return true;
    } catch (error) {
      await restoreMode(wasShow);
      notify(String(error), 'error');
      return false;
    }
  }

  // A show asked for from outside (a file opened with the app): switch to it,
  // and the dialog has nothing more to say if that worked. If it did not
  // (refused, cancelled, unreadable) the dialog stays open with the path,
  // shown in the typed-path field also in the desktop app so it can be fixed.
  $effect(() => {
    const asked = open;
    if (!asked) return;
    untrack(() => {
      path = asked.path;
      void openPath(asked.path).then((ok) => {
        if (ok) onclose();
        else nativeOpen = false;
      });
    });
  });

  /** Opens and switches to a show; `true` if the switch happened. */
  async function openPath(filePath = path): Promise<boolean> {
    if (!filePath.trim()) {
      notify('Enter the full path to a show file.', 'error');
      return false;
    }
    busy = true;
    try {
      const opened = await request<OpenedShow>(`/api/show/open?path=${encodeURIComponent(filePath)}`);
      if (await loadShow(opened.path, opened.recovered_from)) {
        path = opened.path;
        await refreshBackups();
        return true;
      }
      return false;
    } catch (error) {
      notify(String(error), 'error');
      return false;
    } finally {
      busy = false;
    }
  }

  /**
   * Where to write a show file: the system's save dialog in the desktop app,
   * a text question anywhere else. `native` tells which one answered (the
   * system dialog has already asked before replacing a file). `null` = cancelled.
   */
  async function choosePath(title: string, suggested: string): Promise<{ path: string; native: boolean } | null> {
    const picked = await pickSavePath(suggested, title);
    if (picked === null) return null;
    if (picked !== undefined) return { path: picked, native: true };
    const typed = (await askText(title, { label: 'Full path of the file', value: suggested }))?.trim();
    return typed ? { path: typed, native: false } : null;
  }

  /** Lets the user pick the show in the system's file dialog, then opens it. */
  async function browseAndOpen() {
    const picked = await pickOpenPath(app.s.status?.show_path || path, 'Open show');
    if (picked === undefined) {
      notify('The system file dialog is not available: type the path of the show.', 'error');
      nativeOpen = false;
    }
    else if (picked) await openPath(picked);
  }

  async function createShow() {
    const name = (await askText('New show', { label: 'Name for the new show', value: 'New show' }))?.trim();
    if (!name) return;
    const filePath = (await choosePath('Create new show', siblingPath(showFileName(name))))?.path;
    if (!filePath) return;
    const wasShow = await prepareSwitch();
    if (wasShow === null) return;
    busy = true;
    try {
      const created = await request<OpenedShow>('/api/show/new', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ name, path: filePath }),
      });
      recordOpened(created);
      await refreshBackups();
    } catch (error) {
      await restoreMode(wasShow);
      notify(String(error), 'error');
    } finally {
      busy = false;
    }
  }

  async function saveAs() {
    const chosen = await choosePath('Save show as', app.s.status?.show_path || path);
    if (!chosen) return;
    const filePath = chosen.path;
    busy = true;
    try {
      const save = async (overwrite: boolean) =>
        request<{ path: string }>('/api/show/save-as', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ path: filePath, overwrite }),
        });
      let result: { path: string };
      try {
        result = await save(chosen.native);
      } catch (error) {
        if (!String(error).includes('explicit overwrite confirmation')) throw error;
        if (!(await askConfirm(`"${filePath}" already exists. Save a new backup and replace it?`, { title: 'Replace file', okLabel: 'Replace' }))) return;
        result = await save(true);
      }
      path = result.path;
      remember(path);
      await refreshBackups();
      notify(`Saved "${app.s.show?.name ?? 'show'}" as ${path}`);
    } catch (error) {
      notify(String(error), 'error');
    } finally {
      busy = false;
    }
  }

  function exportShow() {
    const show = app.s.show;
    if (!show) return;
    const data = new Blob([`${JSON.stringify(show, null, 2)}\n`], { type: 'application/json' });
    const url = URL.createObjectURL(data);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = showFileName(show.name);
    anchor.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function importFile(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    const filePath = (await choosePath('Save imported show as', siblingPath(importedShowName(file.name))))?.path;
    if (!filePath) return;
    const wasShow = await prepareSwitch();
    if (wasShow === null) return;
    busy = true;
    try {
      const imported = await request<OpenedShow>(`/api/show/import?path=${encodeURIComponent(filePath)}`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: await file.arrayBuffer(),
      });
      recordOpened(imported);
      await refreshBackups();
    } catch (error) {
      await restoreMode(wasShow);
      notify(String(error), 'error');
    } finally {
      busy = false;
    }
  }

  async function refreshBackups() {
    if (!localClient) return;
    try {
      backups = await request<Backup[]>('/api/show/backups');
    } catch (error) {
      notify(String(error), 'error');
    }
  }

  async function restoreCopy(backup: Backup) {
    const filePath = (await choosePath('Save restored copy as', siblingPath(showFileName(`restored-${backup.id}`))))?.path;
    if (!filePath) return;
    const wasShow = await prepareSwitch();
    if (wasShow === null) return;
    busy = true;
    try {
      const restored = await request<OpenedShow>('/api/show/restore-copy', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ id: backup.id, path: filePath }),
      });
      recordOpened(restored);
      await refreshBackups();
    } catch (error) {
      await restoreMode(wasShow);
      notify(String(error), 'error');
    } finally {
      busy = false;
    }
  }

  $effect(() => {
    if (localClient) void refreshBackups();
  });
</script>

<Dialog title="Show management" subtitle={app.s.show?.name ?? 'No show loaded'} width={640} {onclose}>
  <div class="section">
    <label for="show-path">Current file</label>
    <div class="path">{app.s.status?.show_path ?? 'Not available'}</div>
    <!-- Not a live region: the time since the last save changes every second. -->
    <div class="muted">
      <strong>{save.tone === 'ok' ? '✓ ' : ''}{save.text}.</strong>
      There is no Save button: KLight saves the show by itself after every change.
    </div>
    {#if localClient}
      {#if !nativeOpen}
        <!-- Without the desktop app there is no system file dialog: the path is typed. -->
        <label for="open-path">Open show by full path</label>
        <div class="row">
          <input id="open-path" bind:value={path} placeholder="/path/to/event.klight" />
          <button disabled={busy} onclick={() => openPath()}>Open</button>
        </div>
      {/if}
      <div class="row actions">
        {#if nativeOpen}
          <button disabled={busy} onclick={browseAndOpen}>Open…</button>
        {/if}
        <button disabled={busy} onclick={createShow}>New</button>
        <button disabled={busy} onclick={saveAs}>Save As</button>
        <button disabled={busy} onclick={() => fileInput?.click()}>Import file…</button>
        <input
          bind:this={fileInput}
          class="hidden"
          type="file"
          accept=".json,application/json"
          onchange={importFile}
        />
      </div>
    {/if}
    <button onclick={exportShow}>Export current show</button>
  </div>

  {#if localClient}
    <div class="section">
      <h3>Recent shows</h3>
      {#if recent.length}
        {#each recent as filePath (filePath)}
          <button class="recent" disabled={busy} onclick={() => openPath(filePath)}>{filePath}</button>
        {/each}
      {:else}
        <div class="muted">Shows opened or saved here will appear in this list.</div>
      {/if}
    </div>
    <div class="section">
      <div class="row spread">
        <h3>Restore from backup as a copy</h3>
        <button disabled={busy} onclick={refreshBackups}>Refresh</button>
      </div>
      {#if backups.length}
        {#each backups as backup (backup.id)}
          <div class="backup">
            <div>
              <strong>{backup.path}</strong>
              <div class="muted">
                {backup.modified_ms ? new Date(backup.modified_ms).toLocaleString() : 'Date unavailable'}
                · {(backup.size_bytes / 1024).toFixed(1)} KB
                {backup.valid ? '' : ` · Invalid: ${backup.error}`}
              </div>
            </div>
            <button disabled={busy || !backup.valid} onclick={() => restoreCopy(backup)}>Restore as copy</button>
          </div>
        {/each}
      {:else}
        <div class="muted">No backups for this show.</div>
      {/if}
    </div>
  {/if}
</Dialog>

<style>
  .section { display: flex; flex-direction: column; gap: 8px; }
  .section + .section { border-top: 1px solid var(--border); padding-top: 12px; }
  h3 { margin: 0; font-size: 14px; }
  .row { display: flex; gap: 8px; align-items: center; }
  .row input { flex: 1; min-width: 0; }
  .actions { flex-wrap: wrap; }
  .path, .recent { overflow-wrap: anywhere; }
  .path { color: var(--muted); font-size: 12px; }
  .recent { text-align: left; }
  .backup { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 8px 0; border-top: 1px solid var(--border); }
  .backup strong { overflow-wrap: anywhere; }
  .backup button { flex-shrink: 0; }
  .muted { color: var(--muted); font-size: 12px; }
  .spread { justify-content: space-between; }
  .hidden { display: none; }
</style>
