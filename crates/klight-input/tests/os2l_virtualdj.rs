//! What VirtualDJ really sends, recorded from it (SPEC §10.3):
//!
//! - `os2l_button "x"`, once it has been told the light of `x`, is a switch:
//!   each press sends the opposite of the last feedback, a release nothing, or
//!   with `while_pressed` the opposite of the press. While it was told nothing,
//!   it sends `on` when pressed and `off` when released.
//! - It applies the feedback late: pressed fast, it sends the state it was told
//!   before.
//! - `os2l_cmd 1 on while_pressed` sends 100 at each press and nothing at the
//!   release.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use klight_input::os2l::{parse, Message};
use klight_input::{ButtonFeedback, FeedbackTime, InputEvent, Mapper};
use klight_model::input_map::{InputMapping, InputMessage, InputTarget};
use klight_model::vc::{ButtonAction, Widget, WidgetKind, WidgetProps};
use klight_model::*;

const W: WidgetId = WidgetId(1);
const F: FunctionId = FunctionId(1);
const DEVICE: &str = "VirtualDJ";

fn show(action: ButtonAction, mappings: &[(InputMessage, InputTarget)]) -> Show {
    let mut show = Show::new("t");
    show.virtual_console.widgets = vec![Widget {
        id: W,
        kind: WidgetKind::Button { action },
        props: WidgetProps::default(),
        function: Some(F),
        children: Vec::new(),
    }];
    show.input_mappings = mappings
        .iter()
        .enumerate()
        .map(|(i, (message, target))| InputMapping {
            id: MappingId(i as u32 + 1),
            device: DEVICE.into(),
            message: message.clone(),
            target: target.clone(),
        })
        .collect();
    show
}

fn dark() -> InputMessage {
    InputMessage::Os2lButton {
        name: "blackout".into(),
        page: String::new(),
    }
}

fn one() -> InputMessage {
    InputMessage::Os2lCmd { id: 1 }
}

/// The engine, as far as these controls go: what the commands change in the
/// state the mapper and the feedback see.
fn apply(rt: &mut RuntimeSnapshot, show: &Show, commands: &[Command]) {
    for c in commands {
        rt.seq += 1;
        match c {
            Command::ToggleBlackout => rt.state.blackout = !rt.state.blackout,
            Command::WidgetPress { id } | Command::WidgetRelease { id } => {
                let press = matches!(c, Command::WidgetPress { .. });
                let WidgetKind::Button { action } = show.virtual_console.find(*id).unwrap().kind
                else {
                    panic!("not a button");
                };
                let running = !rt.state.active.is_empty();
                let run = match action {
                    ButtonAction::Toggle if press => !running,
                    ButtonAction::Flash => press,
                    ButtonAction::Blackout if press => {
                        rt.state.blackout = !rt.state.blackout;
                        running
                    }
                    _ => running,
                };
                rt.state.active = run
                    .then(|| ActiveFunction {
                        id: F,
                        level: 1.0,
                        position: None,
                        paused: false,
                        speed: 1.0,
                        playing: Vec::new(),
                        shuffle: None,
                        pending: false,
                    })
                    .into_iter()
                    .collect();
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}

/// VirtualDJ with KLight on the other end.
struct Dj {
    show: Show,
    rt: RuntimeSnapshot,
    mapper: Mapper,
    feedback: ButtonFeedback,
    /// The last light VirtualDJ was told for its button.
    told: Option<bool>,
}

impl Dj {
    fn connect(show: Show) -> Self {
        let mut dj = Self {
            show,
            rt: RuntimeSnapshot::default(),
            mapper: Mapper::new(),
            feedback: ButtonFeedback::default(),
            told: None,
        };
        dj.listen();
        dj
    }

    fn listen(&mut self) {
        for _ in 0..8 {
            let time = FeedbackTime::default();
            for light in self.feedback.update(&self.show, &self.rt, DEVICE, time) {
                self.mapper.light_told(DEVICE, light.message());
                self.told = Some(light.on);
            }
        }
    }

    fn send(&mut self, wire: &str) -> Vec<Command> {
        let message: Message = parse(wire.as_bytes()).unwrap();
        let event: InputEvent = message.into_event().unwrap();
        if let Some((m @ InputMessage::Os2lButton { .. }, _)) = event.key_value() {
            self.feedback.touched(m);
        }
        let commands = self.mapper.translate(&self.show, &self.rt, DEVICE, &event);
        apply(&mut self.rt, &self.show, &commands);
        self.listen();
        commands
    }

    fn button(&mut self, on: bool) -> Vec<Command> {
        let state = if on { "on" } else { "off" };
        self.send(&format!(
            r#"{{"evt":"btn","name":"blackout","state":"{state}"}}"#
        ))
    }

    /// A press of the pad: a switch once told its light, else `on` now and
    /// `off` at the release.
    fn press_pad(&mut self) {
        match self.told {
            Some(on) => {
                self.button(!on);
            }
            None => {
                self.button(true);
                self.button(false);
            }
        }
    }

    fn cmd_pad(&mut self) {
        self.send(r#"{"evt":"cmd","id":1,"param":100.0}"#);
    }

    fn running(&self) -> bool {
        !self.rt.state.active.is_empty()
    }
}

/// The bug: the second press sent `off`, taken for a release, so nothing ever
/// turned off again.
#[test]
fn every_press_of_a_pad_switches_the_blackout() {
    let show = show(ButtonAction::Toggle, &[(dark(), InputTarget::Blackout)]);
    let mut dj = Dj::connect(show);
    assert_eq!(dj.told, Some(false));
    for n in 1..=5 {
        dj.press_pad();
        assert_eq!(dj.rt.state.blackout, n % 2 == 1, "press {n}");
        assert_eq!(dj.told, Some(dj.rt.state.blackout), "press {n}");
    }
}

#[test]
fn every_press_of_a_pad_switches_a_toggle_widget() {
    for action in [ButtonAction::Toggle, ButtonAction::Blackout] {
        let show = show(action, &[(dark(), InputTarget::Widget { id: W })]);
        let mut dj = Dj::connect(show);
        for n in 1..=4 {
            dj.press_pad();
            let lit = match action {
                ButtonAction::Blackout => dj.rt.state.blackout,
                _ => dj.running(),
            };
            assert_eq!(lit, n % 2 == 1, "{action:?}, press {n}");
        }
    }
}

/// Recorded from a `while_pressed` pad pressed fast, as pairs of press and
/// release. VirtualDJ applies the feedback late: from the sixth pair on, some
/// presses send the state it was told before (`off` with nothing on). Taking
/// the states literally left the widget on after the last release, and from
/// then on the pad worked backwards.
const FAST_PRESSES: [(bool, bool); 8] = [
    (true, false),
    (true, false),
    (true, false),
    (true, false),
    (true, false),
    (false, true),
    (true, false),
    (false, true),
];

#[test]
fn a_held_pad_pressed_fast_never_gets_stuck() {
    for target in [InputTarget::Widget { id: W }, InputTarget::Blackout] {
        let show = show(ButtonAction::Toggle, &[(dark(), target.clone())]);
        let mut dj = Dj::connect(show);
        for (n, (press, release)) in FAST_PRESSES.into_iter().enumerate() {
            let on = |dj: &Dj| match target {
                InputTarget::Blackout => dj.rt.state.blackout,
                _ => dj.running(),
            };
            dj.button(press);
            assert!(on(&dj), "{target:?}: press {n}");
            dj.button(release);
            assert!(!on(&dj), "{target:?}: release {n}");
        }
        assert_eq!(dj.told, Some(false));
    }
}

/// A flash is told no light, so that VirtualDJ keeps sending the press and the
/// release: it flashes.
#[test]
fn a_pad_on_a_flash_widget_flashes() {
    let show = show(
        ButtonAction::Flash,
        &[(dark(), InputTarget::Widget { id: W })],
    );
    let mut dj = Dj::connect(show);
    assert_eq!(dj.told, None);
    for _ in 0..3 {
        dj.button(true);
        assert!(dj.running());
        dj.button(false);
        assert!(!dj.running());
        assert_eq!(dj.told, None);
    }
}

/// A pad VirtualDJ had already made a switch (the name was told a light
/// before) still turns a flash on and off.
#[test]
fn a_switch_on_a_flash_widget_turns_it_on_and_off() {
    let show = show(
        ButtonAction::Flash,
        &[(dark(), InputTarget::Widget { id: W })],
    );
    let mut dj = Dj::connect(show);
    dj.button(true);
    assert!(dj.running());
    // Nothing at the release; the next press sends the opposite.
    dj.button(false);
    assert!(!dj.running());
}

#[test]
fn every_press_of_a_command_pad_switches_a_toggle_widget() {
    let show = show(
        ButtonAction::Toggle,
        &[(one(), InputTarget::Widget { id: W })],
    );
    let mut dj = Dj::connect(show);
    for n in 1..=4 {
        dj.cmd_pad();
        assert_eq!(dj.running(), n % 2 == 1, "press {n}");
    }
}

#[test]
fn a_command_pad_on_a_release_key_releases_a_position_pad() {
    let mut show = show(
        ButtonAction::Toggle,
        &[(one(), InputTarget::FaderRelease { fader: W })],
    );
    show.virtual_console.widgets[0] = Widget {
        id: W,
        kind: WidgetKind::XyPad,
        props: WidgetProps {
            group: Some(GroupId(1)),
            ..WidgetProps::default()
        },
        function: None,
        children: Vec::new(),
    };
    let message: Message = parse(br#"{"evt":"cmd","id":1,"param":100.0}"#).unwrap();
    let event = message.into_event().unwrap();
    let rt = RuntimeSnapshot::default();
    assert_eq!(
        Mapper::new().translate(&show, &rt, DEVICE, &event),
        vec![Command::ReleaseWidgetChannels { widget: W }]
    );
}

#[test]
fn every_press_of_a_command_pad_switches_the_blackout() {
    let show = show(ButtonAction::Toggle, &[(one(), InputTarget::Blackout)]);
    let mut dj = Dj::connect(show);
    for n in 1..=4 {
        dj.cmd_pad();
        assert_eq!(dj.rt.state.blackout, n % 2 == 1, "press {n}");
    }
}

/// No release ever comes: the next press ends the flash.
#[test]
fn a_command_pad_on_a_flash_widget_turns_it_on_and_off() {
    let show = show(
        ButtonAction::Flash,
        &[(one(), InputTarget::Widget { id: W })],
    );
    let mut dj = Dj::connect(show);
    for n in 1..=4 {
        dj.cmd_pad();
        assert_eq!(dj.running(), n % 2 == 1, "press {n}");
    }
}

/// A button VirtualDJ was told nothing about says `on` and then `off` at one
/// hit: what it switches is switched once, whatever else it drives.
#[test]
fn a_pad_told_no_light_acts_once_a_hit() {
    let flash_first = show(
        ButtonAction::Flash,
        &[
            (dark(), InputTarget::Widget { id: W }),
            (dark(), InputTarget::Blackout),
        ],
    );
    let mut dj = Dj::connect(flash_first);
    for n in 1..=3 {
        dj.press_pad();
        assert_eq!(dj.told, None);
        assert_eq!(dj.rt.state.blackout, n % 2 == 1, "hit {n}");
    }
}

/// Messages that arrive together are decided before the engine applied the
/// first: each still switches.
#[test]
fn messages_that_arrive_together_each_switch() {
    let rt = RuntimeSnapshot::default();
    let mut dj_show = show(
        ButtonAction::Toggle,
        &[
            (dark(), InputTarget::Blackout),
            (
                one(),
                InputTarget::Animation {
                    widget: W,
                    control: AnimationControl::StartStop,
                },
            ),
        ],
    );
    dj_show.virtual_console.widgets[0].kind = WidgetKind::Animation;
    dj_show.functions.push(Function {
        id: F,
        folder: None,
        name: "wave".into(),
        kind: FunctionKind::MatrixEffect(MatrixEffect {
            group: GroupId(1),
            algorithm: MatrixAlgorithm::Rainbow { spread: 1.0 },
            step: TimeValue::Beats(4.0),
            direction: function::Direction::Forward,
            axis: function::MatrixAxis::Horizontal,
            controls: function::MatrixControls::Color,
            run_mode: function::RunMode::Loop,
            fade_in: TimeValue::ZERO,
            fade_out: TimeValue::ZERO,
        }),
    });
    let mut m = Mapper::new();
    m.light_told(DEVICE, dark());
    for on in [true, false] {
        let event = InputEvent::Os2lButton {
            name: "blackout".into(),
            page: String::new(),
            on,
        };
        assert_eq!(
            m.translate(&dj_show, &rt, DEVICE, &event),
            vec![Command::ToggleBlackout]
        );
        let event = InputEvent::Os2lCmd { id: 1, value: 1.0 };
        assert_eq!(
            m.translate(&dj_show, &rt, DEVICE, &event),
            vec![Command::ToggleFunction { id: F }]
        );
    }
}

#[test]
fn one_shot_actions_act_on_every_message_of_a_switch() {
    let show = show(ButtonAction::Toggle, &[(dark(), InputTarget::TapTempo)]);
    let mut m = Mapper::new();
    m.light_told(DEVICE, dark());
    let rt = RuntimeSnapshot::default();
    for on in [true, false, false, true, true] {
        let event = InputEvent::Os2lButton {
            name: "blackout".into(),
            page: String::new(),
            on,
        };
        assert_eq!(
            m.translate(&show, &rt, DEVICE, &event),
            vec![Command::TapTempo]
        );
    }
}

/// The software goes away: what it holds is let go, and nothing is switched.
#[test]
fn a_lost_connection_releases_flashes_and_switches_nothing() {
    let gone = |message: InputMessage| InputEvent::Gone(message);
    for (control, press) in [
        (
            dark(),
            InputEvent::Os2lButton {
                name: "blackout".into(),
                page: String::new(),
                on: true,
            },
        ),
        (one(), InputEvent::Os2lCmd { id: 1, value: 1.0 }),
    ] {
        let rt = RuntimeSnapshot::default();
        let flash = show(
            ButtonAction::Flash,
            &[(control.clone(), InputTarget::Widget { id: W })],
        );
        let mut m = Mapper::new();
        m.translate(&flash, &rt, DEVICE, &press);
        assert_eq!(
            m.translate(&flash, &rt, DEVICE, &gone(control.clone())),
            vec![Command::WidgetRelease { id: W }]
        );

        // A toggle that is on stays on: letting go of it switches nothing.
        let mut lit = RuntimeSnapshot::default();
        lit.state.blackout = true;
        let toggle = show(
            ButtonAction::Toggle,
            &[
                (control.clone(), InputTarget::Blackout),
                (control.clone(), InputTarget::TapTempo),
            ],
        );
        let mut m = Mapper::new();
        m.translate(&toggle, &rt, DEVICE, &press);
        assert_eq!(m.translate(&toggle, &lit, DEVICE, &gone(control)), vec![]);
    }
}

/// A command sends no release: the next press ends the flash it holds, also
/// when the page of its widget is not showing any more.
#[test]
fn the_next_command_press_releases_a_flash_on_a_hidden_page() {
    const FRAME: WidgetId = WidgetId(10);
    const OTHER: WidgetId = WidgetId(2);
    let mut s = show(
        ButtonAction::Flash,
        &[(one(), InputTarget::Widget { id: W })],
    );
    let first = s.virtual_console.widgets.remove(0);
    s.virtual_console.widgets = vec![Widget {
        id: FRAME,
        kind: WidgetKind::Frame {
            pages: 3,
            circular: false,
            page_names: Vec::new(),
        },
        props: WidgetProps::default(),
        function: None,
        children: vec![
            first.clone(),
            // The same pad flashes another widget on the third page.
            Widget {
                id: OTHER,
                props: WidgetProps {
                    page: 2,
                    ..WidgetProps::default()
                },
                ..first
            },
        ],
    }];
    s.input_mappings.push(InputMapping {
        id: MappingId(2),
        device: DEVICE.into(),
        message: one(),
        target: InputTarget::Widget { id: OTHER },
    });
    let mut m = Mapper::new();
    let mut rt = RuntimeSnapshot::default();
    let mut press_on = |page: u16| {
        rt.seq += 1;
        rt.state.frame_pages = vec![vc::FramePage { frame: FRAME, page }];
        let event = InputEvent::Os2lCmd { id: 1, value: 1.0 };
        m.translate(&s, &rt, DEVICE, &event)
    };
    assert_eq!(press_on(0), vec![Command::WidgetPress { id: W }]);
    assert_eq!(press_on(1), vec![Command::WidgetRelease { id: W }]);
    // Nothing is held, and nothing is visible.
    assert_eq!(press_on(1), vec![]);
    // On another page the press ends the last flash and starts its own.
    assert_eq!(press_on(0), vec![Command::WidgetPress { id: W }]);
    assert_eq!(
        press_on(2),
        vec![
            Command::WidgetRelease { id: W },
            Command::WidgetPress { id: OTHER }
        ]
    );
}

/// A light would make a switch of a button that also flashes, whatever the
/// order of its mappings: it is told none, and flashes while held.
#[test]
fn a_pad_that_also_flashes_is_told_no_light() {
    let flash_second = show(
        ButtonAction::Flash,
        &[
            (dark(), InputTarget::Blackout),
            (dark(), InputTarget::Widget { id: W }),
        ],
    );
    let mut dj = Dj::connect(flash_second);
    for n in 1..=3 {
        assert_eq!(dj.told, None);
        dj.button(true);
        assert!(dj.running(), "hit {n}");
        dj.button(false);
        assert!(!dj.running(), "hit {n}");
        assert_eq!(dj.rt.state.blackout, n % 2 == 1, "hit {n}");
    }
}
