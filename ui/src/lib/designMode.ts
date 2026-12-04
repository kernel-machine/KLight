// Switching to Design mode. Whether a PIN is needed is the engine's rule (a
// remote client and a show with a PIN): it is asked only when the engine
// refuses to switch without one.
import { CommandFailed } from './client';
import type { Command } from './protocol';

export async function enterDesignMode(send: (command: Command) => Promise<unknown>, askPin: () => string | null | Promise<string | null>): Promise<boolean> {
  try {
    await send({ type: 'set_mode', mode: 'Design', pin: null });
    return true;
  } catch (e) {
    const needsPin = e instanceof CommandFailed && e.error.kind === 'command' && e.error.error.type === 'bad_pin';
    if (!needsPin) throw e;
    const pin = await askPin();
    // Cancelled: the mode stays as it is.
    if (!pin) return false;
    await send({ type: 'set_mode', mode: 'Design', pin });
    return true;
  }
}
