<script lang="ts">
  import { app, client, notify, setPref, pref } from '../lib/app.svelte';
  import { enterDesignMode } from '../lib/designMode';
  import { inDesktop, pickShowToOpen, pickShowToSave, type SaveTarget } from '../lib/desktop';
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

  let { onclose }: { onclose: () => void } = $props();
  let path = $state(app.s.status?.show_path ?? '');
  let backups = $state<Backup[]>([]);
  let busy = $state(false);
  let fileInput = $state<HTMLInputElement>();

  let recent = $state<string[]>(pref<string[]>('recent-shows', []));
  const localClient = typeof location !== 'undefined' &&
    (['localhost', '127.0.0.1', '::1', '[::1]'].includes(location.hostname) ||
      location.hostname.endsWith('.localhost') ||
      location.protocol === 'tauri:' ||
      location.protocol === 'file:');
  // In the desktop app show files are chosen with the system's file dialogs;
  // in a browser the full path is typed (the engine runs on this computer).
  const desktop = inDesktop();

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

  function baseName(filePath: string): string {
    return filePath.slice(Math.max(filePath.lastIndexOf('/'), filePath.lastIndexOf('\\')) + 1);
  }

  /** Asks where to write a show file: the system's save dialog in the desktop
   * app, a typed full path elsewhere. Null when the user cancels. */
  async function askSavePath(dialogTitle: string, promptText: string, fileName: string): Promise<SaveTarget | null> {
    if (desktop) {
      try {
        return await pickShowToSave(dialogTitle, app.s.status?.show_path ?? '', fileName);
      } catch (error) {
        notify(String(error), 'error');
        return null;
      }
    }
    const typed = window.prompt(promptText, siblingPath(fileName))?.trim();
    return typed ? { path: typed, replaceConfirmed: false } : null;
  }

  async function browse() {
    let picked: string | null;
    try {
      picked = await pickShowToOpen(app.s.status?.show_path ?? '');
    } catch (error) {
      notify(String(error), 'error');
      return;
    }
    if (picked) await openPath(picked);
  }

  function confirmSwitch(): boolean {
    const runtime = app.s.runtime?.state;
    const liveOutputs = app.s.status?.outputs.some((output) => output.state === 'ok') ?? false;
    const runningFunctions = (runtime?.active.length ?? 0) > 0;
    if (runtime?.mode !== 'Show' && !liveOutputs && !runningFunctions) return true;
    return window.confirm(
      `Switching shows while ${runtime?.mode === 'Show' ? 'Show mode is active' : liveOutputs ? 'outputs are live' : 'a function is running'} can interrupt the current performance. Continue?`,
    );
  }

  async function prepareSwitch(): Promise<boolean | null> {
    if (!confirmSwitch()) return null;
    const wasShow = app.s.runtime?.state.mode === 'Show';
    if (wasShow) {
      try {
        if (!(await enterDesignMode(
          (command) => client.command(command),
          () => window.prompt('PIN for Design mode'),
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

  async function openPath(filePath = path) {
    if (!filePath.trim()) {
      notify('Enter the full path to a show file.', 'error');
      return;
    }
    busy = true;
    try {
      const opened = await request<OpenedShow>(`/api/show/open?path=${encodeURIComponent(filePath)}`);
      if (await loadShow(opened.path, opened.recovered_from)) {
        path = opened.path;
        await refreshBackups();
      }
    } catch (error) {
      notify(String(error), 'error');
    } finally {
      busy = false;
    }
  }

  async function createShow() {
    const name = window.prompt('Name for the new show', 'New show')?.trim();
    if (!name) return;
    const safeName = name.replace(/[\\/:*?"<>|]/g, '_');
    const target = await askSavePath('New show', 'Full path for the new show file', `${safeName}.klight.json`);
    if (!target) return;
    const filePath = target.path;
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
    const target = await askSavePath('Save show as', 'Full path to save this show as', baseName(path) || 'show.klight.json');
    if (!target) return;
    const filePath = target.path;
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
        result = await save(false);
      } catch (error) {
        if (!String(error).includes('explicit overwrite confirmation')) throw error;
        // The system's save dialog has already asked about replacing this file.
        if (!target.replaceConfirmed && !window.confirm(`"${filePath}" already exists. Save a new backup and replace it?`)) return;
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
    anchor.download = `${show.name.replace(/[\\/:*?"<>|]/g, '_')}.klight.json`;
    anchor.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function importFile(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    const target = await askSavePath(
      'Save the imported show as',
      'Full path for the imported show copy',
      file.name.replace(/\.klight\.json$|\.json$/i, '.klight.json'),
    );
    if (!target) return;
    const filePath = target.path;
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
    const target = await askSavePath(
      'Save the restored copy as',
      'Full path for a restored copy (the current show will not be overwritten)',
      `restored-${backup.id}.klight.json`,
    );
    if (!target) return;
    const filePath = target.path;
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
    {#if localClient}
      {#if !desktop}
        <label for="open-path">Open show by full path</label>
        <div class="row">
          <input id="open-path" bind:value={path} placeholder="/path/to/event.klight.json" />
          <button disabled={busy} onclick={() => openPath()}>Open</button>
        </div>
      {/if}
      <div class="row actions">
        {#if desktop}
          <button disabled={busy} onclick={browse}>Open…</button>
        {/if}
        <button disabled={busy} onclick={createShow}>{desktop ? 'New…' : 'New'}</button>
        <button disabled={busy} onclick={saveAs}>{desktop ? 'Save As…' : 'Save As'}</button>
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
