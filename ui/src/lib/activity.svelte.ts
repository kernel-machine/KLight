import type { InputInfo, InputMessage } from './protocol';
import { grownDevices, justMoved } from './inputs';

const LAMP_MS = 600;
const MOVED_MS = 800;

/**
 * Activity lamps of the controllers: a device is lit for a moment whenever its
 * message counter grows between two status updates. Call it while a component
 * is being created; `any` and `lit(name)` are reactive.
 */
export function useActivity(inputs: () => InputInfo[]) {
  let lit = $state<string[]>([]);
  let moved = $state<{ device: string; message: InputMessage } | null>(null);
  let movedTimer: ReturnType<typeof setTimeout> | undefined;
  let last = new Map<string, number>();
  const timers = new Map<string, ReturnType<typeof setTimeout>>();
  $effect(() => {
    const list = inputs();
    const grown = grownDevices(last, list);
    const heard = justMoved(last, list);
    last = new Map(list.map((i) => [i.name, i.events]));
    if (heard) {
      moved = heard;
      clearTimeout(movedTimer);
      movedTimer = setTimeout(() => (moved = null), MOVED_MS);
    }
    for (const name of grown) {
      clearTimeout(timers.get(name));
      if (!lit.includes(name)) lit = [...lit, name];
      timers.set(
        name,
        setTimeout(() => (lit = lit.filter((n) => n !== name)), LAMP_MS),
      );
    }
  });
  // Only on teardown: re-running on every status update would cancel the
  // pending "lamp off" and leave the lamp on.
  $effect(() => () => {
    timers.forEach((t) => clearTimeout(t));
    clearTimeout(movedTimer);
  });
  return {
    /** The control just moved (for a moment), mapped or not. */
    get moved() {
      return moved;
    },
    get any() {
      return lit.length > 0;
    },
    lit: (name: string) => lit.includes(name),
  };
}
