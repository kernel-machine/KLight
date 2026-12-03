//! Learn in the sandbox (SPEC §8.5, §10): the controllers keep driving the
//! live, so the control being learned must not move it. Once the learn has
//! caught a control, every message of that control is held back from the
//! live until the learn is confirmed or cancelled.

use klight_model::input_map::InputMessage;

/// A control that has not moved for this long is let go once the learn ended:
/// someone mapping a fader is still moving it when the mapping is saved.
pub const QUIET_US: u64 = 1_000_000;
/// A learn that never ended (the page hung with its socket still open)
/// releases the control after it has been still for this long, so a fader of
/// the live is not dead for the rest of the show.
pub const SAFETY_US: u64 = 60_000_000;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LearnHold {
    /// A sandbox learn is going on.
    active: bool,
    /// The control the learn caught, and when it last sent (µs).
    held: Option<(String, InputMessage, u64)>,
    /// The learn ended: the control is let go once it has been still.
    ended: bool,
}

impl LearnHold {
    /// A learn in the sandbox starts: nothing is held until it catches a
    /// control.
    pub fn begin(&mut self) {
        self.active = true;
        self.held = None;
        self.ended = false;
    }

    /// The learn caught this control at `now_us` (a no-op outside a sandbox
    /// learn).
    pub fn caught(&mut self, device: &str, message: &InputMessage, now_us: u64) {
        if self.active {
            self.held = Some((device.to_owned(), message.clone(), now_us));
        }
    }

    /// Whether a message of this control must not reach the live. A held
    /// control that sends keeps being held: it is still moving.
    pub fn holds(&mut self, device: &str, message: &InputMessage, now_us: u64) -> bool {
        match self.held.as_mut() {
            Some((d, m, last)) if d == device && m == message => {
                *last = now_us;
                true
            }
            _ => false,
        }
    }

    /// The control to let go of, if it has been still long enough: after the
    /// learn ended, `QUIET_US`; with no end in sight, `SAFETY_US`. The caller
    /// makes its next message catch the live value (soft takeover, §10)
    /// instead of jumping to it.
    pub fn poll(&mut self, now_us: u64) -> Option<(String, InputMessage)> {
        let (.., last) = self.held.as_ref()?;
        let still = now_us.saturating_sub(*last);
        let limit = if self.ended { QUIET_US } else { SAFETY_US };
        if still < limit {
            return None;
        }
        let (device, message, _) = self.held.take()?;
        self.active = false;
        self.ended = false;
        Some((device, message))
    }

    /// The learn was confirmed or cancelled. A control that was caught stays
    /// held until it has been still ([`Self::poll`]); with none caught the
    /// learn is over at once.
    pub fn end(&mut self) {
        if self.held.is_some() {
            self.ended = true;
        } else {
            self.active = false;
            self.ended = false;
        }
    }

    /// A learn is going on, or its control is not yet let go.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// A control is waiting for the learn to be confirmed or cancelled (not
    /// yet ended).
    pub fn is_learning(&self) -> bool {
        self.active && !self.ended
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
    fn holds_only_the_caught_control() {
        let mut h = LearnHold::default();
        h.caught("pad", &cc(1), 0);
        assert!(!h.holds("pad", &cc(1), 0), "no sandbox learn: nothing held");
        h.begin();
        assert!(!h.holds("pad", &cc(1), 0), "nothing caught yet");
        h.caught("pad", &cc(1), 0);
        assert!(h.holds("pad", &cc(1), 10));
        assert!(!h.holds("pad", &cc(2), 10));
        assert!(!h.holds("other", &cc(1), 10));
    }

    #[test]
    fn the_control_is_held_until_it_has_been_still_after_the_end() {
        let mut h = LearnHold::default();
        h.begin();
        h.caught("pad", &cc(1), 0);
        h.end();
        // Still travelling: every message pushes the release back.
        assert!(h.holds("pad", &cc(1), 400_000));
        assert!(h.holds("pad", &cc(1), 1_200_000));
        assert_eq!(h.poll(1_900_000), None);
        assert!(h.is_active());
        // Still for a second: let go.
        assert_eq!(h.poll(2_200_000), Some(("pad".to_owned(), cc(1))));
        assert!(!h.holds("pad", &cc(1), 2_300_000));
        assert!(!h.is_active());
    }

    #[test]
    fn a_learn_that_caught_nothing_ends_at_once() {
        let mut h = LearnHold::default();
        h.begin();
        h.end();
        assert!(!h.is_active());
        assert_eq!(h.poll(u64::MAX), None);
    }

    #[test]
    fn a_learn_that_never_ends_lets_go_after_the_safety_time() {
        let mut h = LearnHold::default();
        h.begin();
        h.caught("pad", &cc(1), 0);
        assert_eq!(h.poll(SAFETY_US - 1), None);
        assert!(h.holds("pad", &cc(1), SAFETY_US - 1));
        assert_eq!(h.poll(SAFETY_US), None, "it moved a moment ago");
        assert!(h.poll(2 * SAFETY_US).is_some());
    }
}
