// Building the stage layout commands (SPEC §7.8). Everything here is pure: the
// panel turns one gesture (a drag, a "Place group") into ONE `place_fixtures`
// command, so it is one undo step. What a head looks like is not decided here.

import type { Command, FixtureGroup, GroupLayout, Show, StagePlacement } from './protocol';

export type PlaceFixtures = Extract<Command, { type: 'place_fixtures' }>;

/** Metres, without float noise (a placement is stored as typed, not as computed). */
export const round2 = (v: number): number => Math.round(v * 100) / 100;

export const snapTo = (v: number, step: number): number => (step > 0 ? Math.round(v / step) * step : v);

/** A drag of `dx`,`dy` metres moves the grabbed fixture to the grid when `step` > 0. */
export function snapDelta(anchor: { x: number; y: number }, dx: number, dy: number, step: number): [number, number] {
  return [snapTo(anchor.x + dx, step) - anchor.x, snapTo(anchor.y + dy, step) - anchor.y];
}

const command = (placements: StagePlacement[]): PlaceFixtures => ({ type: 'place_fixtures', placements });

/** The placements of `ids` moved by `dx`,`dy`; none when nothing would change. */
export function moveCommand(show: Show, ids: ReadonlySet<number>, dx: number, dy: number): PlaceFixtures | null {
  if (dx === 0 && dy === 0) return null;
  const moved = show.stage.fixtures
    .filter((p) => ids.has(p.fixture))
    .map((p) => ({ ...p, x_m: round2(p.x_m + dx), y_m: round2(p.y_m + dy) }));
  return moved.length ? command(moved) : null;
}

/** Changes the fields of the placements of `ids` (height, yaw, pitch, roll, mount). */
export function editCommand(show: Show, ids: ReadonlySet<number>, change: Partial<Pick<StagePlacement, 'height_m' | 'rotation_deg' | 'pitch_deg' | 'roll_deg' | 'mount'>>): PlaceFixtures | null {
  const edited = show.stage.fixtures.filter((p) => ids.has(p.fixture)).map((p) => ({ ...p, ...change }));
  return edited.length ? command(edited) : null;
}

/** Patched fixtures that are not on the plan yet, in patch order. */
export function unplacedFixtures(show: Show): Array<{ id: number; name: string }> {
  const placed = new Set(show.stage.fixtures.map((p) => p.fixture));
  return show.fixtures.filter((f) => !placed.has(f.id)).map((f) => ({ id: f.id, name: f.name }));
}

/** A placement for a fixture that is not on the plan, with the usual defaults. */
export const newPlacement = (fixture: number, x_m: number, y_m: number): StagePlacement => ({
  fixture,
  x_m: round2(x_m),
  y_m: round2(y_m),
  height_m: 5,
  rotation_deg: 0,
  pitch_deg: 0,
  roll_deg: 0,
  mount: 'Hung',
});

/**
 * The members of a group on the plan: its own grid (from the core) scaled by
 * `spacing` metres from `start`. A fixture with several heads in the group is
 * placed once, at its first head. Those already placed keep height, rotation
 * and mount.
 */
export function placeGroupCommand(show: Show, group: FixtureGroup, layout: GroupLayout, start: { x: number; y: number }, spacing: number): PlaceFixtures | null {
  const done = new Set<number>();
  const out: StagePlacement[] = [];
  group.members.forEach((m, i) => {
    const pos = layout.positions[i];
    if (!pos || done.has(m.fixture) || !show.fixtures.some((f) => f.id === m.fixture)) return;
    done.add(m.fixture);
    const x = start.x + pos.x * spacing;
    const y = start.y + pos.y * spacing;
    const old = show.stage.fixtures.find((p) => p.fixture === m.fixture);
    out.push(old ? { ...old, x_m: round2(x), y_m: round2(y) } : newPlacement(m.fixture, x, y));
  });
  return out.length ? command(out) : null;
}

/**
 * Puts fixtures in rows across the front of the plan, `spacing` metres apart,
 * starting a new row when the width is used up.
 */
export function placeRowCommand(ids: number[], plan: { w: number; d: number }, spacing = 1.5): PlaceFixtures | null {
  if (!ids.length) return null;
  const perRow = Math.max(1, Math.floor((plan.w - 1) / spacing) + 1);
  const out = ids.map((id, i) => {
    const col = i % perRow;
    const row = Math.floor(i / perRow);
    const used = Math.min(perRow, ids.length - row * perRow);
    const x0 = (plan.w - (used - 1) * spacing) / 2;
    return newPlacement(id, x0 + col * spacing, 1 + row * spacing);
  });
  return command(out);
}

export const unplaceCommand = (ids: ReadonlySet<number>): Command | null => (ids.size ? { type: 'unplace_fixtures', fixtures: [...ids] } : null);
