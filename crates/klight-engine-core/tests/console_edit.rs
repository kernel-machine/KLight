//! Editing several widgets at once: paste, move, align, duplicate.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

mod common;

use common::*;
use klight_engine_core::Engine;
use klight_model::input_map::{InputMapping, InputMessage, InputTarget};
use klight_model::vc::{
    ButtonAction, ChannelBinding, DuplicateStep, SliderMode, VirtualConsole, Widget, WidgetKind,
    WidgetProps,
};
use klight_model::*;

fn widget(id: u32, kind: WidgetKind, x: i32, y: i32) -> Widget {
    Widget {
        id: WidgetId(id),
        kind,
        props: WidgetProps {
            x,
            y,
            width: 100,
            height: 50,
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    }
}

fn button(id: u32, x: i32, y: i32) -> Widget {
    widget(
        id,
        WidgetKind::Button {
            action: ButtonAction::Toggle,
        },
        x,
        y,
    )
}

fn frame_kind(pages: u16) -> WidgetKind {
    WidgetKind::Frame {
        pages,
        circular: false,
        page_names: Vec::new(),
    }
}

fn frame(id: u32, x: i32, y: i32, children: Vec<Widget>) -> Widget {
    let mut f = widget(id, frame_kind(2), x, y);
    f.props.width = 400;
    f.props.height = 300;
    f.children = children;
    f
}

fn set(e: &mut Engine, widgets: Vec<Widget>) {
    ok(
        e,
        1,
        Command::SetVirtualConsole {
            console: VirtualConsole { widgets },
        },
    );
}

fn console(e: &Engine) -> &[Widget] {
    &e.show().virtual_console.widgets
}

fn ids(e: &Engine) -> Vec<u32> {
    let mut out = Vec::new();
    e.show().virtual_console.for_each(&mut |w| out.push(w.id.0));
    out
}

fn pos(w: &Widget) -> (i32, i32) {
    (w.props.x, w.props.y)
}

fn pasted(e: &mut Engine, parent: Option<u32>, page: u16, x: i32, y: i32, ws: Vec<Widget>) {
    ok(
        e,
        2,
        Command::AddWidgets {
            parent: parent.map(WidgetId),
            page,
            x,
            y,
            widgets: ws,
        },
    );
}

fn with_scene(id: u32, name: &str) -> Function {
    let mut f = scene(id, Vec::new(), 0);
    f.name = name.into();
    f
}

fn engine_with_scenes() -> Engine {
    let mut show = test_show();
    show.functions = vec![with_scene(1, "Red"), with_scene(2, "Blue")];
    engine(show)
}

// ------------------------------------------------------------- AddWidgets

#[test]
fn pasting_a_frame_gives_new_ids_to_it_and_its_children_and_keeps_the_layout() {
    let mut e = engine_with_scenes();
    let mut b1 = button(11, 10, 24);
    b1.function = Some(FunctionId(1));
    b1.props.label = "Red".into();
    b1.props.color = Some(Rgb8 { r: 9, g: 8, b: 7 });
    b1.props.page = 1;
    let b2 = button(12, 120, 80);
    set(
        &mut e,
        vec![frame(10, 30, 40, vec![b1, b2]), button(20, 0, 0)],
    );
    let copy = console(&e)[0].clone();
    pasted(&mut e, None, 0, 200, 300, vec![copy.clone()]);

    assert_eq!(ids(&e), vec![10, 11, 12, 20, 21, 22, 23]);
    let new = &console(&e)[2];
    assert_eq!(new.id, WidgetId(21));
    assert_eq!(pos(new), (200, 300), "the block lands at (x, y)");
    assert_eq!(new.children.len(), 2);
    assert_eq!(new.children[0].id, WidgetId(22));
    assert_eq!(new.children[1].id, WidgetId(23));
    // Children keep their relative position, page and bindings.
    assert_eq!(pos(&new.children[0]), (10, 24));
    assert_eq!(pos(&new.children[1]), (120, 80));
    assert_eq!(new.children[0].props.page, 1);
    assert_eq!(new.children[0].function, Some(FunctionId(1)));
    assert_eq!(new.children[0].props.label, "Red");
    assert_eq!(new.children[0].props.color, Some(Rgb8 { r: 9, g: 8, b: 7 }));
    // The original is untouched.
    assert_eq!(console(&e)[0], copy);
}

#[test]
fn a_pasted_block_keeps_its_shape_and_goes_to_the_page_asked() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![frame(1, 0, 0, Vec::new())]);
    pasted(
        &mut e,
        Some(1),
        1,
        50,
        60,
        vec![button(5, 30, 40), button(6, 130, 90)],
    );
    let inside = &console(&e)[0].children;
    assert_eq!(inside.len(), 2);
    assert_eq!((pos(&inside[0]), pos(&inside[1])), ((50, 60), (150, 110)));
    assert!(inside.iter().all(|w| w.props.page == 1));
    assert_eq!((inside[0].id.0, inside[1].id.0), (2, 3));
}

#[test]
fn a_paste_is_not_given_negative_positions() {
    let mut e = engine_with_scenes();
    pasted(&mut e, None, 0, -30, -5, vec![button(5, 0, 0)]);
    assert_eq!(pos(&console(&e)[0]), (0, 0));
}

#[test]
fn the_input_mappings_of_the_originals_are_not_copied() {
    let mut show = test_show();
    show.virtual_console.widgets = vec![button(1, 0, 0)];
    show.input_mappings = vec![InputMapping {
        id: MappingId(1),
        device: "pad".into(),
        message: InputMessage::MidiCc {
            channel: 0,
            controller: 1,
        },
        target: InputTarget::Widget { id: WidgetId(1) },
    }];
    let mut e = engine(show);
    let original = console(&e)[0].clone();
    pasted(&mut e, None, 0, 10, 10, vec![original]);
    assert_eq!(e.show().input_mappings.len(), 1);
    assert_eq!(
        e.show().input_mappings[0].target,
        InputTarget::Widget { id: WidgetId(1) }
    );
}

#[test]
fn a_widget_pasted_under_a_reused_id_does_not_inherit_a_mapping() {
    let mut show = test_show();
    show.virtual_console.widgets = vec![button(1, 0, 0), button(5, 0, 60)];
    show.input_mappings = vec![InputMapping {
        id: MappingId(1),
        device: "pad".into(),
        message: InputMessage::MidiCc {
            channel: 0,
            controller: 1,
        },
        target: InputTarget::Widget { id: WidgetId(5) },
    }];
    let mut e = engine(show);
    let copy = console(&e)[0].clone();
    // Widget 5 goes; its mapping goes with it.
    set(&mut e, vec![button(1, 0, 0)]);
    assert!(e.show().input_mappings.is_empty());
    // A mapping left waiting for the id the paste is about to take.
    ok(
        &mut e,
        3,
        Command::SetInputMappings {
            mappings: vec![InputMapping {
                id: MappingId(2),
                device: "pad".into(),
                message: InputMessage::MidiCc {
                    channel: 0,
                    controller: 2,
                },
                target: InputTarget::Widget { id: WidgetId(2) },
            }],
        },
    );
    pasted(&mut e, None, 0, 10, 10, vec![copy]);
    assert_eq!(console(&e)[1].id, WidgetId(2));
    assert!(
        e.show().input_mappings.is_empty(),
        "the new widget starts bare"
    );
}

#[test]
fn one_undo_removes_the_whole_paste_and_show_mode_refuses_it() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![button(1, 0, 0)]);
    let copy = console(&e)[0].clone();
    pasted(&mut e, None, 0, 10, 10, vec![copy.clone(), copy.clone()]);
    assert_eq!(console(&e).len(), 3);
    ok(&mut e, 3, Command::Undo);
    assert_eq!(ids(&e), vec![1]);

    ok(
        &mut e,
        4,
        Command::SetMode {
            mode: OperatingMode::Show,
            pin: None,
        },
    );
    let refused = err(
        &mut e,
        5,
        Command::AddWidgets {
            parent: None,
            page: 0,
            x: 0,
            y: 0,
            widgets: vec![copy],
        },
    );
    assert!(
        matches!(refused, CommandError::ShowModeLocked),
        "{refused:?}"
    );
    assert_eq!(ids(&e), vec![1]);
}

#[test]
fn a_paste_with_a_bad_parent_page_or_nothing_is_refused_and_changes_nothing() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![frame(1, 0, 0, Vec::new()), button(2, 0, 0)]);
    let before = console(&e).to_vec();
    let paste = |parent, page, widgets| Command::AddWidgets {
        parent,
        page,
        x: 0,
        y: 0,
        widgets,
    };
    let one = vec![button(9, 0, 0)];
    assert!(matches!(
        err(&mut e, 2, paste(Some(WidgetId(99)), 0, one.clone())),
        CommandError::NotFound { .. }
    ));
    assert!(matches!(
        err(&mut e, 2, paste(Some(WidgetId(2)), 0, one.clone())),
        CommandError::InvalidValue { .. }
    ));
    assert!(matches!(
        err(&mut e, 2, paste(Some(WidgetId(1)), 2, one.clone())),
        CommandError::InvalidValue { .. }
    ));
    assert!(matches!(
        err(&mut e, 2, paste(None, 1, one.clone())),
        CommandError::InvalidValue { .. }
    ));
    assert!(matches!(
        err(&mut e, 2, paste(None, 0, Vec::new())),
        CommandError::InvalidValue { .. }
    ));
    assert_eq!(console(&e), before.as_slice());
}

#[test]
fn a_paste_naming_things_that_are_gone_is_refused() {
    let mut e = engine_with_scenes();
    let mut gone_function = button(9, 0, 0);
    gone_function.function = Some(FunctionId(77));
    let message = err(
        &mut e,
        2,
        Command::AddWidgets {
            parent: None,
            page: 0,
            x: 0,
            y: 0,
            widgets: vec![gone_function],
        },
    )
    .to_string();
    assert!(message.contains("77"), "{message}");

    let mut gone_area = button(9, 0, 0);
    gone_area.props.area = Some(AreaId(5));
    let mut gone_fixture = widget(
        9,
        WidgetKind::Slider {
            mode: SliderMode::Channel,
        },
        0,
        0,
    );
    gone_fixture.props.channel = Some(ChannelBinding::FixtureChannel {
        fixture: FixtureId(99),
        channel: 0,
    });
    for bad in [gone_area, gone_fixture] {
        assert!(matches!(
            err(
                &mut e,
                2,
                Command::AddWidgets {
                    parent: None,
                    page: 0,
                    x: 0,
                    y: 0,
                    widgets: vec![bad],
                }
            ),
            CommandError::InvalidValue { .. }
        ));
    }
    assert!(console(&e).is_empty());
}

// ------------------------------------------------------------ MoveWidgets

fn moved(e: &mut Engine, ids: &[u32], dx: i32, dy: i32) -> Result<CommandOutcome, CommandError> {
    e.apply(
        2,
        ui(
            0,
            Command::MoveWidgets {
                ids: ids.iter().map(|i| WidgetId(*i)).collect(),
                dx,
                dy,
            },
        ),
    )
    .result
}

#[test]
fn widgets_move_together_by_the_same_offset_in_one_undo_step() {
    let mut e = engine_with_scenes();
    set(
        &mut e,
        vec![button(1, 10, 20), button(2, 50, 70), button(3, 0, 0)],
    );
    moved(&mut e, &[1, 2], 15, -5).unwrap();
    assert_eq!(
        console(&e).iter().map(pos).collect::<Vec<_>>(),
        vec![(25, 15), (65, 65), (0, 0)]
    );
    ok(&mut e, 3, Command::Undo);
    assert_eq!(
        console(&e).iter().map(pos).collect::<Vec<_>>(),
        vec![(10, 20), (50, 70), (0, 0)]
    );
}

#[test]
fn a_child_selected_with_its_frame_moves_with_it_and_not_twice() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![frame(1, 100, 100, vec![button(2, 10, 20)])]);
    moved(&mut e, &[1, 2], 30, 40).unwrap();
    let f = &console(&e)[0];
    assert_eq!(pos(f), (130, 140));
    assert_eq!(pos(&f.children[0]), (10, 20), "relative to its frame");
}

#[test]
fn the_offset_is_limited_so_that_the_selection_keeps_its_shape() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![button(1, 10, 100), button(2, 60, 100)]);
    // Nothing may go above 0 or left of 0: the offset stops at the nearest.
    moved(&mut e, &[1, 2], -40, 0).unwrap();
    assert_eq!(
        console(&e).iter().map(pos).collect::<Vec<_>>(),
        vec![(0, 100), (50, 100)]
    );
}

#[test]
fn moving_inside_different_frames_limits_each_frame_alone() {
    let mut e = engine_with_scenes();
    set(
        &mut e,
        vec![
            frame(1, 0, 0, vec![button(2, 0, 50)]),
            frame(3, 0, 400, vec![button(4, 40, 50)]),
        ],
    );
    moved(&mut e, &[2, 4], -30, 0).unwrap();
    assert_eq!(pos(&console(&e)[0].children[0]), (0, 50));
    assert_eq!(pos(&console(&e)[1].children[0]), (10, 50));
}

#[test]
fn a_move_that_changes_nothing_is_not_an_undo_step() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![button(1, 0, 0)]);
    ok(
        &mut e,
        2,
        Command::MoveWidgets {
            ids: vec![WidgetId(1)],
            dx: 0,
            dy: 0,
        },
    );
    moved(&mut e, &[1], -10, -10).unwrap();
    // One undo goes straight back to before the console was set.
    ok(&mut e, 3, Command::Undo);
    assert!(console(&e).is_empty());
}

#[test]
fn moving_nothing_or_an_unknown_widget_is_an_error() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![button(1, 5, 5)]);
    assert!(matches!(
        moved(&mut e, &[], 1, 1).unwrap_err(),
        CommandError::InvalidValue { .. }
    ));
    assert!(matches!(
        moved(&mut e, &[1, 99], 1, 1).unwrap_err(),
        CommandError::NotFound { .. }
    ));
    assert_eq!(pos(&console(&e)[0]), (5, 5));
    // The same id twice moves it once.
    moved(&mut e, &[1, 1], 10, 0).unwrap();
    assert_eq!(pos(&console(&e)[0]), (15, 5));
}

// -------------------------------------------------------- ArrangeWidgets

use klight_model::vc::Arrangement;

fn sized(id: u32, x: i32, y: i32, w: u32, h: u32) -> Widget {
    let mut b = button(id, x, y);
    b.props.width = w;
    b.props.height = h;
    b
}

fn arrange(
    e: &mut Engine,
    ids: &[u32],
    arrangement: Arrangement,
) -> Result<CommandOutcome, CommandError> {
    e.apply(
        2,
        ui(
            0,
            Command::ArrangeWidgets {
                ids: ids.iter().map(|i| WidgetId(*i)).collect(),
                arrangement,
            },
        ),
    )
    .result
}

fn rects(e: &Engine) -> Vec<(i32, i32)> {
    console(e).iter().map(pos).collect()
}

fn three() -> Engine {
    let mut e = engine_with_scenes();
    set(
        &mut e,
        vec![
            sized(1, 30, 10, 100, 40),
            sized(2, 10, 90, 60, 20),
            sized(3, 50, 200, 80, 60),
        ],
    );
    e
}

#[test]
fn left_and_top_line_up_on_the_first_edge() {
    let mut e = three();
    arrange(&mut e, &[1, 2, 3], Arrangement::Left).unwrap();
    assert_eq!(rects(&e), vec![(10, 10), (10, 90), (10, 200)]);
    let mut e = three();
    arrange(&mut e, &[1, 2, 3], Arrangement::Top).unwrap();
    assert_eq!(rects(&e), vec![(30, 10), (10, 10), (50, 10)]);
}

#[test]
fn right_and_bottom_line_up_on_the_last_edge() {
    // Right edges: 130, 70, 130 → 130. Bottom edges: 50, 110, 260 → 260.
    let mut e = three();
    arrange(&mut e, &[1, 2, 3], Arrangement::Right).unwrap();
    assert_eq!(rects(&e), vec![(30, 10), (70, 90), (50, 200)]);
    let mut e = three();
    arrange(&mut e, &[1, 2, 3], Arrangement::Bottom).unwrap();
    assert_eq!(rects(&e), vec![(30, 220), (10, 240), (50, 200)]);
}

#[test]
fn centers_go_on_the_axis_of_the_whole_group() {
    let mut e = engine_with_scenes();
    set(
        &mut e,
        vec![sized(1, 0, 0, 100, 50), sized(2, 300, 100, 100, 150)],
    );
    // Whole group: x 0..400 (axis 200), y 0..250 (axis 125).
    arrange(&mut e, &[1, 2], Arrangement::CenterHorizontal).unwrap();
    assert_eq!(rects(&e), vec![(150, 0), (150, 100)]);
    arrange(&mut e, &[1, 2], Arrangement::CenterVertical).unwrap();
    assert_eq!(rects(&e), vec![(150, 100), (150, 50)]);
}

#[test]
fn distribute_leaves_equal_gaps_and_the_ends_in_place_whatever_the_order_given() {
    let mut e = engine_with_scenes();
    set(
        &mut e,
        vec![
            sized(1, 0, 0, 100, 50),
            sized(2, 50, 90, 100, 50),
            sized(3, 400, 0, 100, 50),
            sized(4, 70, 300, 100, 50),
        ],
    );
    // Order along x is 1, 2, 4, 3: span 0..500, widths 400 → gaps of 33.
    arrange(&mut e, &[3, 1, 4, 2], Arrangement::DistributeHorizontal).unwrap();
    assert_eq!(rects(&e)[0].0, 0);
    assert_eq!(rects(&e)[2].0, 400);
    let (a, b, c) = (rects(&e)[0].0, rects(&e)[1].0, rects(&e)[3].0);
    assert_eq!((a, b, c), (0, 133, 266));
    // Heights are not touched.
    assert_eq!(
        console(&e).iter().map(|w| w.props.y).collect::<Vec<_>>(),
        vec![0, 90, 0, 300]
    );
    // Along y, 1 (0), 2 (90) and 4 (300), 50 high: span 350, 200 free, gaps of 100.
    arrange(&mut e, &[4, 1, 2], Arrangement::DistributeVertical).unwrap();
    assert_eq!(
        console(&e).iter().map(|w| w.props.y).collect::<Vec<_>>(),
        vec![0, 150, 0, 300]
    );
}

#[test]
fn widgets_at_the_same_place_are_ordered_by_id_when_distributed() {
    let mut e = engine_with_scenes();
    set(
        &mut e,
        vec![
            sized(1, 100, 0, 10, 10),
            sized(2, 0, 0, 10, 10),
            sized(3, 0, 50, 10, 10),
        ],
    );
    // Along x: 2 and 3 at 0 (2 first), then 1 at 100; 3 goes in the middle.
    arrange(&mut e, &[1, 2, 3], Arrangement::DistributeHorizontal).unwrap();
    assert_eq!(rects(&e), vec![(100, 0), (0, 0), (50, 50)]);
}

#[test]
fn one_undo_step_and_the_same_arrangement_twice_changes_nothing() {
    let mut e = three();
    arrange(&mut e, &[1, 2, 3], Arrangement::Left).unwrap();
    ok(&mut e, 3, Command::Undo);
    assert_eq!(rects(&e), vec![(30, 10), (10, 90), (50, 200)]);
    ok(&mut e, 4, Command::Redo);
    arrange(&mut e, &[1, 2, 3], Arrangement::Left).unwrap();
    ok(&mut e, 5, Command::Undo);
    assert_eq!(
        rects(&e),
        vec![(30, 10), (10, 90), (50, 200)],
        "the second changed nothing"
    );
}

#[test]
fn arranging_too_few_unknown_or_strangers_is_refused() {
    let mut e = engine_with_scenes();
    let mut on_page_two = sized(5, 0, 0, 10, 10);
    on_page_two.props.page = 1;
    set(
        &mut e,
        vec![
            sized(1, 0, 0, 10, 10),
            sized(2, 20, 0, 10, 10),
            frame(
                3,
                0,
                100,
                vec![sized(4, 0, 0, 10, 10), on_page_two, sized(6, 30, 0, 10, 10)],
            ),
        ],
    );
    let before = console(&e).to_vec();
    let invalid = |r: Result<CommandOutcome, CommandError>| {
        assert!(matches!(r, Err(CommandError::InvalidValue { .. })), "{r:?}")
    };
    invalid(arrange(&mut e, &[1], Arrangement::Left));
    invalid(arrange(&mut e, &[], Arrangement::Left));
    invalid(arrange(&mut e, &[1, 2], Arrangement::DistributeHorizontal));
    invalid(arrange(&mut e, &[1, 4], Arrangement::Left)); // another frame
    invalid(arrange(&mut e, &[4, 5], Arrangement::Left)); // another page
    invalid(arrange(&mut e, &[3, 4], Arrangement::Left)); // a frame and its child
    assert!(matches!(
        arrange(&mut e, &[1, 99], Arrangement::Left),
        Err(CommandError::NotFound { .. })
    ));
    assert_eq!(console(&e), before.as_slice());
    // Inside a frame it works, on the same page.
    arrange(&mut e, &[4, 6], Arrangement::Right).unwrap();
}

// ------------------------------------------------------- DuplicateWidgets

fn duplicate(
    e: &mut Engine,
    ids: &[u32],
    count: u16,
    (dx, dy): (i32, i32),
    step: DuplicateStep,
) -> Result<(), CommandError> {
    let command = Command::DuplicateWidgets {
        ids: ids.iter().map(|i| WidgetId(*i)).collect(),
        count,
        dx,
        dy,
        step,
    };
    e.apply(50, ui(0, command)).result.map(|_| ())
}

fn function_button(id: u32, function: u32, label: &str) -> Widget {
    let mut b = button(id, 0, 0);
    b.function = Some(FunctionId(function));
    b.props.label = label.into();
    b
}

fn fader_on(id: u32, fixture: FixtureId, channel: u16) -> Widget {
    let mut w = widget(
        id,
        WidgetKind::Slider {
            mode: SliderMode::Channel,
        },
        0,
        0,
    );
    w.props.channel = Some(ChannelBinding::FixtureChannel { fixture, channel });
    w
}

fn bindings(e: &Engine) -> Vec<Option<ChannelBinding>> {
    console(e).iter().map(|w| w.props.channel).collect()
}

#[test]
fn copies_go_on_by_the_offset_in_the_same_frame_and_page() {
    let mut e = engine_with_scenes();
    let mut inner = button(11, 10, 20);
    inner.props.page = 1;
    set(
        &mut e,
        vec![frame(1, 0, 0, vec![inner, button(12, 10, 100)])],
    );
    duplicate(&mut e, &[11], 3, (120, 0), DuplicateStep::None).unwrap();
    let f = &console(&e)[0];
    assert_eq!(
        f.children
            .iter()
            .map(|w| (w.id.0, pos(w), w.props.page))
            .collect::<Vec<_>>(),
        vec![
            (11, (10, 20), 1),
            (12, (10, 100), 0),
            (13, (130, 20), 1),
            (14, (250, 20), 1),
            (15, (370, 20), 1)
        ]
    );
}

#[test]
fn copies_are_not_given_negative_positions_and_children_come_along() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![frame(1, 20, 20, vec![button(2, 5, 5)])]);
    duplicate(&mut e, &[1], 2, (-30, 0), DuplicateStep::None).unwrap();
    assert_eq!(console(&e).len(), 3);
    assert_eq!(pos(&console(&e)[1]), (0, 20));
    assert_eq!(pos(&console(&e)[2]), (0, 20));
    assert_eq!(console(&e)[1].children.len(), 1);
    assert_ne!(console(&e)[1].children[0].id, console(&e)[2].children[0].id);
}

#[test]
fn a_duplicate_is_one_undo_step_and_wrong_ids_or_counts_change_nothing() {
    let mut e = engine_with_scenes();
    set(
        &mut e,
        vec![button(1, 0, 0), frame(2, 0, 100, vec![button(3, 0, 0)])],
    );
    let depth = e.snapshot().undo_depth;
    duplicate(&mut e, &[1], 3, (10, 0), DuplicateStep::None).unwrap();
    assert_eq!(e.snapshot().undo_depth, depth + 1);
    ok(&mut e, 60, Command::Undo);
    assert_eq!(ids(&e), vec![1, 2, 3]);
    for (list, count) in [(vec![1], 0), (vec![1], 65), (vec![], 1)] {
        assert!(matches!(
            duplicate(&mut e, &list, count, (0, 0), DuplicateStep::None),
            Err(CommandError::InvalidValue { .. })
        ));
    }
    assert!(matches!(
        duplicate(&mut e, &[99], 1, (0, 0), DuplicateStep::None),
        Err(CommandError::NotFound { .. })
    ));
    // Not the same frame.
    assert!(matches!(
        duplicate(&mut e, &[1, 3], 1, (0, 0), DuplicateStep::None),
        Err(CommandError::InvalidValue { .. })
    ));
    assert_eq!(ids(&e), vec![1, 2, 3]);
}

#[test]
fn the_next_function_is_the_next_in_the_folder_in_tree_order() {
    let mut show = test_show();
    // Created in this order: by id "Scene 10" comes before "Scene 2".
    show.functions = vec![
        with_scene(1, "Scene 10"),
        with_scene(2, "Scene 2"),
        with_scene(3, "Scene 1"),
        with_scene(4, "Scene 3"),
    ];
    show.functions[3].folder = Some(FolderId(1));
    show.function_folders.push(FunctionFolder {
        id: FolderId(1),
        category: FunctionCategory::Scene,
        name: "Other".into(),
        parent: None,
    });
    let mut e = engine(show);
    let mut keep = function_button(2, 3, "Scene 1");
    keep.props.x = 500;
    set(&mut e, vec![keep, function_button(3, 3, "My own name")]);
    duplicate(&mut e, &[2], 2, (110, 0), DuplicateStep::NextFunction).unwrap();
    // Scene 1 → Scene 2 → Scene 10; Scene 3 sits in another folder.
    let made: Vec<_> = console(&e).iter().skip(2).collect();
    assert_eq!(
        made.iter()
            .map(|w| (w.function, w.props.label.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (Some(FunctionId(2)), "Scene 2"),
            (Some(FunctionId(1)), "Scene 10")
        ]
    );
    // A label somebody chose is kept.
    duplicate(&mut e, &[3], 1, (0, 60), DuplicateStep::NextFunction).unwrap();
    let last = console(&e).last().unwrap();
    assert_eq!(last.props.label, "My own name");
}

#[test]
fn the_default_button_label_takes_the_name_of_the_next_function() {
    let mut e = engine_with_scenes();
    // Blue comes before Red.
    set(&mut e, vec![function_button(1, 2, "Button")]);
    duplicate(&mut e, &[1], 1, (110, 0), DuplicateStep::NextFunction).unwrap();
    assert_eq!(console(&e)[1].props.label, "Red");
}

#[test]
fn running_out_of_functions_refuses_everything() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![function_button(1, 2, "Blue")]);
    let err = duplicate(&mut e, &[1], 2, (110, 0), DuplicateStep::NextFunction).unwrap_err();
    assert!(err.to_string().contains("(1 left)"), "{err}");
    assert_eq!(ids(&e), vec![1]);
}

#[test]
fn next_channel_counts_a_16_bit_channel_once_and_names_the_faders() {
    let mut e = engine_with_scenes();
    // Spot 1: Pan(0,+fine) Tilt(2,+fine) Color Wheel(4)…
    set(&mut e, vec![fader_on(1, SPOT1, 0)]);
    duplicate(&mut e, &[1], 2, (80, 0), DuplicateStep::NextChannel).unwrap();
    let bound = bindings(&e);
    assert_eq!(
        bound,
        vec![
            Some(ChannelBinding::FixtureChannel {
                fixture: SPOT1,
                channel: 0
            }),
            Some(ChannelBinding::FixtureChannel {
                fixture: SPOT1,
                channel: 2
            }),
            Some(ChannelBinding::FixtureChannel {
                fixture: SPOT1,
                channel: 4
            }),
        ]
    );
    assert_eq!(console(&e)[1].props.label, "Spot 1 · Tilt");
    assert_eq!(console(&e)[2].props.label, "Spot 1 · Color Wheel");
}

#[test]
fn next_channel_on_raw_addresses_stops_at_512() {
    let mut e = engine_with_scenes();
    let raw = |id, address| {
        let mut w = fader_on(id, SPOT1, 0);
        w.props.channel = Some(ChannelBinding::Raw {
            universe: U1,
            address,
        });
        w
    };
    set(&mut e, vec![raw(1, 510)]);
    duplicate(&mut e, &[1], 2, (80, 0), DuplicateStep::NextChannel).unwrap();
    assert_eq!(
        bindings(&e)[1..],
        [
            Some(ChannelBinding::Raw {
                universe: U1,
                address: 511
            }),
            Some(ChannelBinding::Raw {
                universe: U1,
                address: 512
            })
        ]
    );
    assert!(duplicate(&mut e, &[1], 3, (80, 0), DuplicateStep::NextChannel).is_err());
    assert_eq!(ids(&e).len(), 3);
    // One past the end of the universe, by one copy from the last address.
    set(&mut e, vec![raw(1, 512)]);
    assert!(duplicate(&mut e, &[1], 1, (80, 0), DuplicateStep::NextChannel).is_err());
    set(&mut e, vec![raw(1, 511)]);
    duplicate(&mut e, &[1], 1, (80, 0), DuplicateStep::NextChannel).unwrap();
}

#[test]
fn a_copy_under_a_reused_id_does_not_inherit_a_mapping() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![button(1, 0, 0)]);
    ok(
        &mut e,
        3,
        Command::SetInputMappings {
            mappings: vec![InputMapping {
                id: MappingId(2),
                device: "pad".into(),
                message: InputMessage::MidiCc {
                    channel: 0,
                    controller: 2,
                },
                target: InputTarget::Widget { id: WidgetId(2) },
            }],
        },
    );
    duplicate(&mut e, &[1], 1, (110, 0), DuplicateStep::None).unwrap();
    assert_eq!(console(&e)[1].id, WidgetId(2));
    assert!(e.show().input_mappings.is_empty(), "the copy starts bare");
}

#[test]
fn next_channel_runs_out_at_the_last_channel_of_the_fixture() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![fader_on(1, DIM1, 0)]);
    assert!(duplicate(&mut e, &[1], 1, (80, 0), DuplicateStep::NextChannel).is_err());
    assert_eq!(ids(&e), vec![1]);
}

#[test]
fn next_channel_refuses_a_group_channel() {
    let mut e = engine_with_scenes();
    let mut w = fader_on(1, DIM1, 0);
    w.props.channel = Some(ChannelBinding::GroupChannel {
        group: G_DIMMERS,
        attribute: Attribute::Dimmer,
        index: 0,
    });
    set(&mut e, vec![w]);
    assert!(duplicate(&mut e, &[1], 1, (80, 0), DuplicateStep::NextChannel).is_err());
}

#[test]
fn next_member_takes_the_same_channel_of_the_next_fixture_of_the_group() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![fader_on(1, SPOT1, 8)]);
    duplicate(
        &mut e,
        &[1],
        1,
        (80, 0),
        DuplicateStep::NextMember { group: G_SPOTS },
    )
    .unwrap();
    assert_eq!(
        bindings(&e)[1],
        Some(ChannelBinding::FixtureChannel {
            fixture: SPOT2,
            channel: 8
        })
    );
    assert_eq!(console(&e)[1].props.label, "Spot 2 · Dimmer");
    // No third spot, and a fixture outside the group.
    assert!(duplicate(
        &mut e,
        &[2],
        1,
        (80, 0),
        DuplicateStep::NextMember { group: G_SPOTS }
    )
    .is_err());
    set(&mut e, vec![fader_on(1, DIM1, 0)]);
    assert!(duplicate(
        &mut e,
        &[1],
        1,
        (80, 0),
        DuplicateStep::NextMember { group: G_SPOTS }
    )
    .is_err());
}

#[test]
fn only_the_selected_widgets_step_never_their_children() {
    let mut e = engine_with_scenes();
    let mut inner = function_button(2, 1, "Red");
    inner.props.x = 5;
    let mut outer = frame(1, 0, 0, vec![inner]);
    outer.function = None;
    set(&mut e, vec![outer]);
    duplicate(&mut e, &[1], 1, (0, 400), DuplicateStep::NextFunction).unwrap();
    assert_eq!(console(&e)[1].children[0].function, Some(FunctionId(1)));
}

// -------------------------------------------------------- ReparentWidgets

fn reparent(
    e: &mut Engine,
    ids: &[u32],
    parent: Option<u32>,
    page: u16,
    at: (i32, i32),
) -> Result<CommandOutcome, CommandError> {
    e.apply(
        2,
        ui(
            0,
            Command::ReparentWidgets {
                ids: ids.iter().map(|i| WidgetId(*i)).collect(),
                parent: parent.map(WidgetId),
                page,
                x: at.0,
                y: at.1,
            },
        ),
    )
    .result
}

#[test]
fn widgets_move_into_a_frame_keeping_ids_mappings_and_layout() {
    let mut e = engine_with_scenes();
    set(
        &mut e,
        vec![
            frame(1, 0, 0, vec![]),
            button(2, 300, 300),
            button(3, 340, 320),
        ],
    );
    reparent(&mut e, &[2, 3], Some(1), 1, (10, 24)).unwrap();
    let c = console(&e);
    assert_eq!(c.len(), 1);
    let kids = &c[0].children;
    assert_eq!(kids.iter().map(|w| w.id.0).collect::<Vec<_>>(), vec![2, 3]);
    // The block keeps its shape, its top left at the given place, on that page.
    assert_eq!(
        kids.iter().map(pos).collect::<Vec<_>>(),
        vec![(10, 24), (50, 44)]
    );
    assert!(kids.iter().all(|w| w.props.page == 1));
    ok(&mut e, 3, Command::Undo);
    assert_eq!(console(&e).len(), 3);
}

#[test]
fn widgets_move_out_of_a_frame_onto_the_console() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![frame(1, 0, 0, vec![button(2, 10, 24)])]);
    reparent(&mut e, &[2], None, 0, (50, 60)).unwrap();
    let c = console(&e);
    assert_eq!(c.iter().map(|w| w.id.0).collect::<Vec<_>>(), vec![1, 2]);
    assert!(c[0].children.is_empty());
    assert_eq!(pos(&c[1]), (50, 60));
}

#[test]
fn a_frame_moves_with_its_children_and_never_into_itself() {
    let mut e = engine_with_scenes();
    set(
        &mut e,
        vec![
            frame(1, 0, 0, vec![frame(2, 10, 24, vec![button(3, 10, 24)])]),
            frame(4, 500, 0, vec![]),
        ],
    );
    // Into itself or into what it holds: refused, nothing changes.
    for target in [1, 2] {
        assert!(matches!(
            reparent(&mut e, &[1], Some(target), 0, (0, 0)).unwrap_err(),
            CommandError::InvalidValue { .. }
        ));
    }
    reparent(&mut e, &[2], Some(4), 0, (10, 24)).unwrap();
    let c = console(&e);
    assert!(c[0].children.is_empty());
    assert_eq!(c[1].children[0].id, WidgetId(2));
    assert_eq!(c[1].children[0].children[0].id, WidgetId(3));
}

#[test]
fn reparenting_checks_the_target_and_the_widgets() {
    let mut e = engine_with_scenes();
    set(&mut e, vec![frame(1, 0, 0, vec![]), button(2, 0, 0)]);
    // Not a frame, unknown, page the frame does not have, none to move.
    assert!(reparent(&mut e, &[1], Some(2), 0, (0, 0)).is_err());
    assert!(matches!(
        reparent(&mut e, &[2], Some(99), 0, (0, 0)).unwrap_err(),
        CommandError::NotFound { .. }
    ));
    assert!(reparent(&mut e, &[2], Some(1), 5, (0, 0)).is_err());
    assert!(reparent(&mut e, &[2], None, 3, (0, 0)).is_err());
    assert!(reparent(&mut e, &[], None, 0, (0, 0)).is_err());
    assert!(matches!(
        reparent(&mut e, &[99], None, 0, (0, 0)).unwrap_err(),
        CommandError::NotFound { .. }
    ));
    assert_eq!(console(&e).len(), 2);
}

#[test]
fn reparenting_keeps_the_input_mappings() {
    let mut show = test_show();
    show.virtual_console.widgets = vec![frame(1, 0, 0, vec![]), button(2, 0, 0)];
    show.input_mappings = vec![InputMapping {
        id: MappingId(1),
        device: "pad".into(),
        message: InputMessage::MidiCc {
            channel: 0,
            controller: 1,
        },
        target: InputTarget::Widget { id: WidgetId(2) },
    }];
    let mut e = engine(show);
    reparent(&mut e, &[2], Some(1), 0, (10, 24)).unwrap();
    assert_eq!(e.show().input_mappings.len(), 1);
}
