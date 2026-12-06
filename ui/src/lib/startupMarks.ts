// The page's start, step by step, for the desktop app's startup log
// (`startupMark` in ./desktop): a slow first start after the computer boots
// then shows which step took the time.

type Watched = { connection: string; show: unknown };

/**
 * Marks the first welcome from the engine, the first show, and the first
 * frame the browser draws after it (two animation frames: the one that
 * renders the show, then the one after it is on screen). Stops watching when
 * done. `nextFrame` is `requestAnimationFrame` in the page.
 */
export function trackStartup(
  subscribe: (f: (s: Watched) => void) => () => void,
  mark: (stage: string) => void,
  nextFrame: (f: () => void) => void,
): void {
  let connected = false;
  let gotShow = false;
  let stop: (() => void) | null = null;
  let done = false;
  stop = subscribe((s) => {
    if (!connected && s.connection === 'connected') {
      connected = true;
      mark('engine welcome');
    }
    if (!gotShow && s.show) {
      gotShow = true;
      mark('show received');
      nextFrame(() => nextFrame(() => mark('first frame with the show')));
      done = true;
      stop?.();
    }
  });
  // The show was already there when subscribing (the call above came back first).
  if (done) stop();
}
