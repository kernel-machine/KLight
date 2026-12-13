// Controls dragged by hand send what they set while they move, not on release.

/**
 * Returns a function that keeps, for each key, only the last task given
 * before the next frame, and runs it then: a slider moved fast sends one
 * command per frame instead of one per input event. `nextFrame` is
 * `requestAnimationFrame` in the page.
 */
export function latestPerFrame(nextFrame: (run: () => void) => unknown): (key: string, task: () => unknown) => void {
  const pending = new Map<string, () => unknown>();
  let scheduled = false;
  return (key, task) => {
    pending.set(key, task);
    if (scheduled) return;
    scheduled = true;
    nextFrame(() => {
      scheduled = false;
      const tasks = [...pending.values()];
      pending.clear();
      for (const t of tasks) t();
    });
  };
}
