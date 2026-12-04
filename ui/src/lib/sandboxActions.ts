// What the buttons of the sandbox do (SPEC §8.5): the engine decides, this
// asks for the PIN, confirms before work is lost and tells the operator.
import { client, notify } from './app.svelte';
import { CommandFailed } from './client';
import { askConfirm, askText } from './dialogs.svelte';
import type { SandboxItem } from './protocol';

const fail = (e: unknown) => notify(e instanceof CommandFailed ? e.message : String(e), 'error');

/** Opens the sandbox; the PIN is asked only when the engine asks for it. */
export async function enterSandbox(askPin: () => string | null | Promise<string | null> = () => askText('Sandbox', { label: 'PIN', secret: true })): Promise<void> {
  try {
    await client.sandboxEnter(null);
  } catch (e) {
    const needsPin = e instanceof CommandFailed && e.error.kind === 'command' && e.error.error.type === 'bad_pin';
    if (!needsPin) return fail(e);
    const pin = await askPin();
    if (!pin) return;
    await client.sandboxEnter(pin).catch(fail);
  }
}

/** Hands the work over to the live, as one undo step. */
export async function commitSandbox(): Promise<void> {
  try {
    await client.sandboxCommit();
    notify('Sandbox committed to the live show', 'info');
  } catch (e) {
    fail(e);
  }
}

/** Closes the sandbox leaving the live as it was; asks first, since the work is lost. */
export async function discardSandbox(edits: number, confirm: (text: string) => boolean | Promise<boolean> = (t) => askConfirm(t, { title: 'Discard sandbox', okLabel: 'Discard' })): Promise<void> {
  const what = edits === 0 ? 'Close the sandbox?' : `Discard the sandbox? Its ${edits} edit${edits === 1 ? '' : 's'} will be lost.`;
  if (!(await confirm(what))) return;
  await client.sandboxDiscard().catch(fail);
}

export async function restoreSandbox(): Promise<void> {
  await client.sandboxRestore().catch(fail);
}

/** A detached item (all of them with `null`) takes the state it has on the live and follows it again. */
export async function followLive(item: SandboxItem | null): Promise<void> {
  await client.command({ type: 'sandbox_follow_live', item }).catch(fail);
}

/** Takes over a sandbox whose owner went away (a page that was reloaded). */
export async function takeOverSandbox(): Promise<void> {
  await client.sandboxTakeOver().catch(fail);
}
