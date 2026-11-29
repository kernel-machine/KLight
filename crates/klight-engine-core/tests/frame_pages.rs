//! Frame pages: the current page of every frame is core runtime state, only
//! the widgets of the current pages are visible and active, and the pages are
//! checked when the console is edited.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_model::input_map::InputTarget;
use klight_model::vc::{ButtonAction, VirtualConsole, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const OUTER: WidgetId = WidgetId(1);
const INNER: WidgetId = WidgetId(2);
/// On page 0 of the outer frame.
const FIRST: WidgetId = WidgetId(3);
/// On page 1 of the outer frame.
const SECOND: WidgetId = WidgetId(4);
/// A button inside the inner frame, itself on page 1 of the outer one.
const NESTED: WidgetId = WidgetId(5);

fn frame(id: WidgetId, pages: u16, circular: bool, children: Vec<Widget>) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Frame {
            pages,
            circular,
            page_names: Vec::new(),
        },
        props: WidgetProps::default(),
        function: None,
        children,
    }
}

fn button(id: WidgetId, page: u16, function: u32) -> Widget {
    Widget {
        id,
        kind: WidgetKind::Button {
            action: ButtonAction::Toggle,
        },
        props: WidgetProps {
            page,
            ..WidgetProps::default()
        },
        function: Some(FunctionId(function)),
        children: Vec::new(),
    }
}

fn on_page(mut w: Widget, page: u16) -> Widget {
    w.props.page = page;
    w
}

/// An outer frame of two pages: button 3 on the first, button 4 and an inner
/// frame (two pages, button 5 on its second) on the second.
fn console() -> VirtualConsole {
    VirtualConsole {
        widgets: vec![frame(
            OUTER,
            2,
            false,
            vec![
                button(FIRST, 0, 1),
                button(SECOND, 1, 2),
                on_page(frame(INNER, 2, true, vec![button(NESTED, 1, 3)]), 1),
            ],
        )],
    }
}

fn engine_with(console: VirtualConsole) -> klight_engine_core::Engine {
    let mut e = engine(test_show());
    for (id, dim) in [(1, DIM1), (2, DIM2), (3, RGB)] {
        ok(
            &mut e,
            0,
            Command::SetFunction {
                function: scene(id, vec![explicit(fixture(dim), intensity(1.0))], 0),
            },
        );
    }
    ok(&mut e, 0, Command::SetVirtualConsole { console });
    e
}

fn page(e: &klight_engine_core::Engine, frame: WidgetId) -> Option<u16> {
    e.snapshot()
        .state
        .frame_pages
        .iter()
        .find(|p| p.frame == frame)
        .map(|p| p.page)
}

fn running(e: &klight_engine_core::Engine) -> Vec<FunctionId> {
    e.snapshot().state.active.iter().map(|a| a.id).collect()
}

#[test]
fn every_frame_starts_on_its_first_page() {
    let e = engine_with(console());
    assert_eq!(page(&e, OUTER), Some(0));
    assert_eq!(page(&e, INNER), Some(0));
}

#[test]
fn next_and_previous_stop_at_the_ends_of_a_frame_that_is_not_circular() {
    let mut e = engine_with(console());
    ok(&mut e, 1, Command::FramePagePrevious { frame: OUTER });
    assert_eq!(page(&e, OUTER), Some(0));
    ok(&mut e, 2, Command::FramePageNext { frame: OUTER });
    assert_eq!(page(&e, OUTER), Some(1));
    ok(&mut e, 3, Command::FramePageNext { frame: OUTER });
    assert_eq!(page(&e, OUTER), Some(1));
    ok(&mut e, 4, Command::FramePagePrevious { frame: OUTER });
    assert_eq!(page(&e, OUTER), Some(0));
}

#[test]
fn a_circular_frame_wraps_at_both_ends() {
    let mut e = engine_with(console());
    ok(&mut e, 1, Command::FramePagePrevious { frame: INNER });
    assert_eq!(page(&e, INNER), Some(1));
    ok(&mut e, 2, Command::FramePageNext { frame: INNER });
    assert_eq!(page(&e, INNER), Some(0));
}

#[test]
fn setting_a_page_out_of_range_is_an_error() {
    let mut e = engine_with(console());
    let r = err(
        &mut e,
        1,
        Command::FrameSetPage {
            frame: OUTER,
            page: 2,
        },
    );
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    ok(
        &mut e,
        2,
        Command::FrameSetPage {
            frame: OUTER,
            page: 1,
        },
    );
    assert_eq!(page(&e, OUTER), Some(1));
    // Not a frame, and not there at all.
    let r = err(&mut e, 3, Command::FramePageNext { frame: FIRST });
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    let r = err(
        &mut e,
        3,
        Command::FramePageNext {
            frame: WidgetId(99),
        },
    );
    assert!(matches!(r, CommandError::NotFound { .. }), "{r:?}");
}

#[test]
fn pages_change_in_show_mode_and_are_not_undoable() {
    let mut e = engine_with(console());
    ok(
        &mut e,
        1,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    let depth = e.snapshot().undo_depth;
    ok(&mut e, 2, Command::FramePageNext { frame: OUTER });
    assert_eq!(page(&e, OUTER), Some(1));
    assert_eq!(e.snapshot().undo_depth, depth);
}

#[test]
fn a_widget_that_is_not_on_a_current_page_does_not_react() {
    let mut e = engine_with(console());
    let r = err(&mut e, 1, Command::WidgetPress { id: SECOND });
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    ok(&mut e, 2, Command::WidgetPress { id: FIRST });
    ok(&mut e, 3, Command::FramePageNext { frame: OUTER });
    // Now the other way round.
    let r = err(&mut e, 4, Command::WidgetPress { id: FIRST });
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    ok(&mut e, 5, Command::WidgetPress { id: SECOND });
    assert_eq!(running(&e), vec![FunctionId(1), FunctionId(2)]);
}

#[test]
fn a_frame_on_a_hidden_page_hides_all_its_children() {
    let mut e = engine_with(console());
    // The inner frame is on the second page of the outer one.
    let r = err(&mut e, 1, Command::WidgetPress { id: NESTED });
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    ok(&mut e, 2, Command::FramePageNext { frame: OUTER });
    // Visible there, but on the inner frame's page 1: still hidden.
    let r = err(&mut e, 3, Command::WidgetPress { id: NESTED });
    assert!(matches!(r, CommandError::InvalidValue { .. }), "{r:?}");
    ok(&mut e, 4, Command::FramePageNext { frame: INNER });
    ok(&mut e, 5, Command::WidgetPress { id: NESTED });
    assert_eq!(running(&e), vec![FunctionId(3)]);
}

#[test]
fn releasing_is_always_allowed_so_a_held_button_lets_go_after_a_page_change() {
    let mut e = engine_with(VirtualConsole {
        widgets: vec![frame(
            OUTER,
            2,
            false,
            vec![Widget {
                kind: WidgetKind::Button {
                    action: ButtonAction::Flash,
                },
                ..button(FIRST, 0, 1)
            }],
        )],
    });
    ok(&mut e, 1, Command::WidgetPress { id: FIRST });
    ok(&mut e, 2, Command::FramePageNext { frame: OUTER });
    ok(&mut e, 3, Command::WidgetRelease { id: FIRST });
    e.tick(4);
    assert!(running(&e).is_empty());
}

#[test]
fn what_a_page_started_keeps_running_when_the_page_changes() {
    let mut e = engine_with(console());
    ok(&mut e, 1, Command::WidgetPress { id: FIRST });
    ok(&mut e, 2, Command::FramePageNext { frame: OUTER });
    e.tick(3);
    assert_eq!(running(&e), vec![FunctionId(1)]);
    ok(&mut e, 4, Command::FramePagePrevious { frame: OUTER });
    // The button of the page we come back to is lit by the running function.
    let snap = e.snapshot();
    assert!(snap.state.active.iter().any(|a| a.id == FunctionId(1)));
}

fn set_pages(console: &mut VirtualConsole, n: u16) {
    for w in &mut console.widgets {
        if let WidgetKind::Frame { pages, .. } = &mut w.kind {
            *pages = n;
        }
    }
}

#[test]
fn removing_a_page_that_still_holds_widgets_is_refused_listing_them() {
    let mut e = engine_with(console());
    let mut smaller = console();
    set_pages(&mut smaller, 1);
    let r = err(&mut e, 1, Command::SetVirtualConsole { console: smaller });
    let CommandError::InvalidValue { reason } = r else {
        panic!("{r:?}");
    };
    assert!(reason.contains("4") && reason.contains("2"), "{reason}");
}

#[test]
fn fewer_pages_pull_the_current_page_back_and_the_state_follows_the_console() {
    let mut e = engine_with(console());
    ok(
        &mut e,
        1,
        Command::FrameSetPage {
            frame: OUTER,
            page: 1,
        },
    );
    let mut c = console();
    // Move what sat on the second page to the first, then drop the page.
    c.widgets[0]
        .children
        .iter_mut()
        .for_each(|w| w.props.page = 0);
    if let WidgetKind::Frame { pages, .. } = &mut c.widgets[0].kind {
        *pages = 1;
    }
    ok(&mut e, 2, Command::SetVirtualConsole { console: c });
    assert_eq!(page(&e, OUTER), Some(0));
    // A frame that is gone leaves no page behind.
    ok(
        &mut e,
        3,
        Command::SetVirtualConsole {
            console: VirtualConsole::default(),
        },
    );
    assert_eq!(page(&e, OUTER), None);
}

#[test]
fn loading_a_show_starts_every_frame_on_its_first_page() {
    let mut e = engine_with(console());
    ok(
        &mut e,
        1,
        Command::FrameSetPage {
            frame: OUTER,
            page: 1,
        },
    );
    let mut show = (**e.show()).clone();
    show.name = "again".into();
    ok(
        &mut e,
        2,
        Command::LoadShow {
            show: Box::new(show),
        },
    );
    assert_eq!(page(&e, OUTER), Some(0));
}

#[test]
fn a_solo_frame_has_pages_too() {
    let mut e = engine_with(VirtualConsole {
        widgets: vec![Widget {
            kind: WidgetKind::SoloFrame {
                pages: 3,
                circular: true,
                page_names: vec!["A".into()],
            },
            ..frame(OUTER, 1, false, vec![])
        }],
    });
    ok(&mut e, 1, Command::FramePagePrevious { frame: OUTER });
    assert_eq!(page(&e, OUTER), Some(2));
}

#[test]
fn step_page_follows_the_layout() {
    use klight_model::vc::{step_page, PageLayout};
    let l = |pages, circular| PageLayout { pages, circular };
    assert_eq!(step_page(0, l(1, true), true), None);
    assert_eq!(step_page(0, l(3, false), false), None);
    assert_eq!(step_page(2, l(3, false), true), None);
    assert_eq!(step_page(2, l(3, true), true), Some(0));
    assert_eq!(step_page(0, l(3, true), false), Some(2));
    assert_eq!(step_page(1, l(3, false), true), Some(2));
    // A page beyond the end (a console that shrank) can still step back.
    assert_eq!(step_page(7, l(3, false), false), None);
}

#[test]
fn loading_a_show_with_a_widget_beyond_its_pages_warns_about_it() {
    let mut e = engine_with(console());
    let mut show = (**e.show()).clone();
    // Button 3 sits on page 5 of a frame of two pages.
    show.virtual_console = VirtualConsole {
        widgets: vec![frame(OUTER, 2, false, vec![button(FIRST, 4, 1)])],
    };
    let outcome = ok(
        &mut e,
        1,
        Command::LoadShow {
            show: Box::new(show),
        },
    );
    assert_eq!(outcome.warnings.len(), 1, "{:?}", outcome.warnings);
    assert!(
        outcome.warnings[0].contains("page 5"),
        "{:?}",
        outcome.warnings
    );
}

#[test]
fn a_solo_frame_stops_the_siblings_of_every_page() {
    // Two pages, one button each: pressing the second page's button stops what
    // the first page's button started, though that page is not showing.
    let mut e = engine_with(VirtualConsole {
        widgets: vec![Widget {
            kind: WidgetKind::SoloFrame {
                pages: 2,
                circular: false,
                page_names: Vec::new(),
            },
            ..frame(
                OUTER,
                1,
                false,
                vec![button(FIRST, 0, 1), button(SECOND, 1, 2)],
            )
        }],
    });
    ok(&mut e, 1, Command::WidgetPress { id: FIRST });
    assert_eq!(running(&e), vec![FunctionId(1)]);
    ok(&mut e, 2, Command::FramePageNext { frame: OUTER });
    // Changing the page leaves it running.
    assert_eq!(running(&e), vec![FunctionId(1)]);
    ok(&mut e, 3, Command::WidgetPress { id: SECOND });
    assert_eq!(running(&e), vec![FunctionId(2)]);
}

#[test]
fn widgets_on_different_pages_of_a_frame_are_never_shown_together() {
    let c = console();
    // Two pages of the same frame (and what the second page holds).
    assert!(c.never_shown_together(FIRST, SECOND));
    assert!(c.never_shown_together(FIRST, NESTED));
    assert!(c.never_shown_together(FIRST, INNER));
    // The same page, a widget and its own frame, a widget with itself.
    assert!(!c.never_shown_together(SECOND, INNER));
    assert!(!c.never_shown_together(OUTER, FIRST));
    assert!(!c.never_shown_together(FIRST, FIRST));
    // Unknown ids: nothing is known, so they may be shown together.
    assert!(!c.never_shown_together(FIRST, WidgetId(99)));
}

#[test]
fn widgets_of_a_frame_without_pages_or_outside_frames_can_be_shown_together() {
    let c = VirtualConsole {
        widgets: vec![
            button(WidgetId(1), 0, 1),
            button(WidgetId(2), 0, 2),
            frame(
                WidgetId(3),
                1,
                false,
                vec![button(WidgetId(4), 0, 1), button(WidgetId(5), 0, 2)],
            ),
        ],
    };
    assert!(!c.never_shown_together(WidgetId(1), WidgetId(2)));
    assert!(!c.never_shown_together(WidgetId(1), WidgetId(4)));
    assert!(!c.never_shown_together(WidgetId(4), WidgetId(5)));
}

/// [`console`] with a name on everything but the nested button, and a plain
/// frame holding one button beside it.
fn named_console() -> VirtualConsole {
    fn name(widgets: &mut [Widget]) {
        for w in widgets {
            w.props.label = match w.id {
                OUTER => "Outer",
                INNER => "Inner",
                FIRST => "Fader",
                SECOND => "Fader",
                WidgetId(6) => "Looks",
                WidgetId(7) => "Fader",
                _ => "",
            }
            .into();
            name(&mut w.children);
        }
    }
    let mut c = console();
    c.widgets.push(frame(
        WidgetId(6),
        1,
        false,
        vec![button(WidgetId(7), 0, 1)],
    ));
    c.widgets.push(button(WidgetId(8), 0, 1));
    name(&mut c.widgets);
    c.widgets[2].props.label = "Fader".into();
    c
}

fn described(c: &VirtualConsole, id: u32) -> String {
    c.describe_target(&InputTarget::Widget { id: WidgetId(id) })
}

#[test]
fn a_widget_is_described_with_the_frames_and_pages_it_is_on() {
    let c = named_console();
    // Four widgets called "Fader", told apart by where they are.
    assert_eq!(described(&c, 8), r#"Widget "Fader""#);
    assert_eq!(described(&c, 7), r#"Widget "Fader" (in "Looks")"#);
    assert_eq!(described(&c, 3), r#"Widget "Fader" (in "Outer", page 1)"#);
    assert_eq!(described(&c, 4), r#"Widget "Fader" (in "Outer", page 2)"#);
    // Without a name of its own, from the closest frame out.
    assert_eq!(
        described(&c, 5),
        r#"Widget 5 (in "Inner", page 2, inside "Outer", page 2)"#
    );
    assert_eq!(described(&c, 99), "Widget 99 (not on the console)");
}

#[test]
fn the_release_button_of_a_fader_is_described_like_its_widget() {
    let c = named_console();
    let of = |id| {
        c.describe_target(&InputTarget::FaderRelease {
            fader: WidgetId(id),
        })
    };
    assert_eq!(of(4), r#"Release button of "Fader" (in "Outer", page 2)"#);
    assert_eq!(
        of(5),
        r#"Release button of widget 5 (in "Inner", page 2, inside "Outer", page 2)"#
    );
    assert_eq!(of(99), "Release button of widget 99 (not on the console)");
}

#[test]
fn pages_and_frames_are_called_by_their_names_when_they_have_one() {
    let mut c = named_console();
    c.widgets[0].kind = WidgetKind::SoloFrame {
        pages: 2,
        circular: false,
        page_names: vec!["Wash".into(), String::new()],
    };
    assert_eq!(
        described(&c, 3),
        r#"Widget "Fader" (in "Outer", page "Wash")"#
    );
    assert_eq!(described(&c, 4), r#"Widget "Fader" (in "Outer", page 2)"#);
    c.widgets[0].props.label = String::new();
    assert_eq!(described(&c, 4), r#"Widget "Fader" (in frame 1, page 2)"#);
}

#[test]
fn the_other_targets_of_a_control_are_described_too() {
    let c = named_console();
    let of = |t| c.describe_target(&t);
    assert_eq!(of(InputTarget::GrandMaster), "Grand master");
    assert_eq!(of(InputTarget::Blackout), "Blackout");
    assert_eq!(of(InputTarget::TapTempo), "Tap tempo");
    assert_eq!(
        of(InputTarget::FramePageNext { frame: OUTER }),
        r#"Next page of "Outer""#
    );
    assert_eq!(
        of(InputTarget::FramePagePrevious { frame: INNER }),
        r#"Previous page of "Inner" (in "Outer", page 2)"#
    );
    assert_eq!(
        of(InputTarget::FramePageNext {
            frame: WidgetId(99)
        }),
        "Next page of frame 99"
    );
}
