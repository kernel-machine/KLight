//! Editing helpers for the grid of a fixture group: pure functions the UI
//! calls through `klight-wasm` and sends back with `Command::SetGroup`.

use std::collections::HashSet;

use crate::patch::{FixtureGroup, GridPos, GroupMember};
use crate::show::Show;

/// Why a grid cannot hold a group.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GridError {
    #[error("The grid {width}×{height} has {cells} cells but the group has {heads} heads: make the grid bigger")]
    GridTooSmall {
        width: u16,
        height: u16,
        cells: u32,
        heads: usize,
    },
}

/// Whether a `width`×`height` grid has a cell for each of `heads` heads.
pub fn check_grid(heads: usize, width: u16, height: u16) -> Result<(), GridError> {
    let cells = u32::from(width) * u32::from(height);
    if u32::try_from(heads).map_or(true, |n| n > cells) {
        return Err(GridError::GridTooSmall {
            width,
            height,
            cells,
            heads,
        });
    }
    Ok(())
}

/// The group with its heads placed row by row in a `width`×`height` grid, in
/// patch order: universe, then address, then head. Members whose fixture is
/// no longer patched go last. The group order follows the grid.
pub fn arranged(
    show: &Show,
    group: &FixtureGroup,
    width: u16,
    height: u16,
) -> Result<FixtureGroup, GridError> {
    let width = width.max(1);
    let height = height.max(1);
    check_grid(group.members.len(), width, height)?;
    let mut members = group.members.clone();
    members.sort_by_key(|m| {
        let patch = show.fixture(m.fixture).map(|f| (f.universe, f.address));
        (patch.is_none(), patch, m.fixture, m.head)
    });
    let mut cell = (0..height).flat_map(|y| (0..width).map(move |x| GridPos { x, y }));
    for m in &mut members {
        m.grid = cell.next();
    }
    Ok(FixtureGroup {
        members,
        grid_width: width,
        grid_height: height,
        ..group.clone()
    })
}

/// The group in a `width`×`height` grid: heads keep their cell when it is
/// still inside, the others take the free cells row by row. Rows are added
/// when the grid has fewer cells than heads.
pub fn resized(group: &FixtureGroup, width: u16, height: u16) -> FixtureGroup {
    let width = width.max(1);
    let mut height = height.max(1);
    let heads = group.members.len();
    while usize::from(width) * usize::from(height) < heads && height < u16::MAX {
        height += 1;
    }
    let mut used: HashSet<GridPos> = HashSet::new();
    let mut members: Vec<GroupMember> = group
        .members
        .iter()
        .map(|m| {
            let keep = m
                .grid
                .filter(|p| p.x < width && p.y < height && used.insert(*p));
            GroupMember { grid: keep, ..*m }
        })
        .collect();
    let mut free = (0..height)
        .flat_map(|y| (0..width).map(move |x| GridPos { x, y }))
        .filter(|p| !used.contains(p));
    for m in members.iter_mut().filter(|m| m.grid.is_none()) {
        m.grid = free.next();
    }
    members.sort_by_key(|m| m.grid.map_or((u16::MAX, u16::MAX), |p| (p.y, p.x)));
    FixtureGroup {
        members,
        grid_width: width,
        grid_height: height,
        ..group.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{FixtureId, GroupId};
    use crate::patch::PatchedFixture;

    fn fixture(id: u32, universe: u32, address: u16) -> PatchedFixture {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": format!("F{id}"), "definition": "Test/Bar",
            "mode": "m", "universe": universe, "address": address,
        }))
        .unwrap()
    }

    fn member(fixture: u32, head: u16, x: u16, y: u16) -> GroupMember {
        GroupMember {
            fixture: FixtureId(fixture),
            head,
            grid: Some(GridPos { x, y }),
        }
    }

    fn group(members: Vec<GroupMember>, width: u16, height: u16) -> FixtureGroup {
        FixtureGroup {
            id: GroupId(1),
            name: "Bar".into(),
            members,
            grid_width: width,
            grid_height: height,
        }
    }

    fn cells(g: &FixtureGroup) -> Vec<(u32, u16, u16, u16)> {
        g.members
            .iter()
            .map(|m| {
                let p = m.grid.unwrap();
                (m.fixture.0, m.head, p.x, p.y)
            })
            .collect()
    }

    fn show_with(fixtures: Vec<PatchedFixture>) -> Show {
        Show {
            fixtures,
            ..Show::default()
        }
    }

    #[test]
    fn arrange_follows_universe_address_and_head_row_by_row() {
        // Fixture 1 is patched after fixture 2; fixture 3 is in universe 2.
        let show = show_with(vec![fixture(1, 1, 20), fixture(2, 1, 1), fixture(3, 2, 1)]);
        let g = group(
            vec![
                member(3, 0, 0, 0),
                member(1, 1, 1, 0),
                member(2, 1, 2, 0),
                member(1, 0, 0, 1),
                member(2, 0, 1, 1),
            ],
            3,
            2,
        );
        let r = arranged(&show, &g, 2, 3).unwrap();
        assert_eq!((r.grid_width, r.grid_height), (2, 3));
        assert_eq!(
            cells(&r),
            vec![
                (2, 0, 0, 0),
                (2, 1, 1, 0),
                (1, 0, 0, 1),
                (1, 1, 1, 1),
                (3, 0, 0, 2)
            ]
        );
    }

    #[test]
    fn arrange_puts_each_bar_on_its_row_when_the_width_is_its_heads() {
        let show = show_with(
            (1..=6)
                .map(|i| fixture(i, 1, 1 + (i as u16 - 1) * 39))
                .collect(),
        );
        let members = (1..=6u32)
            .rev()
            .flat_map(|f| (0..8).map(move |h| member(f, h, 0, 0)))
            .collect();
        let r = arranged(&show, &group(members, 7, 7), 8, 6).unwrap();
        for m in &r.members {
            assert_eq!(
                m.grid,
                Some(GridPos {
                    x: m.head,
                    y: (m.fixture.0 - 1) as u16
                })
            );
        }
    }

    #[test]
    fn arrange_refuses_a_grid_smaller_than_the_group() {
        let show = show_with(vec![fixture(1, 1, 1)]);
        let g = group((0..8).map(|h| member(1, h, h, 0)).collect(), 8, 1);
        let err = arranged(&show, &g, 3, 2).unwrap_err();
        assert_eq!(
            err,
            GridError::GridTooSmall {
                width: 3,
                height: 2,
                cells: 6,
                heads: 8
            }
        );
        assert!(err.to_string().contains("3×2"));
        assert_eq!(check_grid(8, 3, 2), Err(err));
        assert_eq!(check_grid(6, 3, 2), Ok(()));
        assert_eq!(check_grid(0, 1, 1), Ok(()));
    }

    #[test]
    fn arrange_puts_unpatched_fixtures_last() {
        let show = show_with(vec![fixture(2, 1, 100)]);
        let g = group(vec![member(9, 0, 0, 0), member(2, 0, 1, 0)], 2, 1);
        let r = arranged(&show, &g, 2, 1).unwrap();
        assert_eq!(cells(&r), vec![(2, 0, 0, 0), (9, 0, 1, 0)]);
    }

    #[test]
    fn resize_keeps_cells_inside_and_fills_free_ones_in_order() {
        let g = group(
            (0..3).map(|i| member(i + 1, 0, i as u16, 0)).collect(),
            3,
            1,
        );
        let r = resized(&g, 2, 1);
        assert_eq!((r.grid_width, r.grid_height), (2, 2));
        assert_eq!(cells(&r), vec![(1, 0, 0, 0), (2, 0, 1, 0), (3, 0, 0, 1)]);
    }

    #[test]
    fn resize_gives_a_cell_to_members_without_one_or_sharing_one() {
        let mut members = vec![member(1, 0, 0, 0), member(2, 0, 0, 0), member(3, 0, 0, 0)];
        if let Some(m) = members.get_mut(2) {
            m.grid = None;
        }
        let r = resized(&group(members, 2, 2), 2, 2);
        assert_eq!(cells(&r), vec![(1, 0, 0, 0), (2, 0, 1, 0), (3, 0, 0, 1)]);
    }
}
