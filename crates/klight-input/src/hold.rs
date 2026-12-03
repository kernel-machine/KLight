//! Learn in the sandbox (SPEC §8.5, §10): the controllers keep driving the
//! live, so the control being learned must not move it. Once the learn has
//! caught a control, every message of that control is held back from the
//! live until the learn is confirmed or cancelled.

use klight_model::input_map::InputMessage;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LearnHold {
    /// A sandbox learn is going on.
    active: bool,
    /// The control the learn caught.
    held: Option<(String, InputMessage)>,
}

impl LearnHold {
    /// A learn in the sandbox starts: nothing is held until it catches a
    /// control.
    pub fn begin(&mut self) {
        self.active = true;
        self.held = None;
    }

    /// The learn caught this control (a no-op outside a sandbox learn).
    pub fn caught(&mut self, device: &str, message: &InputMessage) {
        if self.active {
            self.held = Some((device.to_owned(), message.clone()));
        }
    }

    /// Whether a message of this control must not reach the live.
    pub fn holds(&self, device: &str, message: &InputMessage) -> bool {
        self.held
            .as_ref()
            .is_some_and(|(d, m)| d == device && m == message)
    }

    /// The learn was confirmed or cancelled: the control is released.
    pub fn end(&mut self) {
        self.active = false;
        self.held = None;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cc(controller: u8) -> InputMessage {
        InputMessage::MidiCc {
            channel: 0,
            controller,
        }
    }

    #[test]
    fn holds_only_the_caught_control_until_the_learn_ends() {
        let mut h = LearnHold::default();
        h.caught("pad", &cc(1));
        assert!(!h.holds("pad", &cc(1)), "no sandbox learn: nothing held");
        h.begin();
        assert!(!h.holds("pad", &cc(1)), "nothing caught yet");
        h.caught("pad", &cc(1));
        assert!(h.holds("pad", &cc(1)));
        assert!(!h.holds("pad", &cc(2)));
        assert!(!h.holds("other", &cc(1)));
        h.end();
        assert!(!h.holds("pad", &cc(1)));
        assert!(!h.is_active());
    }
}
