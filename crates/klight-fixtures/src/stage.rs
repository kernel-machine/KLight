//! The stage decoder (SPEC §7.8): the DMX frames of the universes → the look
//! of every placed head, in one flat buffer.
//!
//! It is built once per show and then fed with frames. It is not in the tick
//! loop, but the browser runs it at the rate of the frames, so frames and
//! looks live in buffers made at build time and a frame costs no allocation
//! (but the name of a gobo, when one is selected).

use std::sync::Arc;

use klight_model::patch::ColorCalibration;
use klight_model::{
    FixtureDefinition, FixtureId, FixtureKind, Mount, Orientation, Show, UniverseId,
};

use crate::beam::{beam_in_space, beam_of_lit_head, solve_pan_tilt, Beam};
use crate::convert::Converter;
use crate::decode::{decode_head, HeadLook};
use crate::pose::{fixture_pose, head_frames, lens_offset, model_scale, Pose, HEAD_PIVOT_M};
use crate::profile::FixtureProfile;

const FRAME: usize = 512;

/// Names of the floats of one head in [`StageDecoder::write_looks`], in order.
/// `yoke_*` and `head_*` are the 3×3 rotations (by rows, stage axes) of the
/// turning parts of a moving head (see [`crate::head_frames`]); 0 for a head
/// that cannot move.
/// The TS reader (`ui/src/lib/stage.ts`) is tested against this list.
pub const LOOK_FIELDS: [&str; 42] = [
    "r",
    "g",
    "b",
    "intensity",
    "pan",
    "tilt",
    "beam",
    "strobe_hz",
    "flags",
    "beam_dir",
    "beam_reach",
    "beam_half",
    "beam_elevation",
    "pool_dx",
    "pool_dy",
    "pool_along",
    "pool_across",
    "origin_x",
    "origin_y",
    "origin_z",
    "dir_x",
    "dir_y",
    "dir_z",
    "cone_half",
    "yoke_0",
    "yoke_1",
    "yoke_2",
    "yoke_3",
    "yoke_4",
    "yoke_5",
    "yoke_6",
    "yoke_7",
    "yoke_8",
    "head_0",
    "head_1",
    "head_2",
    "head_3",
    "head_4",
    "head_5",
    "head_6",
    "head_7",
    "head_8",
];
/// `flags`: the shutter is open.
pub const FLAG_SHUTTER_OPEN: u32 = 1;
/// `flags`: the head tells its color (`r`, `g`, `b`; otherwise they are 1).
pub const FLAG_HAS_COLOR: u32 = 2;
/// `flags`: the beam fields (`beam_*`) are valid.
pub const FLAG_HAS_BEAM: u32 = 4;
/// `flags`: the beam lights the floor and the `pool_*` fields are valid.
/// `pool_dx`, `pool_dy` are from the cell as the plan draws it
/// ([`crate::Pose::cell_offset_on_plan`]).
pub const FLAG_HAS_POOL: u32 = 8;
/// `flags`: the beam in space (`origin_*`, `dir_*`, `cone_half`) is valid: any
/// lit head has one, a fixed head included (the plan's `beam_*` have none).
pub const FLAG_HAS_SPACE_BEAM: u32 = 16;

/// What does not change for a head while the show does not change.
#[derive(Debug, Clone, PartialEq)]
pub struct StageHead {
    pub fixture: FixtureId,
    pub name: String,
    pub kind: FixtureKind,
    pub head: u16,
    /// Heads of the fixture (a pixel bar has many).
    pub heads: u16,
    pub universe: UniverseId,
    pub x_m: f32,
    pub y_m: f32,
    pub height_m: f32,
    pub rotation_deg: f32,
    pub mount: Mount,
    pub pitch_deg: f32,
    pub roll_deg: f32,
    /// Where the head is and how it is turned (SPEC §7.8).
    pub pose: Pose,
    /// The head has a pan or a tilt channel with a range: the 3D view draws
    /// a yoke and a head that turn.
    pub moving: bool,
    /// How much the 3D model of a moving head is scaled (from the size of its body).
    pub model_scale: f32,
    /// Where this head sits from the mounting point of its fixture, in stage
    /// axes: the cells of a multi-head fixture are spread along its width,
    /// centred on the mounting point. Zero for a single head.
    /// See [`Pose::cell_offset`]; the plan lays the row flat
    /// ([`Pose::cell_offset_on_plan`]).
    pub cell_offset_m: [f32; 3],
}

struct Entry {
    def: Arc<FixtureDefinition>,
    profile: Arc<FixtureProfile>,
    orientation: Orientation,
    calibration: Option<ColorCalibration>,
    /// Index into `frames`, and the offset of the fixture address.
    frame: usize,
    offset: usize,
}

pub struct StageDecoder {
    heads: Vec<StageHead>,
    entries: Vec<Entry>,
    placements: Vec<klight_model::StagePlacement>,
    universes: Vec<UniverseId>,
    frames: Vec<Vec<u8>>,
    looks: Vec<HeadLook>,
    beams: Vec<Option<Beam>>,
    space_beams: Vec<Option<Beam>>,
}

impl StageDecoder {
    /// One entry per head of every placed fixture whose definition and mode
    /// exist (the others are not drawn). Frames start dark.
    pub fn build(show: &Show) -> Self {
        let mut d = Self {
            heads: Vec::new(),
            entries: Vec::new(),
            placements: Vec::new(),
            universes: Vec::new(),
            frames: Vec::new(),
            looks: Vec::new(),
            beams: Vec::new(),
            space_beams: Vec::new(),
        };
        let mut shared: Vec<(
            klight_model::DefinitionKey,
            String,
            Arc<FixtureDefinition>,
            Arc<FixtureProfile>,
        )> = Vec::new();
        for p in &show.stage.fixtures {
            let Some(f) = show.fixture(p.fixture) else {
                continue;
            };
            let Some((def, mode)) = show.definition_and_mode(f) else {
                continue;
            };
            let found = shared
                .iter()
                .find(|(k, m, _, _)| *k == f.definition && *m == f.mode)
                .map(|(_, _, d, pr)| (d.clone(), pr.clone()));
            let (def, profile) = found.unwrap_or_else(|| {
                let pair = (
                    Arc::new(def.clone()),
                    Arc::new(FixtureProfile::build(def, mode)),
                );
                shared.push((
                    f.definition.clone(),
                    f.mode.clone(),
                    pair.0.clone(),
                    pair.1.clone(),
                ));
                pair
            });
            let frame = match d.universes.iter().position(|u| *u == f.universe) {
                Some(i) => i,
                None => {
                    d.universes.push(f.universe);
                    d.frames.push(vec![0; FRAME]);
                    d.universes.len().saturating_sub(1)
                }
            };
            let heads = profile.head_count().max(1);
            let pose = fixture_pose(p, Some(&profile.physical));
            for head in 0..heads {
                d.heads.push(StageHead {
                    fixture: f.id,
                    name: f.name.clone(),
                    kind: def.kind,
                    head,
                    heads,
                    universe: f.universe,
                    x_m: p.x_m,
                    y_m: p.y_m,
                    height_m: p.height_m,
                    rotation_deg: p.rotation_deg,
                    mount: p.mount,
                    pitch_deg: p.pitch_deg,
                    roll_deg: p.roll_deg,
                    pose,
                    moving: profile.physical.pan_max_deg > 0.0
                        || profile.physical.tilt_max_deg > 0.0,
                    model_scale: model_scale(pose.body_m[2]),
                    cell_offset_m: pose.cell_offset(head, heads),
                });
                d.entries.push(Entry {
                    def: def.clone(),
                    profile: profile.clone(),
                    orientation: f.orientation,
                    calibration: f.calibration,
                    frame,
                    offset: usize::from(f.address.saturating_sub(1)),
                });
                d.placements.push(*p);
            }
        }
        d.looks = vec![HeadLook::default(); d.heads.len()];
        d.beams = vec![None; d.heads.len()];
        d.space_beams = vec![None; d.heads.len()];
        d.decode();
        d
    }

    pub fn heads(&self) -> &[StageHead] {
        &self.heads
    }

    /// The universes to subscribe to.
    pub fn universes(&self) -> &[UniverseId] {
        &self.universes
    }

    /// Stores the frame of a universe (ignored if no placed head is in it).
    /// Missing bytes read as 0, bytes past 512 are dropped.
    pub fn set_frame(&mut self, universe: UniverseId, data: &[u8]) {
        let Some(i) = self.universes.iter().position(|u| *u == universe) else {
            return;
        };
        if let Some(frame) = self.frames.get_mut(i) {
            for (n, b) in frame.iter_mut().enumerate() {
                *b = data.get(n).copied().unwrap_or(0);
            }
        }
    }

    /// Decodes every head from the frames stored.
    pub fn decode(&mut self) {
        for (i, e) in self.entries.iter().enumerate() {
            let bytes = self
                .frames
                .get(e.frame)
                .and_then(|f| f.get(e.offset..))
                .unwrap_or(&[]);
            let conv = Converter {
                def: &e.def,
                profile: &e.profile,
                orientation: e.orientation,
                calibration: e.calibration.as_ref(),
            };
            let head = self.heads.get(i).map_or(0, |h| h.head);
            let look = decode_head(&conv, head, bytes);
            let beam = self.placements.get(i).and_then(|p| beam_in_space(p, &look));
            let space = self
                .placements
                .get(i)
                .and_then(|p| beam_of_lit_head(p, &look));
            if let Some(slot) = self.looks.get_mut(i) {
                *slot = look;
            }
            if let Some(slot) = self.beams.get_mut(i) {
                *slot = beam;
            }
            if let Some(slot) = self.space_beams.get_mut(i) {
                *slot = space;
            }
        }
    }

    /// Pan and tilt, in degrees from the center, that make head `head` (an
    /// index of [`heads`](Self::heads)) point at `target` (`[x, y, z]` in
    /// metres), the way from where it is now being the shortest. `None` when
    /// the head cannot be aimed there, or cannot move at all (SPEC §17 *3D pointing*).
    pub fn aim(&self, head: usize, target: [f32; 3]) -> Option<(f32, f32)> {
        let placement = self.placements.get(head)?;
        let physical = &self.entries.get(head)?.profile.physical;
        let look = self.looks.get(head)?;
        let h = self.heads.get(head)?;
        // A head that cannot move (no pan, no tilt) cannot be aimed.
        if !h.moving {
            return None;
        }
        // Aimed from where its beam turns (the tilt axis of its cell), so the
        // beam drawn from the lens goes through the target.
        let pan_axis = |r: usize| {
            h.pose
                .rotation
                .get(r)
                .and_then(|row| row.get(2))
                .copied()
                .unwrap_or(0.0)
        };
        let pivot = [0, 1, 2].map(|r| {
            h.cell_offset_m.get(r).copied().unwrap_or(0.0)
                + pan_axis(r) * HEAD_PIVOT_M * h.model_scale
        });
        solve_pan_tilt(
            placement,
            pivot,
            physical.pan_max_deg,
            physical.tilt_max_deg,
            target,
            (look.pan_deg.unwrap_or(0.0), look.tilt_deg.unwrap_or(0.0)),
        )
    }

    pub fn looks(&self) -> &[HeadLook] {
        &self.looks
    }

    pub fn beams(&self) -> &[Option<Beam>] {
        &self.beams
    }

    /// Writes `LOOK_FIELDS.len()` floats per head into `out` (cleared first),
    /// in the order of [`heads`](Self::heads). Fields that are absent are NaN
    /// (`pan`, `tilt`, `beam`) or 0 (`strobe_hz`).
    pub fn write_looks(&self, out: &mut Vec<f32>) {
        out.clear();
        for (i, ((look, beam), space)) in self
            .looks
            .iter()
            .zip(&self.beams)
            .zip(&self.space_beams)
            .enumerate()
        {
            let cell = self.heads.get(i).map_or([0.0; 3], |h| h.cell_offset_m);
            let c = look.color;
            let mut flags = 0;
            if look.shutter_open {
                flags |= FLAG_SHUTTER_OPEN;
            }
            if c.is_some() {
                flags |= FLAG_HAS_COLOR;
            }
            if beam.is_some() {
                flags |= FLAG_HAS_BEAM;
            }
            // The panel is a top view: it gets the beam seen from above.
            let b = beam.map(|b| b.on_plan());
            let (dir, reach, half, elevation) = b.map_or((0.0, 0.0, 0.0, 0.0), |b| {
                (b.dir_deg, b.reach, b.half_angle_deg, b.elevation_deg)
            });
            let pool = b.and_then(|b| b.pool);
            if pool.is_some() {
                flags |= FLAG_HAS_POOL;
            }
            // The plan draws the cell laid flat, away from where it is in
            // space: the pool is given from the drawn cell, so it still
            // lands where the cell in space lights the floor.
            let shift = self.heads.get(i).map_or([0.0; 2], |h| {
                let [px, py] = h.pose.cell_offset_on_plan(h.head, h.heads);
                [cell[0] - px, cell[1] - py]
            });
            let (pool_dx, pool_dy, along, across) = pool.map_or((0.0, 0.0, 0.0, 0.0), |p| {
                let [x, y] = p.offset_m;
                (x + shift[0], y + shift[1], p.along_m, p.across_m)
            });
            // The 3D view takes the beam as it is in space.
            if space.is_some() {
                flags |= FLAG_HAS_SPACE_BEAM;
            }
            // The turning parts of a moving head, and its lens: the beam
            // leaves from the cell, not from the mounting point, and a moving
            // head's from its lens.
            let mut frames = [0.0_f32; 18];
            let mut lens = [0.0_f32; 3];
            if let Some(h) = self.heads.get(i).filter(|h| h.moving) {
                let (yoke, head) = head_frames(
                    &h.pose,
                    look.pan_deg.unwrap_or(0.0),
                    look.tilt_deg.unwrap_or(0.0),
                );
                for (slot, v) in frames
                    .iter_mut()
                    .zip(yoke.iter().chain(head.iter()).flatten())
                {
                    *slot = *v;
                }
                lens = lens_offset(&yoke, &head, h.model_scale);
            }
            let ([ox, oy, oz], [dx, dy, dz], cone) = space.map_or(([0.0; 3], [0.0; 3], 0.0), |b| {
                let [cx, cy, cz] = cell;
                let [x, y, z] = b.origin;
                let [lx, ly, lz] = lens;
                (
                    [x + cx + lx, y + cy + ly, z + cz + lz],
                    b.direction,
                    b.half_angle_deg,
                )
            });
            out.extend_from_slice(&[
                c.map_or(1.0, |c| c.r),
                c.map_or(1.0, |c| c.g),
                c.map_or(1.0, |c| c.b),
                look.intensity,
                look.pan_deg.unwrap_or(f32::NAN),
                look.tilt_deg.unwrap_or(f32::NAN),
                look.beam_deg.unwrap_or(f32::NAN),
                look.strobe_hz.unwrap_or(0.0),
                flags as f32,
                dir,
                reach,
                half,
                elevation,
                pool_dx,
                pool_dy,
                along,
                across,
                ox,
                oy,
                oz,
                dx,
                dy,
                dz,
                cone,
            ]);
            out.extend_from_slice(&frames);
        }
    }
}

#[cfg(test)]
mod cell_tests {
    use super::*;
    use crate::pose::CELL_SPACING_M;
    use crate::Mat3;

    fn pose(rotation: Mat3) -> Pose {
        Pose {
            position: [1.0, 2.0, 3.0],
            rotation,
            body_m: [0.0; 3],
        }
    }

    #[test]
    fn a_single_head_has_no_offset() {
        let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        assert_eq!(pose(id).cell_offset(0, 1), [0.0; 3]);
    }

    #[test]
    fn cells_are_spread_along_the_width_and_centred() {
        let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let first = pose(id).cell_offset(0, 4);
        let last = pose(id).cell_offset(3, 4);
        assert!((first[0] + 1.5 * CELL_SPACING_M).abs() < 1e-6);
        assert!((last[0] - 1.5 * CELL_SPACING_M).abs() < 1e-6);
        assert_eq!([first[1], first[2]], [0.0, 0.0]);
    }

    #[test]
    fn the_spread_follows_the_turn_of_the_fixture() {
        // A quarter turn about the vertical: the width axis points along +y.
        let quarter = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        let o = pose(quarter).cell_offset(1, 2);
        assert!(o[0].abs() < 1e-6 && (o[1] - 0.5 * CELL_SPACING_M).abs() < 1e-6);
        // The plan shows the same cell, seen from above.
        assert_eq!(pose(quarter).cell_offset_on_plan(1, 2), [o[0], o[1]]);
    }

    #[test]
    fn the_cells_of_a_fixture_not_level_are_apart_on_the_plan() {
        // Hung on its side, as a bar on a pole: from above its cells are all
        // in the same place. Also turned and tilted ones, and both ways up.
        for mount in [Mount::Hung, Mount::Standing] {
            for (yaw, pitch, roll) in [
                (105.0, 0.0, -90.0),
                (90.0, 180.0, -90.0),
                (270.0, 0.0, 90.0),
                (30.0, 0.0, 60.0),
                (0.0, 0.0, 88.0),
            ] {
                let p = klight_model::StagePlacement {
                    fixture: FixtureId(1),
                    x_m: 2.0,
                    y_m: 6.0,
                    height_m: 3.0,
                    rotation_deg: yaw,
                    mount,
                    pitch_deg: pitch,
                    roll_deg: roll,
                };
                let pose = fixture_pose(&p, None);
                let cells: Vec<[f32; 2]> = (0..8).map(|h| pose.cell_offset_on_plan(h, 8)).collect();
                for w in cells.windows(2) {
                    let d = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                    assert!((d - CELL_SPACING_M).abs() < 1e-4, "{p:?}: {cells:?}");
                }
                // Upright: the highest cell is at the top of the plan.
                if roll.abs() == 90.0 {
                    let up = pose.cell_offset(7, 8)[2] > 0.0;
                    assert_eq!(cells[7][1] < cells[0][1], up, "{p:?}");
                    assert!(cells[7][0].abs() < 1e-6);
                }
            }
        }
    }
}
