//! Edits of the virtual console that act on several widgets at once (paste,
//! move, align, duplicate), and the checks every console edit goes through.

use klight_model::vc::VirtualConsole;
use klight_model::{CommandError, Show, WidgetId};

use crate::compile::CompiledShow;
use crate::faders;

/// Why `console` cannot replace the one of the show: a binding it adds or
/// changes names something unknown. (Bindings left as they were do not stop an
/// edit, even if a change of the patch broke them.)
fn console_binding_error(
    show: &Show,
    compiled: &CompiledShow,
    console: &VirtualConsole,
) -> Option<String> {
    let mut error = None;
    console.for_each(&mut |w| {
        let Some(binding) = &w.props.channel else {
            return;
        };
        let before = show
            .virtual_console
            .find(w.id)
            .and_then(|w| w.props.channel.as_ref());
        if error.is_none() && before != Some(binding) {
            if let Err(e) = faders::resolve(show, compiled, binding) {
                error = Some(format!("widget {}: {e}", w.id.0));
            }
        }
    });
    error
}

/// Whether `console` can replace the one of the show: areas exist, bindings
/// that changed resolve, speed buttons are in range and no widget sits on a
/// page its frame does not have.
pub(crate) fn check_console(
    show: &Show,
    compiled: &CompiledShow,
    console: &VirtualConsole,
) -> Result<(), CommandError> {
    let mut unknown = Vec::new();
    console.for_each(&mut |w| {
        if w.props.area.is_some_and(|a| show.area(a).is_none()) {
            unknown.push(w.id.0.to_string());
        }
    });
    if !unknown.is_empty() {
        return Err(CommandError::invalid(format!(
            "widgets are on an area that does not exist: {}",
            unknown.join(", ")
        )));
    }
    if let Some(e) = console_binding_error(show, compiled, console) {
        return Err(CommandError::invalid(e));
    }
    let bad = console.bad_speed_buttons();
    if !bad.is_empty() {
        let list: Vec<String> = bad
            .iter()
            .map(|w| format!("{} (x{})", w.id.0, w.props.speed))
            .collect();
        return Err(CommandError::invalid(format!(
            "speed buttons need a factor from 1/16 to 16: {}",
            list.join(", ")
        )));
    }
    let lost = console.widgets_beyond_pages();
    if !lost.is_empty() {
        let list: Vec<String> = lost
            .iter()
            .map(|w| format!("{} (page {})", w.id.0, u32::from(w.props.page) + 1))
            .collect();
        return Err(CommandError::invalid(format!(
            "widgets sit on pages their frame does not have: {}",
            list.join(", ")
        )));
    }
    Ok(())
}

/// That `parent` (a frame, or the console when `None`) has `page`.
pub(crate) fn check_parent_page(
    show: &Show,
    parent: Option<WidgetId>,
    page: u16,
) -> Result<(), CommandError> {
    if let Some(parent) = parent {
        let layout = show
            .virtual_console
            .find(parent)
            .ok_or_else(|| CommandError::not_found(parent))?
            .kind
            .page_layout()
            .ok_or_else(|| CommandError::invalid("the widget is not a frame"))?;
        if page >= layout.pages {
            return Err(CommandError::invalid("the frame does not have that page"));
        }
    } else if page != 0 {
        return Err(CommandError::invalid("the console has no pages"));
    }
    Ok(())
}
