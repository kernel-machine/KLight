// The stage panel's numbers. The core decides how a head looks and where its
// beam goes (crates/klight-fixtures); this file only reads the flat buffer it
// returns and does the plan <-> canvas arithmetic of drawing it.

import { StageDecoder, type StageHeadInfo } from './core';

/** The 3×3 rotations (by rows, stage axes) of the yoke and of the head of a moving head. */
const ROT_FIELDS = ['yoke_0', 'yoke_1', 'yoke_2', 'yoke_3', 'yoke_4', 'yoke_5', 'yoke_6', 'yoke_7', 'yoke_8', 'head_0', 'head_1', 'head_2', 'head_3', 'head_4', 'head_5', 'head_6', 'head_7', 'head_8'] as const;
/** Order of the floats per head: must equal `LOOK_FIELDS` in the core
 *  (checked against the real wasm module in `stage.test.ts`). */
export const LOOK_FIELDS = ['r', 'g', 'b', 'intensity', 'pan', 'tilt', 'beam', 'strobe_hz', 'flags', 'beam_dir', 'beam_reach', 'beam_half', 'beam_elevation', 'pool_dx', 'pool_dy', 'pool_along', 'pool_across', 'origin_x', 'origin_y', 'origin_z', 'dir_x', 'dir_y', 'dir_z', 'cone_half', ...ROT_FIELDS] as const;
export const FLAG_SHUTTER_OPEN = 1;
export const FLAG_HAS_COLOR = 2;
export const FLAG_HAS_BEAM = 4;
export const FLAG_HAS_POOL = 8;
/** The beam in space (`origin_*`, `dir_*`, `cone_half`) is valid; mirrors `FLAG_HAS_SPACE_BEAM` in the core. */
export const FLAG_HAS_SPACE_BEAM = 16;

export interface BeamLook {
  /** Where the light leaves the head, and where it points (a unit vector), in metres. */
  origin: [number, number, number];
  direction: [number, number, number];
  /** Degrees clockwise from "towards the audience" (down on the plan). */
  dir: number;
  /** How much of the beam is seen from above, 0..1 (1 lying level). */
  reach: number;
  half: number;
  elevation: number;
  /** Where the beam lights the floor, or null when it does not. */
  pool: PoolLook | null;
}

/** An ellipse of light on the floor, longer along the beam. */
export interface PoolLook {
  /** Center in metres from the point under the head. */
  dx: number;
  dy: number;
  /** Half axes in metres: along the beam on the plan, and across it. */
  along: number;
  across: number;
}

export interface HeadLook {
  r: number;
  g: number;
  b: number;
  /** 0..1, 0 also when the shutter is closed. */
  intensity: number;
  pan: number | null;
  tilt: number | null;
  /** Hz, 0 when the head does not strobe. */
  strobeHz: number;
  shutterOpen: boolean;
  hasColor: boolean;
  beam: BeamLook | null;
}

const N = LOOK_FIELDS.length;

function nan(v: number | undefined): number | null {
  return v === undefined || Number.isNaN(v) ? null : v;
}

/** Reads head `i` of the flat buffer. */
export function readLook(buf: Float32Array, i: number): HeadLook | null {
  const o = i * N;
  if (i < 0 || o + N > buf.length) return null;
  const f = (k: number) => buf[o + k] ?? 0;
  const flags = f(8);
  return {
    r: f(0),
    g: f(1),
    b: f(2),
    intensity: f(3),
    pan: nan(buf[o + 4]),
    tilt: nan(buf[o + 5]),
    strobeHz: f(7),
    shutterOpen: (flags & FLAG_SHUTTER_OPEN) !== 0,
    hasColor: (flags & FLAG_HAS_COLOR) !== 0,
    beam:
      (flags & FLAG_HAS_BEAM) !== 0
        ? { origin: [f(17), f(18), f(19)], direction: [f(20), f(21), f(22)], dir: f(9), reach: f(10), half: f(11), elevation: f(12), pool: (flags & FLAG_HAS_POOL) !== 0 ? { dx: f(13), dy: f(14), along: f(15), across: f(16) } : null }
        : null,
  };
}

/** Fixed in the plan until the show changes: the heads, their universes. */
export interface StageModel {
  decoder: StageDecoder;
  heads: StageHeadInfo[];
  universes: number[];
}

// ---- plan <-> canvas ---------------------------------------------------------

export interface Viewport {
  /** Pixels per metre. */
  scale: number;
  /** Canvas position of plan (0, 0), in pixels. */
  ox: number;
  oy: number;
}

/** The plan centred in a canvas of `w` x `h` pixels with `pad` pixels around it. */
export function fitPlan(w: number, h: number, widthM: number, depthM: number, pad = 24): Viewport {
  const sw = Math.max(1, w - 2 * pad);
  const sh = Math.max(1, h - 2 * pad);
  const scale = Math.max(0.01, Math.min(sw / Math.max(widthM, 0.01), sh / Math.max(depthM, 0.01)));
  return { scale, ox: (w - widthM * scale) / 2, oy: (h - depthM * scale) / 2 };
}

export const toCanvas = (v: Viewport, x: number, y: number): [number, number] => [v.ox + x * v.scale, v.oy + y * v.scale];
export const toPlan = (v: Viewport, px: number, py: number): [number, number] => [(px - v.ox) / v.scale, (py - v.oy) / v.scale];

/** Index of the head under a canvas point (the nearest within `radiusPx`), or -1. */
export function hitHead(v: Viewport, heads: Array<Pick<StageHeadInfo, 'x_m' | 'y_m'>>, px: number, py: number, radiusPx = 14): number {
  let best = -1;
  let bestD = radiusPx * radiusPx;
  heads.forEach((h, i) => {
    const [cx, cy] = toCanvas(v, h.x_m, h.y_m);
    const d = (cx - px) ** 2 + (cy - py) ** 2;
    if (d <= bestD) {
      bestD = d;
      best = i;
    }
  });
  return best;
}

/** End point on the plan, in plan metres, of a beam drawn `lengthM` long when level. */
export function beamEnd(h: Pick<StageHeadInfo, 'x_m' | 'y_m'>, beam: BeamLook, lengthM: number): [number, number] {
  const a = (beam.dir * Math.PI) / 180;
  const len = beam.reach * lengthM;
  // 0 degrees points towards the audience (down on the plan, +y); clockwise.
  return [h.x_m - Math.sin(a) * len, h.y_m + Math.cos(a) * len];
}

// ---- strobe ------------------------------------------------------------------

/** Whether a strobing head is lit at `nowMs`: at its real rate, half on, half off. */
export function strobeOn(hz: number, nowMs: number): boolean {
  if (!(hz > 0)) return true;
  return (nowMs / 1000) * hz % 1 < 0.5;
}
