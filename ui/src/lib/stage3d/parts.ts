// The simple models of the 3D view (SPEC §7.8): primitives merged into one
// geometry per part, so a show of any size costs one draw call per part.
//
// All of them are built in the frame of a fixture as the core gives it, with
// three.js axes: X is the width, Y the beam axis at tilt 0 (it points away
// from the mounting point, down for a hung head), Z the depth. What shows how
// a head is mounted: the clamp on the truss side (a hung head only), the flat
// base next to it, the yoke arms and the head with its light lens at the
// other end.

import type * as THREE_NS from 'three';

type Three = typeof THREE_NS;
type Merge = (geometries: THREE_NS.BufferGeometry[]) => THREE_NS.BufferGeometry | null;

/** Where the head turns about its tilt axis, along the beam axis from the mounting point (metres). */
export const PIVOT_M = 0.24;
/** The base block of a moving head: width, height along the beam axis, depth. */
export const BASE_M: readonly [number, number, number] = [0.34, 0.08, 0.34];
/** The height of a moving head the models are drawn for; a bigger body scales them up. */
export const MODEL_HEIGHT_M = 0.45;

/** The scale of the models for a body `height_m` high (0: not known). */
export function modelScale(heightM: number): number {
  return heightM > 0 && Number.isFinite(heightM) ? Math.min(2.5, Math.max(0.6, heightM / MODEL_HEIGHT_M)) : 1;
}

function colored(T: Three, g: THREE_NS.BufferGeometry, shade: number, tint: [number, number, number] = [1, 1, 1]) {
  const n = g.getAttribute('position').count;
  const c = new Float32Array(n * 3);
  for (let i = 0; i < n; i++) c.set([shade * tint[0], shade * tint[1], shade * tint[2]], i * 3);
  g.setAttribute('color', new T.BufferAttribute(c, 3));
  return g;
}

function merged(merge: Merge, list: THREE_NS.BufferGeometry[]): THREE_NS.BufferGeometry {
  // Parts with and without an index cannot be merged: make all of them plain.
  const plain = list.map((g) => (g.index ? g.toNonIndexed() : g));
  const out = merge(plain);
  for (const g of list) g.dispose();
  return out ?? new (list[0]!.constructor as new () => THREE_NS.BufferGeometry)();
}

/** The block a head hangs from or stands on: flat, at the mounting point. White: it takes the colour of the material. */
export function baseGeometry(T: Three): THREE_NS.BufferGeometry {
  return colored(T, new T.BoxGeometry(1, 1, 1), 0.62);
}

/** The clamp of a hung fixture, on the side opposite to the beam: a stem and a pipe across it. */
export function clampGeometry(T: Three, merge: Merge): THREE_NS.BufferGeometry {
  const stem = colored(T, new T.BoxGeometry(0.06, 0.1, 0.06).translate(0, -0.05, 0), 0.8);
  const pipe = colored(T, new T.CylinderGeometry(0.028, 0.028, 0.34, 12).rotateZ(Math.PI / 2).translate(0, -0.125, 0), 0.95);
  const hook = colored(T, new T.BoxGeometry(0.1, 0.03, 0.09).translate(0, -0.1, 0), 0.8);
  return merged(merge, [stem, pipe, hook]);
}

/** The two arms of the yoke, from the base to the tilt axis. */
export function yokeGeometry(T: Three, merge: Merge): THREE_NS.BufferGeometry {
  const arm = (x: number) => colored(T, new T.BoxGeometry(0.035, PIVOT_M + 0.02, 0.1).translate(x, (PIVOT_M + 0.02) / 2 + 0.02, 0), 0.5);
  return merged(merge, [arm(-0.15), arm(0.15)]);
}

/** The head, centred on its tilt axis; the lens is the light end, along +Y: where the beam leaves. */
export function headGeometry(T: Three, merge: Merge): THREE_NS.BufferGeometry {
  const body = colored(T, new T.CylinderGeometry(0.11, 0.11, 0.3, 20).translate(0, 0.01, 0), 0.38);
  const back = colored(T, new T.CylinderGeometry(0.075, 0.09, 0.08, 16).translate(0, -0.18, 0), 0.28);
  const lens = colored(T, new T.CylinderGeometry(0.095, 0.095, 0.035, 20).translate(0, 0.17, 0), 1, [0.75, 0.95, 1]);
  const pins = colored(T, new T.CylinderGeometry(0.028, 0.028, 0.32, 10).rotateZ(Math.PI / 2), 0.7);
  return merged(merge, [body, back, lens, pins]);
}
