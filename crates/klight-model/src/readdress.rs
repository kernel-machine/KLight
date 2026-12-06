//! Moving fixtures to other addresses of their universe, as the patch grid
//! does by dragging. [`plan`] works out what a drop does (a move to free
//! channels, or a swap with the one fixture it lands on); the UI previews it
//! through `klight-wasm` and sends it as `Command::ReaddressFixtures`, which
//! the engine checks with [`check`] before applying.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ids::FixtureId;
use crate::patch::UNIVERSE_SIZE;
use crate::show::Show;
use crate::validate;

/// A fixture and the address (1-based) it goes to, in its own universe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct AddressMove {
    pub fixture: FixtureId,
    pub address: u16,
}

/// Why fixtures cannot go where they were dropped.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReaddressError {
    #[error("no fixture to move")]
    Empty,
    #[error("fixture {0} is not patched")]
    NotPatched(FixtureId),
    #[error("fixture {0} is moved twice")]
    Twice(FixtureId),
    #[error("the channels of {name} are not known: its definition or mode is missing")]
    UnknownFootprint { name: String },
    #[error("{name} needs {footprint} channels from {address}: a universe ends at 512")]
    OutOfRange {
        name: String,
        address: i32,
        footprint: u16,
    },
    #[error("{name} at {address} would overlap {others}")]
    Overlaps {
        name: String,
        address: u16,
        others: String,
    },
}

/// A patched fixture's span with the moves applied: (universe, first, last).
struct Span {
    universe: crate::ids::UniverseId,
    first: i32,
    last: i32,
}

/// What dropping `fixture` with its first channel at `address` does: nothing
/// (same address), a move onto free channels, or a swap with the one fixture
/// it lands on. In a swap the later of the two starts where the earlier
/// started and the earlier ends where the later ended, so two fixtures of the
/// same size simply exchange addresses. Refused, with the reason, when it
/// would leave the universe or overlap another fixture.
pub fn plan(
    show: &Show,
    fixture: FixtureId,
    address: i32,
) -> Result<Vec<AddressMove>, ReaddressError> {
    let a = show
        .fixture(fixture)
        .ok_or(ReaddressError::NotPatched(fixture))?;
    let fp = footprint(show, fixture)?;
    if address == i32::from(a.address) {
        return Ok(Vec::new());
    }
    let dropped = in_range(&a.name, address, fp)?;
    let last = address + i32::from(fp) - 1;
    let landed: Vec<FixtureId> = show
        .fixtures
        .iter()
        .filter(|o| o.id != fixture && o.universe == a.universe)
        .filter(|o| {
            validate::footprint(show, o).is_some_and(|ofp| {
                let o_first = i32::from(o.address);
                o_first <= last && address < o_first + i32::from(ofp)
            })
        })
        .map(|o| o.id)
        .collect();
    let moves = match landed.as_slice() {
        [] => vec![AddressMove {
            fixture,
            address: dropped,
        }],
        [other] => swap(show, fixture, *other)?,
        _ => {
            return Err(ReaddressError::Overlaps {
                name: a.name.clone(),
                address: dropped,
                others: names(show, &landed),
            })
        }
    };
    check(show, &moves)?;
    Ok(moves)
}

/// The two fixtures exchanging places (see [`plan`]).
fn swap(show: &Show, a: FixtureId, b: FixtureId) -> Result<Vec<AddressMove>, ReaddressError> {
    let start = |id| show.fixture(id).map_or(0, |f| i32::from(f.address));
    let (earlier, later) = if start(a) <= start(b) { (a, b) } else { (b, a) };
    let later_last = start(later) + i32::from(footprint(show, later)?) - 1;
    let earlier_first = later_last - i32::from(footprint(show, earlier)?) + 1;
    let name = |id| {
        show.fixture(id)
            .map_or_else(String::new, |f| f.name.clone())
    };
    Ok(vec![
        AddressMove {
            fixture: later,
            address: in_range(&name(later), start(earlier), footprint(show, later)?)?,
        },
        AddressMove {
            fixture: earlier,
            address: in_range(&name(earlier), earlier_first, footprint(show, earlier)?)?,
        },
    ])
}

/// Whether the show with `moves` applied is a valid patch for the moved
/// fixtures: each one patched, moved once, inside its universe and overlapping
/// no other fixture. Overlaps the moves do not touch are left as they are.
pub fn check(show: &Show, moves: &[AddressMove]) -> Result<(), ReaddressError> {
    if moves.is_empty() {
        return Err(ReaddressError::Empty);
    }
    let mut to: BTreeMap<FixtureId, u16> = BTreeMap::new();
    for m in moves {
        if show.fixture(m.fixture).is_none() {
            return Err(ReaddressError::NotPatched(m.fixture));
        }
        if to.insert(m.fixture, m.address).is_some() {
            return Err(ReaddressError::Twice(m.fixture));
        }
    }
    let spans: Vec<(FixtureId, Span)> = show
        .fixtures
        .iter()
        .filter_map(|f| {
            let fp = validate::footprint(show, f)?;
            let first = i32::from(to.get(&f.id).copied().unwrap_or(f.address));
            Some((
                f.id,
                Span {
                    universe: f.universe,
                    first,
                    last: first + i32::from(fp) - 1,
                },
            ))
        })
        .collect();
    for m in moves {
        let f = show
            .fixture(m.fixture)
            .ok_or(ReaddressError::NotPatched(m.fixture))?;
        let fp = footprint(show, m.fixture)?;
        in_range(&f.name, i32::from(m.address), fp)?;
        let Some((_, me)) = spans.iter().find(|(id, _)| *id == m.fixture) else {
            continue;
        };
        let hit: Vec<FixtureId> = spans
            .iter()
            .filter(|(id, s)| {
                *id != m.fixture
                    && s.universe == me.universe
                    && s.first <= me.last
                    && me.first <= s.last
            })
            .map(|(id, _)| *id)
            .collect();
        if !hit.is_empty() {
            return Err(ReaddressError::Overlaps {
                name: f.name.clone(),
                address: m.address,
                others: names(show, &hit),
            });
        }
    }
    Ok(())
}

fn footprint(show: &Show, id: FixtureId) -> Result<u16, ReaddressError> {
    let f = show.fixture(id).ok_or(ReaddressError::NotPatched(id))?;
    validate::footprint(show, f)
        .filter(|fp| *fp > 0)
        .ok_or_else(|| ReaddressError::UnknownFootprint {
            name: f.name.clone(),
        })
}

/// `address` as a DMX address if `footprint` channels from it fit in a universe.
fn in_range(name: &str, address: i32, footprint: u16) -> Result<u16, ReaddressError> {
    let size = i32::try_from(UNIVERSE_SIZE).unwrap_or(i32::MAX);
    let out = || ReaddressError::OutOfRange {
        name: name.to_owned(),
        address,
        footprint,
    };
    if address < 1 || address + i32::from(footprint) - 1 > size {
        return Err(out());
    }
    u16::try_from(address).map_err(|_| out())
}

fn names(show: &Show, ids: &[FixtureId]) -> String {
    ids.iter()
        .map(|id| {
            show.fixture(*id)
                .map_or_else(|| id.0.to_string(), |f| f.name.clone())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture_def::{
        Attribute, ChannelByte, ChannelDef, FixtureDefinition, FixtureKind, ModeDef, Physical,
    };
    use crate::ids::{DefinitionKey, UniverseId};
    use crate::patch::Universe;

    /// Fixtures named A, B, C... at the given (address, footprint).
    fn show(spans: &[(u16, usize)]) -> Show {
        let mut s = Show::new("t");
        s.universes.push(Universe {
            id: UniverseId(1),
            name: "U".into(),
            output: None,
        });
        for (i, (address, size)) in spans.iter().enumerate() {
            let model = format!("D{size}");
            if s.definition(&DefinitionKey::new("G", &model)).is_none() {
                s.definitions.push(FixtureDefinition {
                    manufacturer: "G".into(),
                    model: model.clone(),
                    kind: FixtureKind::Other,
                    channels: vec![ChannelDef {
                        name: "D".into(),
                        attribute: Attribute::Dimmer,
                        byte: ChannelByte::Coarse,
                        default: 0,
                        capabilities: vec![],
                    }],
                    modes: vec![ModeDef {
                        name: "m".into(),
                        channels: vec![0; *size],
                        heads: vec![],
                        physical: None,
                    }],
                    physical: Physical::default(),
                });
            }
            let name = char::from(b'A' + u8::try_from(i).unwrap()).to_string();
            s.fixtures.push(
                serde_json::from_value(serde_json::json!({
                    "id": i + 1, "name": name, "definition": format!("G/{model}"),
                    "mode": "m", "universe": 1, "address": address,
                }))
                .unwrap(),
            );
        }
        s
    }

    fn mv(fixture: u32, address: u16) -> AddressMove {
        AddressMove {
            fixture: FixtureId(fixture),
            address,
        }
    }

    #[test]
    fn a_drop_on_free_channels_moves_the_fixture() {
        let s = show(&[(1, 4), (5, 4)]);
        assert_eq!(plan(&s, FixtureId(1), 20), Ok(vec![mv(1, 20)]));
        assert_eq!(plan(&s, FixtureId(1), 1), Ok(Vec::new()));
    }

    #[test]
    fn a_drop_on_one_fixture_swaps_them() {
        // Same size: they exchange addresses.
        let s = show(&[(1, 4), (5, 4), (9, 4)]);
        assert_eq!(plan(&s, FixtureId(3), 5), Ok(vec![mv(3, 5), mv(2, 9)]));
        assert_eq!(plan(&s, FixtureId(1), 10), Ok(vec![mv(3, 1), mv(1, 9)]));
        // Different sizes, side by side: they stay side by side, in the other order.
        let s = show(&[(1, 4), (5, 6)]);
        assert_eq!(plan(&s, FixtureId(1), 5), Ok(vec![mv(2, 1), mv(1, 7)]));
    }

    #[test]
    fn a_drop_is_refused_with_the_reason() {
        let s = show(&[(1, 4), (5, 4), (9, 4)]);
        let e = plan(&s, FixtureId(1), 7).unwrap_err();
        assert_eq!(e.to_string(), "A at 7 would overlap B, C");
        let e = plan(&s, FixtureId(1), 510).unwrap_err();
        assert!(matches!(e, ReaddressError::OutOfRange { .. }), "{e}");
        // A swap whose result lands on a third fixture.
        let s = show(&[(1, 2), (3, 1), (10, 8)]);
        let e = plan(&s, FixtureId(1), 10).unwrap_err();
        assert_eq!(e.to_string(), "C at 1 would overlap B");
    }

    #[test]
    fn check_refuses_overlaps_and_ignores_the_ones_it_does_not_touch() {
        let s = show(&[(1, 4), (3, 4), (20, 4)]);
        assert_eq!(check(&s, &[mv(3, 30)]), Ok(()));
        assert!(check(&s, &[mv(3, 2)]).is_err());
        assert_eq!(check(&s, &[]), Err(ReaddressError::Empty));
        assert_eq!(
            check(&s, &[mv(3, 30), mv(3, 40)]),
            Err(ReaddressError::Twice(FixtureId(3)))
        );
        assert_eq!(
            check(&s, &[mv(9, 30)]),
            Err(ReaddressError::NotPatched(FixtureId(9)))
        );
    }
}
