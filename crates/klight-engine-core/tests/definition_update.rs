//! "Update this show's copy" (SPEC §7.3): `ImportDefinition` over a definition
//! with the same key replaces the embedded copy in one undo step and moves
//! nothing.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use common::*;
use klight_model::*;

#[test]
fn updating_the_embedded_copy_is_one_undo_step_and_moves_nothing() {
    let mut e = engine(test_show());
    let original = def(RGB_PAR);
    let before = e.shared().show.load_full().fixtures.clone();

    // The user's edit: the same key, a mode that now has more channels.
    let mut edited = original.clone();
    edited.channels.push(ChannelDef {
        name: "Extra".into(),
        attribute: Attribute::Other,
        byte: ChannelByte::Coarse,
        default: 0,
        capabilities: Vec::new(),
    });
    let last = u16::try_from(edited.channels.len() - 1).unwrap();
    edited.modes[0].channels.push(last);
    let footprint = edited.modes[0].channels.len();

    ok(
        &mut e,
        1,
        Command::ImportDefinition {
            definition: Box::new(edited.clone()),
        },
    );
    let show = e.shared().show.load_full();
    assert_eq!(
        show.definitions
            .iter()
            .filter(|d| d.key() == original.key())
            .count(),
        1
    );
    let copy = show.definition(&original.key()).unwrap();
    assert_eq!(copy.modes[0].channels.len(), footprint);
    assert_eq!(show.fixtures, before, "nothing is moved or repatched");

    ok(&mut e, 2, Command::Undo);
    let show = e.shared().show.load_full();
    assert_eq!(show.definition(&original.key()).unwrap(), &original);
}
