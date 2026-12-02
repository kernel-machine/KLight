// The 3D view is a client choice, never show data: it can be turned off or
// reduced on a device that cannot afford it. It lives in localStorage.

import { pref, setPref } from '../app.svelte';

export type Quality = 'off' | 'low' | 'high';

/** Rendering budget per quality: frames per second drawn, DMX frames per second asked of the engine, and the pixel ratio. */
export const BUDGET: Record<Exclude<Quality, 'off'>, { fps: number; dmxHz: number; pixelRatio: number }> = {
  low: { fps: 15, dmxHz: 15, pixelRatio: 1 },
  high: { fps: 30, dmxHz: 30, pixelRatio: 2 },
};

/** A client that is not on the machine of the engine (a tablet, a phone, a second computer). */
export function isRemoteClient(): boolean {
  try {
    if ('__TAURI_INTERNALS__' in window) return false;
    return !['localhost', '127.0.0.1', '[::1]', '::1'].includes(location.hostname);
  } catch {
    return false;
  }
}

/** Off by default on remote clients, `high` otherwise. */
export const defaultQuality = (remote: boolean): Quality => (remote ? 'off' : 'high');

export function loadQuality(): Quality {
  const v = pref<string>('stage3d.quality', defaultQuality(isRemoteClient()));
  return v === 'off' || v === 'low' || v === 'high' ? v : defaultQuality(isRemoteClient());
}

export const saveQuality = (q: Quality) => setPref('stage3d.quality', q);
