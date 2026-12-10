//! The raw channel layer: DMX bytes set directly, over every other layer, by
//! the Simple Desk and by the channel faders of the console. The last one to
//! touch a byte holds it. Everything here is allocation-free.

use klight_model::{WidgetId, UNIVERSE_SIZE};

use crate::frame::DmxFrame;

/// How a held byte stands to the other byte of a 16-bit channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A byte on its own.
    Whole,
    /// The coarse byte of a pair moved as one value.
    High { low: u16 },
    /// The fine byte of such a pair.
    Low { high: u16 },
}

/// A release under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Release {
    pub start_us: u64,
    /// Never zero.
    pub len_us: u64,
}

impl Release {
    fn elapsed(&self, now_us: u64) -> u64 {
        now_us.saturating_sub(self.start_us).min(self.len_us)
    }

    /// How far the release is, 0..=1.
    pub fn progress(&self, now_us: u64) -> f32 {
        (self.elapsed(now_us) as f64 / self.len_us.max(1) as f64) as f32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawChannel {
    /// `None`: free.
    pub value: Option<u8>,
    /// The channel fader holding it (`None`: the Simple Desk).
    pub by: Option<WidgetId>,
    pub part: Part,
    pub release: Option<Release>,
}

impl RawChannel {
    pub const FREE: RawChannel = RawChannel {
        value: None,
        by: None,
        part: Part::Whole,
        release: None,
    };

    fn held(value: u8, by: Option<WidgetId>, part: Part) -> Self {
        Self {
            value: Some(value),
            by,
            part,
            release: None,
        }
    }

    /// The fader that holds it and is not giving it back.
    pub fn holder(&self) -> Option<WidgetId> {
        match (self.value, self.release) {
            (Some(_), None) => self.by,
            _ => None,
        }
    }
}

pub type RawUniverse = [RawChannel; UNIVERSE_SIZE];

/// A universe with every channel free.
pub fn free_universe() -> RawUniverse {
    [RawChannel::FREE; UNIVERSE_SIZE]
}

fn partner(part: Part) -> Option<u16> {
    match part {
        Part::Whole => None,
        Part::High { low } => Some(low),
        Part::Low { high } => Some(high),
    }
}

/// Leaves both bytes of the pair `address` belongs to on their own.
fn unpair(raw: &mut RawUniverse, address: usize) {
    let Some(ch) = raw.get_mut(address) else {
        return;
    };
    let other = partner(ch.part);
    ch.part = Part::Whole;
    if let Some(o) = other.and_then(|o| raw.get_mut(usize::from(o))) {
        o.part = Part::Whole;
    }
}

fn put(raw: &mut RawUniverse, address: usize, channel: RawChannel) {
    unpair(raw, address);
    if let Some(slot) = raw.get_mut(address) {
        *slot = channel;
    }
}

/// The Simple Desk sets or releases one byte (0-based address). Releasing a
/// byte of a 16-bit channel a fader holds releases the whole channel.
pub fn set_desk(raw: &mut RawUniverse, address: usize, value: Option<u8>) {
    match value {
        Some(v) => put(raw, address, RawChannel::held(v, None, Part::Whole)),
        None => {
            if let Some(other) = raw.get(address).and_then(|c| partner(c.part)) {
                put(raw, usize::from(other), RawChannel::FREE);
            }
            put(raw, address, RawChannel::FREE);
        }
    }
}

/// A fader takes one byte.
pub fn take_byte(raw: &mut RawUniverse, address: u16, value: u8, by: WidgetId) {
    put(
        raw,
        usize::from(address),
        RawChannel::held(value, Some(by), Part::Whole),
    );
}

/// A fader takes a 16-bit channel.
pub fn take_pair(raw: &mut RawUniverse, high: u16, low: u16, value: u16, by: WidgetId) {
    let [h, l] = value.to_be_bytes();
    put(
        raw,
        usize::from(high),
        RawChannel::held(h, Some(by), Part::Whole),
    );
    put(
        raw,
        usize::from(low),
        RawChannel::held(l, Some(by), Part::Whole),
    );
    join(raw, high, low);
}

/// Makes two held bytes one 16-bit value.
pub fn join(raw: &mut RawUniverse, high: u16, low: u16) {
    if high == low || usize::from(high.max(low)) >= UNIVERSE_SIZE {
        return;
    }
    if let Some(c) = raw.get_mut(usize::from(high)) {
        c.part = Part::High { low };
    }
    if let Some(c) = raw.get_mut(usize::from(low)) {
        c.part = Part::Low { high };
    }
}

/// Gives back the bytes `widget` holds: at once with no time, else over
/// `len_us`. A release already under way goes on as it is.
pub fn release(raw: &mut RawUniverse, widget: WidgetId, now_us: u64, len_us: u64) {
    for address in 0..UNIVERSE_SIZE {
        if raw.get(address).and_then(RawChannel::holder) != Some(widget) {
            continue;
        }
        if len_us == 0 {
            put(raw, address, RawChannel::FREE);
        } else if let Some(c) = raw.get_mut(address) {
            c.release = Some(Release {
                start_us: now_us,
                len_us,
            });
        }
    }
}

/// Frees every byte `widget` holds or is giving back, at once.
pub fn forget(raw: &mut RawUniverse, widget: WidgetId) {
    for address in 0..UNIVERSE_SIZE {
        if raw.get(address).is_some_and(|c| c.by == Some(widget)) {
            put(raw, address, RawChannel::FREE);
        }
    }
}

/// Frees every byte except those held by the faders in `kept`.
pub fn clear_keeping(raw: &mut RawUniverse, kept: &std::collections::BTreeSet<WidgetId>) {
    if kept.is_empty() {
        *raw = free_universe();
        return;
    }
    for address in 0..UNIVERSE_SIZE {
        let keep = raw
            .get(address)
            .and_then(|c| c.by)
            .is_some_and(|w| kept.contains(&w));
        if !keep {
            put(raw, address, RawChannel::FREE);
        }
    }
}

/// Frees the bytes whose release is over; true if any was.
pub fn expire(raw: &mut RawUniverse, now_us: u64) -> bool {
    let mut any = false;
    for address in 0..UNIVERSE_SIZE {
        let over = raw
            .get(address)
            .and_then(|c| c.release)
            .is_some_and(|r| r.elapsed(now_us) >= r.len_us);
        if over {
            put(raw, address, RawChannel::FREE);
            any = true;
        }
    }
    any
}

/// `held` on its way to `below`.
fn towards(held: u16, below: u16, release: Option<Release>, now_us: u64) -> u16 {
    let Some(r) = release else {
        return held;
    };
    let delta = i128::from(below) - i128::from(held);
    let step = delta * i128::from(r.elapsed(now_us)) / i128::from(r.len_us.max(1));
    u16::try_from(i128::from(held) + step).unwrap_or(below)
}

/// What grand master and blackout do to a raw desk value on an address.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AddressClass {
    /// Nothing.
    #[default]
    Plain,
    /// Intensity: scaled by the grand master, zeroed by blackout.
    Intensity,
    /// A shared dimmer channel (SPEC §7.4): its bytes are not levels, so the
    /// grand master leaves them alone, but blackout and a grand master at
    /// zero close it (`dark`).
    SharedDimmer { dark: u8 },
}

fn mastered(value: u16, grand_master: u16, blackout: bool) -> u16 {
    if blackout {
        return 0;
    }
    u16::try_from((u32::from(value) * u32::from(grand_master) + 32767) / 65535).unwrap_or(u16::MAX)
}

/// Raw channels override the merged output; intensity addresses stay subject
/// to grand master and blackout, and shared dimmer channels close on blackout.
/// A channel being released moves from its value to what the frame has below
/// it.
pub fn apply_raw_channels(
    raw: &[RawUniverse],
    classes: &[[AddressClass; UNIVERSE_SIZE]],
    grand_master: u16,
    blackout: bool,
    now_us: u64,
    frames: &mut [DmxFrame],
) {
    for (u, (r, frame)) in raw.iter().zip(frames.iter_mut()).enumerate() {
        let class = classes.get(u);
        for (i, ch) in r.iter().enumerate() {
            let Some(v) = ch.value else {
                continue;
            };
            let low = match ch.part {
                Part::Low { .. } => continue,
                Part::Whole => None,
                Part::High { low } => Some(usize::from(low)),
            };
            let class = class.and_then(|c| c.get(i)).copied().unwrap_or_default();
            let below_high = frame.get(i).copied().unwrap_or(0);
            let (held, below) = match low {
                None => (u16::from(v), u16::from(below_high)),
                Some(l) => {
                    let fine = r.get(l).and_then(|c| c.value).unwrap_or(0);
                    let below_low = frame.get(l).copied().unwrap_or(0);
                    (
                        u16::from_be_bytes([v, fine]),
                        u16::from_be_bytes([below_high, below_low]),
                    )
                }
            };
            let held = match class {
                AddressClass::Plain => held,
                AddressClass::Intensity => mastered(held, grand_master, blackout),
                AddressClass::SharedDimmer { dark } => {
                    if blackout || grand_master == 0 {
                        // Same layout as `held`: the byte alone, or the high
                        // byte of a 16-bit pair.
                        match low {
                            None => u16::from(dark),
                            Some(_) => u16::from_be_bytes([dark, 0]),
                        }
                    } else {
                        held
                    }
                }
            };
            let out = towards(held, below, ch.release, now_us);
            let [high_byte, low_byte] = out.to_be_bytes();
            if let Some(b) = frame.get_mut(i) {
                *b = if low.is_some() { high_byte } else { low_byte };
            }
            if let Some(b) = low.and_then(|l| frame.get_mut(l)) {
                *b = low_byte;
            }
        }
    }
}
