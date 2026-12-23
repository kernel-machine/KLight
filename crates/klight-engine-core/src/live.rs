//! Live palettes: palettes applied to a group by console buttons (SPEC §7.6),
//! in their own layer between the effects and the programmer (§8.2).

use klight_model::vc::ButtonAction;
use klight_model::{
    GroupId, PaletteId, SceneValue, Show, Target, TimeValue, ValueSource, WidgetId,
};

use crate::compile::{CompiledShow, LogicalChannel, Merge};
use crate::playback::{lerp_u16, scale, Layer};

/// One channel a palette button writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteValue {
    pub channel: u32,
    pub value: u16,
}

/// What a palette button is made of in the show: a change to any of it
/// removes an applied button at once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaletteButtonKey {
    pub action: ButtonAction,
    pub palette: Option<PaletteId>,
    pub group: Option<GroupId>,
    pub fade: TimeValue,
}

/// A palette button resolved to the channels of its group.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledPaletteButton {
    pub widget: WidgetId,
    pub key: PaletteButtonKey,
    pub values: Vec<PaletteValue>,
    /// Why the button cannot be applied, if it cannot.
    pub error: Option<String>,
}

impl CompiledShow {
    pub fn palette_button(&self, widget: WidgetId) -> Option<&CompiledPaletteButton> {
        self.palette_buttons.iter().find(|b| b.widget == widget)
    }
}

/// Resolves every palette button of the console. Called once the fixtures are
/// compiled.
pub(crate) fn compile_palette_buttons(show: &Show, compiled: &mut CompiledShow) {
    let mut buttons = Vec::new();
    let mut warnings = Vec::new();
    show.virtual_console.for_each(&mut |w| {
        let klight_model::vc::WidgetKind::Button { action } = w.kind else {
            return;
        };
        if !action.is_palette() {
            return;
        }
        let p = &w.props;
        let key = PaletteButtonKey {
            action,
            palette: p.palette,
            group: p.group,
            fade: p.fade,
        };
        let (values, error) = match resolve(show, compiled, p.palette, p.group) {
            Ok((values, left)) => {
                warnings.extend(
                    left.into_iter()
                        .map(|e| format!("console button {}: {e}", w.id.0)),
                );
                (values, None)
            }
            Err((e, warn)) => {
                if warn {
                    warnings.push(format!("console button {}: {e}", w.id.0));
                }
                (Vec::new(), Some(e))
            }
        };
        buttons.push(CompiledPaletteButton {
            widget: w.id,
            key,
            values,
            error,
        });
    });
    compiled.palette_buttons = buttons;
    for w in warnings {
        compiled.warn(w);
    }
}

/// The values of `palette` on `group`, and what could not be played. The
/// error says whether it is worth a warning (not for a button still to be
/// set up).
#[allow(clippy::type_complexity)]
fn resolve(
    show: &Show,
    compiled: &CompiledShow,
    palette: Option<PaletteId>,
    group: Option<GroupId>,
) -> Result<(Vec<PaletteValue>, Vec<String>), (String, bool)> {
    let palette = palette.ok_or_else(|| ("the button has no palette".to_string(), false))?;
    let group = group.ok_or_else(|| ("the button has no group".to_string(), false))?;
    if show.palette(palette).is_none() {
        return Err((format!("palette {} does not exist", palette.0), true));
    }
    if show.group(group).is_none() {
        return Err((format!("group {} does not exist", group.0), true));
    }
    let value = SceneValue {
        target: Target::Group { id: group },
        value: ValueSource::Palette { id: palette },
    };
    let (entries, warnings) = compiled.resolve_values(show, &[value], &[]);
    let values = entries
        .iter()
        .map(|e| PaletteValue {
            channel: e.channel,
            value: e.value,
        })
        .collect();
    Ok((values, warnings))
}

/// A palette button that is applied, or fading out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LivePalette {
    pub widget: WidgetId,
    /// Applied (fading in or full), or fading out.
    pub applied: bool,
    /// The level when the current fade started.
    pub start: u16,
    pub since_us: u64,
    pub fade_us: u64,
}

impl LivePalette {
    /// How much of the palette is on stage (0 to full).
    pub fn level(&self, now_us: u64) -> u16 {
        if self.fade_us == 0 {
            return if self.applied { u16::MAX } else { 0 };
        }
        let elapsed = u128::from(now_us.saturating_sub(self.since_us));
        let step = elapsed * u128::from(u16::MAX) / u128::from(self.fade_us);
        let step = u16::try_from(step).unwrap_or(u16::MAX);
        if self.applied {
            self.start.saturating_add(step)
        } else {
            self.start.saturating_sub(step)
        }
    }

    /// Over: faded out completely.
    pub fn finished(&self, now_us: u64) -> bool {
        !self.applied && self.level(now_us) == 0
    }

    /// Starts fading towards `applied` from where it is.
    pub fn turn(&mut self, applied: bool, now_us: u64, fade_us: u64) {
        self.start = self.level(now_us);
        self.applied = applied;
        self.since_us = now_us;
        self.fade_us = fade_us;
    }
}

/// Renders the applied palettes into `out`, in the order they were pressed:
/// intensity HTP, every other channel LTP (the last one wins). Fadeable
/// channels fade from what is below, the others switch at once and stay until
/// the end of the fade out. A position with nothing below fades from where the
/// light is, and stays there when its palette is removed (SPEC §8.3).
/// `last_us` is the time of the tick before, which left the lights at `rest`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render(
    live: &[LivePalette],
    buttons: &[CompiledPaletteButton],
    now_us: u64,
    last_us: u64,
    channels: &[LogicalChannel],
    rest: &[u16],
    below: [&Layer; 2],
    out: &mut Layer,
) {
    out.clear();
    for l in live {
        let level = l.level(now_us);
        if l.finished(now_us) {
            continue;
        }
        let Some(b) = buttons.iter().find(|b| b.widget == l.widget) else {
            continue;
        };
        for v in &b.values {
            let ch = v.channel as usize;
            let Some(lc) = channels.get(ch) else {
                continue;
            };
            let value = match lc.merge {
                Merge::Htp => scale(v.value, level),
                Merge::Ltp if lc.fadeable => {
                    let under = out
                        .get(ch)
                        .or_else(|| below.iter().rev().find_map(|layer| layer.get(ch)));
                    match under {
                        None if lc.is_position() => {
                            if !l.applied {
                                continue;
                            }
                            // `rest` follows the fade: only the part of it
                            // since the last tick is left to do.
                            let at = rest.get(ch).copied().unwrap_or(lc.default);
                            let before = l.level(last_us);
                            let step = u64::from(level.saturating_sub(before));
                            let left = u64::from(u16::MAX - before);
                            lerp_u16(at, v.value, step, left)
                        }
                        _ => lerp_u16(
                            under.unwrap_or(lc.default),
                            v.value,
                            u64::from(level),
                            u64::from(u16::MAX),
                        ),
                    }
                }
                Merge::Ltp => v.value,
            };
            // Inside the layer the last value wins for LTP channels.
            out.write(ch, lc.merge, value);
        }
    }
}
