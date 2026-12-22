// Which fixture a click on the 3D view means. From afar a body is a few pixels
// high, so a click that just misses it still selects the closest one.

import type { InstancedMesh, Raycaster } from 'three';

/** How far from a body a click still selects it (CSS pixels). */
export const PICK_RADIUS_PX = 12;
/** Distance between the points tried around a click: less than any body worth clicking. */
const STEP_PX = 2;

/** The points tried around a click, from the closest; the click itself is not one of them. */
const AROUND: readonly (readonly [number, number, number])[] = (() => {
  const out: [number, number, number][] = [];
  for (let x = -PICK_RADIUS_PX; x <= PICK_RADIUS_PX; x += STEP_PX) {
    for (let y = -PICK_RADIUS_PX; y <= PICK_RADIUS_PX; y += STEP_PX) {
      const d = Math.hypot(x, y);
      if (d > 0 && d <= PICK_RADIUS_PX) out.push([x, y, d]);
    }
  }
  return out.sort((a, b) => a[2] - b[2]);
})();

/**
 * The exact point first, then (if `near`) the points around it, from the closest.
 * `cast` gives the fixture seen at an offset from the click (pixels), if any.
 */
export function pickNear(cast: (dx: number, dy: number) => number | undefined, near = true): number | undefined {
  const exact = cast(0, 0);
  if (exact !== undefined || !near) return exact;
  for (const [dx, dy] of AROUND) {
    const hit = cast(dx, dy);
    if (hit !== undefined) return hit;
  }
  return undefined;
}

/** The meshes of the fixtures, one instance per head. */
export interface PickParts {
  /** On every fixture (a clamp that is not there is collapsed to nothing). */
  fixed: readonly (InstancedMesh | null)[];
  /** Yokes and heads: only where `moving` says so. */
  turning: readonly (InstancedMesh | null)[];
}

/**
 * For one click: gives the fixture the ray hits first, on any of its parts.
 * three.js keeps the bounds it computed at the first raycast, but yokes and
 * heads move with the DMX: they are computed again for every click.
 */
export function fixturePicker(ray: Raycaster, parts: PickParts, scene: { fixtures: readonly number[]; moving: readonly boolean[] }): () => number | undefined {
  const there = (m: InstancedMesh | null): m is InstancedMesh => m !== null;
  const turning = parts.turning.filter(there);
  const all = [...parts.fixed.filter(there), ...turning];
  for (const m of all) m.boundingSphere = null;
  return () => {
    const hit = ray
      .intersectObjects(all, false)
      .find((h) => h.instanceId !== undefined && (scene.moving[h.instanceId] || !turning.includes(h.object as InstancedMesh)));
    return hit?.instanceId === undefined ? undefined : scene.fixtures[hit.instanceId];
  };
}
