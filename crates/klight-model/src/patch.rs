//! Universes, patched fixtures, orientation and groups.

use serde::{Deserialize, Serialize};

use crate::ids::{AreaId, DefinitionKey, FixtureId, GroupId, UniverseId};

/// Number of channels in a DMX universe.
pub const UNIVERSE_SIZE: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum OutputKind {
    EnttecPro,
    /// Enttec DMX USB Pro Mk2: two DMX outputs on one USB device, one
    /// universe each (SPEC §9.1).
    EnttecProMk2,
    OpenDmx,
    /// Art-Net over UDP (SPEC §9.4).
    ArtNet,
    /// In-memory output (tests, simulation, dry runs).
    Fake,
}

/// Which physical interface drives a universe. Devices are matched by USB
/// serial number, not by port, so hot-plugging on another port works.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct OutputAssignment {
    pub kind: OutputKind,
    pub serial_number: Option<String>,
    /// Optional port path used only when no serial number is known.
    pub port_hint: Option<String>,
    /// Art-Net: IP address of the node. `None` broadcasts the universe.
    #[serde(default)]
    pub address: Option<String>,
    /// Art-Net: 15-bit port-address (net, sub-net, universe) the frames are
    /// sent to. `None` uses the id of the universe minus one.
    #[serde(default)]
    pub artnet_universe: Option<u16>,
    /// Open DMX: frames per second the computer sends. `None` is
    /// [`OPEN_DMX_DEFAULT_HZ`].
    #[serde(default)]
    pub refresh_hz: Option<u16>,
    /// Enttec DMX USB Pro Mk2: which of the two DMX outputs of the device
    /// (1 or 2). `None` is output 1.
    #[serde(default)]
    pub device_port: Option<u8>,
}

/// Highest `refresh_hz` an Open DMX output accepts: 513 slots at 44 us plus
/// break and MAB take ~22.8 ms, so 43 frames per second at most.
pub const OPEN_DMX_MAX_HZ: u16 = 43;
/// Rate of an Open DMX output that does not set one (QLC+ uses the same):
/// well below the most the format allows, so that a loaded computer still
/// has time to finish a frame before the break of the next.
pub const OPEN_DMX_DEFAULT_HZ: u16 = 30;

/// Period between Open DMX frames for a requested rate. `None` is
/// [`OPEN_DMX_DEFAULT_HZ`]; a rate outside `1..=OPEN_DMX_MAX_HZ` is refused,
/// never clamped.
pub fn open_dmx_period_us(refresh_hz: Option<u16>) -> Option<u64> {
    match refresh_hz.unwrap_or(OPEN_DMX_DEFAULT_HZ) {
        hz if (1..=OPEN_DMX_MAX_HZ).contains(&hz) => Some(1_000_000 / u64::from(hz)),
        _ => None,
    }
}

/// Parses a typed Open DMX refresh rate: blank is `Ok(None)` (the fastest),
/// a whole number in `1..=OPEN_DMX_MAX_HZ` is taken as it is, and anything
/// else (decimals, out of range, too large) is refused, never changed.
pub fn parse_refresh_hz(text: &str) -> Result<Option<u16>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse::<u16>()
        .ok()
        .filter(|hz| open_dmx_period_us(Some(*hz)).is_some())
        .map(Some)
        .ok_or_else(|| format!("not a refresh rate (1..={OPEN_DMX_MAX_HZ} Hz): {t}"))
}

impl OutputAssignment {
    /// The Mk2 output this assignment drives (1 or 2; `None` is 1).
    pub fn mk2_output(&self) -> u8 {
        self.device_port.unwrap_or(1)
    }

    /// Whether `other` drives the same physical Mk2 output: same device (by
    /// serial number, else by port hint) and same output number. Two
    /// universes on one output would alternate their frames on the wire.
    pub fn same_mk2_output(&self, other: &Self) -> bool {
        self.kind == OutputKind::EnttecProMk2
            && other.kind == OutputKind::EnttecProMk2
            && self.serial_number == other.serial_number
            && self.port_hint == other.port_hint
            && self.mk2_output() == other.mk2_output()
    }

    /// Checks the fields of the assignment the driver could never use.
    /// Refused, never clamped.
    pub fn check(&self) -> Result<(), String> {
        match self.kind {
            OutputKind::ArtNet => {
                crate::artnet::check_assignment(self.address.as_deref(), self.artnet_universe)
            }
            OutputKind::OpenDmx => {
                open_dmx_period_us(self.refresh_hz)
                    .map(|_| ())
                    .ok_or_else(|| {
                        format!(
                            "Open DMX refresh rate {:?} Hz is not in 1..={OPEN_DMX_MAX_HZ}",
                            self.refresh_hz
                        )
                    })
            }
            OutputKind::EnttecProMk2 if !matches!(self.mk2_output(), 1 | 2) => Err(format!(
                "Enttec Pro Mk2 output {} is not 1 or 2",
                self.mk2_output()
            )),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Universe {
    pub id: UniverseId,
    pub name: String,
    pub output: Option<OutputAssignment>,
}

/// Mounting orientation set at patch time. After it, "up", "left" and degrees
/// mean the same for every head.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Orientation {
    pub invert_pan: bool,
    pub invert_tilt: bool,
    pub swap_pan_tilt: bool,
    /// Hanging upside down: mirrors both pan and tilt.
    pub upside_down: bool,
}

impl Orientation {
    pub fn effective_invert_pan(&self) -> bool {
        self.invert_pan ^ self.upside_down
    }
    pub fn effective_invert_tilt(&self) -> bool {
        self.invert_tilt ^ self.upside_down
    }
}

/// Optional per-fixture color correction: a 3x3 matrix applied to the
/// desired linear RGB color (row-major).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ColorCalibration {
    pub matrix: [[f32; 3]; 3],
}

impl Default for ColorCalibration {
    fn default() -> Self {
        Self {
            matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PatchedFixture {
    pub id: FixtureId,
    pub name: String,
    pub definition: DefinitionKey,
    pub mode: String,
    pub universe: UniverseId,
    /// First DMX address, 1-based (1..=512).
    pub address: u16,
    #[serde(default)]
    pub orientation: Orientation,
    #[serde(default)]
    pub calibration: Option<ColorCalibration>,
    /// Where the lights may point: whatever plays, the pan and tilt are held
    /// inside (degrees, as in the scenes: after the orientation).
    #[serde(default)]
    pub position_limits: Option<PositionLimits>,
    /// Where each area of the room is for this fixture (at most one entry
    /// per area).
    #[serde(default)]
    pub areas: Vec<FixtureArea>,
}

/// A named place of the room: movement effects can be written on it and the
/// operator can move a focus inside it. The numbers live in the fixtures
/// ([`AreaCalibration`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct Area {
    pub id: AreaId,
    pub name: String,
}

/// Where an area is for one head, in degrees and in the frame of the scenes
/// (before the orientation, like [`PositionLimits`]): its center and how far
/// it reaches from there to each side. The halves are **signed**: x = -1 (the
/// Left edge) is `center_pan - half_pan`, so a head whose left of the room is
/// at a higher pan than its right has a negative `half_pan` and the area is
/// not mirrored. Same for tilt (Bottom is y = -1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AreaCalibration {
    pub center_pan: f32,
    pub center_tilt: f32,
    /// Half of the width and of the height, signed (see above).
    pub half_pan: f32,
    pub half_tilt: f32,
}

/// The calibration of one fixture for one area.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FixtureArea {
    pub area: AreaId,
    pub calibration: AreaCalibration,
}

/// An edge of an area, as the heads are aimed at it to calibrate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum AreaEdge {
    Left,
    Right,
    Bottom,
    Top,
}

/// Narrowest half width a calibration may have: two edges aimed at the same
/// place still make a valid area.
pub const MIN_AREA_HALF: f32 = 0.1;
/// Half width given to an axis when only one of its edges is known.
const DEFAULT_AREA_HALF: f32 = 10.0;

impl AreaCalibration {
    /// Numbers, with a half width that is not (nearly) zero in either sign.
    pub fn is_valid(&self) -> bool {
        [
            self.center_pan,
            self.center_tilt,
            self.half_pan,
            self.half_tilt,
        ]
        .iter()
        .all(|v| v.is_finite())
            && self.half_pan.abs() >= MIN_AREA_HALF
            && self.half_tilt.abs() >= MIN_AREA_HALF
    }

    /// The calibration with the whole width (`pan`) or height (tilt) set to
    /// `width` degrees, keeping the direction of the axis (the sign of its
    /// half). None when the width is not a number or is below the narrowest
    /// area.
    pub fn with_width(self, pan: bool, width: f32) -> Option<Self> {
        let half = width / 2.0;
        if !half.is_finite() || half < MIN_AREA_HALF {
            return None;
        }
        let mut c = self;
        let current = if pan {
            &mut c.half_pan
        } else {
            &mut c.half_tilt
        };
        *current = if *current < 0.0 { -half } else { half };
        Some(c)
    }

    /// Where the head points at `edge` of the area, in degrees: the inverse of
    /// [`Self::with_edge`] (Left and Bottom are x and y = -1).
    pub fn edge_value(&self, edge: AreaEdge) -> f32 {
        match edge {
            AreaEdge::Left => self.center_pan - self.half_pan,
            AreaEdge::Right => self.center_pan + self.half_pan,
            AreaEdge::Bottom => self.center_tilt - self.half_tilt,
            AreaEdge::Top => self.center_tilt + self.half_tilt,
        }
    }

    /// Whether exactly one axis runs backwards: a shape drawn on the area is
    /// then a mirror image of the same shape in degrees.
    pub fn is_mirrored(&self) -> bool {
        (self.half_pan < 0.0) != (self.half_tilt < 0.0)
    }

    /// The calibration once the head is aimed at `edge` and that is
    /// `value` degrees of pan (left, right) or tilt (bottom, top).
    /// `other_axis` is where the head is on the other axis, used while that
    /// axis has not been aimed at yet.
    ///
    /// The opposite edge stays where it was, so aiming at two opposite edges,
    /// in any order, sets the center between them and the signed half width to
    /// half the distance from the low edge (Left, Bottom) to the high one
    /// (Right, Top): it is negative when the head turns the other way. A
    /// calibration that starts with this edge puts the opposite one 20
    /// degrees on the positive side, and the axis not aimed at yet is a
    /// placeholder of 10 degrees on each side of `other_axis`.
    pub fn with_edge(
        previous: Option<Self>,
        edge: AreaEdge,
        value: f32,
        other_axis: Option<f32>,
    ) -> Self {
        let placeholder = other_axis.unwrap_or(0.0);
        let mut c = previous.unwrap_or(Self {
            center_pan: placeholder,
            center_tilt: placeholder,
            half_pan: DEFAULT_AREA_HALF,
            half_tilt: DEFAULT_AREA_HALF,
        });
        let (center, half, is_high) = match edge {
            AreaEdge::Left => (&mut c.center_pan, &mut c.half_pan, false),
            AreaEdge::Right => (&mut c.center_pan, &mut c.half_pan, true),
            AreaEdge::Bottom => (&mut c.center_tilt, &mut c.half_tilt, false),
            AreaEdge::Top => (&mut c.center_tilt, &mut c.half_tilt, true),
        };
        let (mut low, mut high) = (*center - *half, *center + *half);
        if previous.is_none() {
            // First edge of the area: the opposite one is 20 degrees away.
            if is_high {
                low = value - DEFAULT_AREA_HALF * 2.0;
            } else {
                high = value + DEFAULT_AREA_HALF * 2.0;
            }
        }
        if is_high {
            high = value;
        } else {
            low = value;
        }
        *center = (low + high) / 2.0;
        let h = (high - low) / 2.0;
        *half = if h.abs() >= MIN_AREA_HALF {
            h
        } else if h < 0.0 {
            -MIN_AREA_HALF
        } else {
            MIN_AREA_HALF
        };
        if previous.is_none() {
            // The axis that was not aimed at: where the head is, with the
            // default width.
            match edge {
                AreaEdge::Left | AreaEdge::Right => c.center_tilt = placeholder,
                AreaEdge::Bottom | AreaEdge::Top => c.center_pan = placeholder,
            }
        }
        c
    }
}

impl PatchedFixture {
    /// The calibration of this fixture for `area`.
    pub fn area(&self, area: AreaId) -> Option<&AreaCalibration> {
        self.areas
            .iter()
            .find(|a| a.area == area)
            .map(|a| &a.calibration)
    }
}

/// Minimum and maximum pan and tilt of a fixture, in degrees from the center
/// of its range, as scenes and effects give them (the orientation of the
/// fixture is applied after).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PositionLimits {
    pub pan_min: f32,
    pub pan_max: f32,
    pub tilt_min: f32,
    pub tilt_max: f32,
}

impl PositionLimits {
    /// Both bounds of each axis are numbers and the minimum is not above the
    /// maximum.
    pub fn is_valid(&self) -> bool {
        [self.pan_min, self.pan_max, self.tilt_min, self.tilt_max]
            .iter()
            .all(|v| v.is_finite())
            && self.pan_min <= self.pan_max
            && self.tilt_min <= self.tilt_max
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GridPos {
    pub x: u16,
    pub y: u16,
}

/// A head of a fixture inside a group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GroupMember {
    pub fixture: FixtureId,
    #[serde(default)]
    pub head: u16,
    #[serde(default)]
    pub grid: Option<GridPos>,
}

/// Position of every member of a group in its grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct GroupLayout {
    pub width: u16,
    pub height: u16,
    /// Same order as `FixtureGroup::members`.
    pub positions: Vec<GridPos>,
}

/// Ordered group of heads with an optional 2D grid (matrices, fans, effect phase).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FixtureGroup {
    pub id: GroupId,
    pub name: String,
    /// Members in group order.
    pub members: Vec<GroupMember>,
    #[serde(default)]
    pub grid_width: u16,
    #[serde(default)]
    pub grid_height: u16,
}

impl FixtureGroup {
    /// Grid used by matrix effects: the configured one, or a single row in
    /// group order when no grid is set (or a member has no position).
    pub fn layout(&self) -> GroupLayout {
        let n = u16::try_from(self.members.len()).unwrap_or(u16::MAX);
        let configured = self.grid_width > 0;
        let positions = self
            .members
            .iter()
            .enumerate()
            .map(|(i, m)| match (configured, m.grid) {
                (true, Some(p)) => p,
                _ => GridPos {
                    x: u16::try_from(i).unwrap_or(u16::MAX),
                    y: 0,
                },
            })
            .collect();
        if configured {
            GroupLayout {
                width: self.grid_width,
                height: self.grid_height.max(1),
                positions,
            }
        } else {
            GroupLayout {
                width: n.max(1),
                height: 1,
                positions,
            }
        }
    }
}

#[cfg(test)]
mod open_dmx_tests {
    use super::*;

    #[test]
    fn period_follows_the_rate() {
        assert_eq!(open_dmx_period_us(None), Some(33_333));
        assert_eq!(open_dmx_period_us(Some(43)), Some(23_255));
        assert_eq!(open_dmx_period_us(Some(30)), Some(33_333));
        assert_eq!(open_dmx_period_us(Some(1)), Some(1_000_000));
    }

    #[test]
    fn rate_out_of_range_is_refused() {
        assert_eq!(open_dmx_period_us(Some(0)), None);
        assert_eq!(open_dmx_period_us(Some(44)), None);
        assert_eq!(open_dmx_period_us(Some(u16::MAX)), None);
    }

    #[test]
    fn typed_rate_is_parsed_not_changed() {
        assert_eq!(parse_refresh_hz(""), Ok(None));
        assert_eq!(parse_refresh_hz(" 30 "), Ok(Some(30)));
        for bad in ["0", "44", "30.5", "-1", "70000", "abc"] {
            assert!(parse_refresh_hz(bad).is_err(), "{bad}");
        }
    }
}
