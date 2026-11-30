import type { InputInfo } from './protocol';
import { grownDevices } from './inputs';

const LAMP_MS = 600;

/**
 * Activity lamps of the controllers: a device is lit for a moment whenever its
 * message counter grows between two status updates. Call it while a component
 * is being created; `any` and `lit(name)` are reactive.
 */
export function useActivity(inputs: () => InputInfo[]) {
  let lit = $state<string[]>([]);
  let last = new Map<string, number>();
  const timers = new Map<string, ReturnType<typeof setTimeout>>();
  $effect(() => {
    const list = inputs();
    const grown = grownDevices(last, list);
    last = new Map(list.map((i) => [i.name, i.events]));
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
  $effect(() => () => timers.forEach((t) => clearTimeout(t)));
  return {
    get any() {
      return lit.length > 0;
    },
    lit: (name: string) => lit.includes(name),
  };
}
