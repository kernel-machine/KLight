//! Edits of the virtual console that act on several widgets at once (paste,
//! move, align, duplicate), and the checks every console edit goes through.

use std::collections::{BTreeMap, BTreeSet};

use klight_model::tree::functions_in;
use klight_model::vc::{Arrangement, DuplicateStep, VirtualConsole, Widget, MAX_DUPLICATES};
use klight_model::{CommandError, FunctionId, Show, WidgetId};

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

/// The widget with `id`, wherever it is in the console.
pub(crate) fn find_mut(widgets: &mut [Widget], id: WidgetId) -> Option<&mut Widget> {
    for w in widgets {
        if w.id == id {
            return Some(w);
        }
        if let Some(found) = find_mut(&mut w.children, id) {
            return Some(found);
        }
    }
    None
}

/// Puts `widget` into `parent` (the console when `None`).
fn insert(show: &mut Show, parent: Option<WidgetId>, widget: Widget) -> Result<(), CommandError> {
    match parent {
        None => show.virtual_console.widgets.push(widget),
        Some(parent) => find_mut(&mut show.virtual_console.widgets, parent)
            .ok_or_else(|| CommandError::not_found(parent))?
            .children
            .push(widget),
    }
    Ok(())
}

/// Gives `widgets` and everything inside them the ids from `next` on, depth
/// first, in order.
fn renumber(widgets: &mut [Widget], next: &mut u32) -> Result<(), CommandError> {
    for w in widgets {
        w.id = WidgetId(*next);
        *next = next
            .checked_add(1)
            .ok_or_else(|| CommandError::invalid("no widget ids left"))?;
        renumber(&mut w.children, next)?;
    }
    Ok(())
}

/// What a pasted widget names that is not in the show.
fn missing_reference(show: &Show, widgets: &[Widget]) -> Option<String> {
    let mut missing = None;
    for w in widgets {
        w.for_each(&mut |w| {
            if missing.is_some() {
                return;
            }
            if let Some(f) = w.function.filter(|f| show.function(*f).is_none()) {
                missing = Some(format!("function {}", f.0));
            } else if let Some(p) = w.props.palette.filter(|p| show.palette(*p).is_none()) {
                missing = Some(format!("palette {}", p.0));
            } else if let Some(g) = w.props.group.filter(|g| show.group(*g).is_none()) {
                missing = Some(format!("group {}", g.0));
            }
        });
    }
    missing
}

/// Pastes `widgets` (as copied, their ids ignored) into `parent` and `page`,
/// the top left of the block at (`x`, `y`); never above or left of the frame.
/// Input mappings are not copied: the new ids start bare.
pub(crate) fn add_widgets(
    show: &mut Show,
    compiled: &CompiledShow,
    parent: Option<WidgetId>,
    page: u16,
    (x, y): (i32, i32),
    mut widgets: Vec<Widget>,
) -> Result<(), CommandError> {
    if widgets.is_empty() {
        return Err(CommandError::invalid("nothing to paste"));
    }
    check_parent_page(show, parent, page)?;
    if let Some(what) = missing_reference(show, &widgets) {
        return Err(CommandError::not_found(what));
    }
    let left = widgets.iter().map(|w| w.props.x).min().unwrap_or(0);
    let top = widgets.iter().map(|w| w.props.y).min().unwrap_or(0);
    let (dx, dy) = (x.max(0).saturating_sub(left), y.max(0).saturating_sub(top));
    let before = show.virtual_console.ids();
    let mut next = before.last().map_or(1, |id| id.0.saturating_add(1));
    renumber(&mut widgets, &mut next)?;
    for w in &mut widgets {
        w.props.x = w.props.x.saturating_add(dx);
        w.props.y = w.props.y.saturating_add(dy);
        w.props.page = page;
    }
    // The console as it will be, to say no before touching the show.
    let mut candidate = show.clone();
    for w in &widgets {
        insert(&mut candidate, parent, w.clone())?;
    }
    check_console(show, compiled, &candidate.virtual_console)?;
    for w in widgets {
        insert(show, parent, w)?;
    }
    show.drop_stale_mappings(&before);
    Ok(())
}

/// Takes the widget `id` out of the tree, wherever it is.
fn take(widgets: &mut Vec<Widget>, id: WidgetId) -> Option<Widget> {
    if let Some(at) = widgets.iter().position(|w| w.id == id) {
        return Some(widgets.remove(at));
    }
    widgets.iter_mut().find_map(|w| take(&mut w.children, id))
}

/// Moves `ids` (the ones not under another of them, with what they hold) into
/// `parent` and `page`, their top left at (`x`, `y`), never above or left of the
/// frame. Ids, bindings and input mappings stay as they are.
pub(crate) fn reparent_widgets(
    show: &mut Show,
    compiled: &CompiledShow,
    ids: &[WidgetId],
    parent: Option<WidgetId>,
    page: u16,
    (x, y): (i32, i32),
) -> Result<(), CommandError> {
    if ids.is_empty() {
        return Err(CommandError::invalid("no widgets to move"));
    }
    let selected: BTreeSet<WidgetId> = ids.iter().copied().collect();
    let mut tops = Vec::new();
    for id in &selected {
        let w = show
            .virtual_console
            .find(*id)
            .ok_or_else(|| CommandError::not_found(*id))?;
        if !has_selected_ancestor(&show.virtual_console, *id, &selected) {
            tops.push(w);
        }
    }
    check_parent_page(show, parent, page)?;
    // Not into itself, nor into anything it holds.
    if let Some(target) = parent {
        let inside = tops.iter().any(|w| {
            let mut found = false;
            w.for_each(&mut |c| found |= c.id == target);
            found
        });
        if inside {
            return Err(CommandError::invalid("a frame cannot go into itself"));
        }
    }
    let left = tops.iter().map(|w| w.props.x).min().unwrap_or(0);
    let top = tops.iter().map(|w| w.props.y).min().unwrap_or(0);
    let (dx, dy) = (x.max(0).saturating_sub(left), y.max(0).saturating_sub(top));
    let order: Vec<WidgetId> = tops.iter().map(|w| w.id).collect();
    // The console as it will be, to say no before touching the show.
    let mut candidate = show.clone();
    for id in order {
        let Some(mut w) = take(&mut candidate.virtual_console.widgets, id) else {
            continue;
        };
        w.props.x = w.props.x.saturating_add(dx);
        w.props.y = w.props.y.saturating_add(dy);
        w.props.page = page;
        insert(&mut candidate, parent, w)?;
    }
    check_console(show, compiled, &candidate.virtual_console)?;
    show.virtual_console = candidate.virtual_console;
    Ok(())
}

/// Whether an ancestor of `id` is in `selected`.
fn has_selected_ancestor(
    console: &VirtualConsole,
    id: WidgetId,
    selected: &BTreeSet<WidgetId>,
) -> bool {
    let mut at = id;
    while let Some(parent) = console.parent_of(at) {
        if selected.contains(&parent.id) {
            return true;
        }
        at = parent.id;
    }
    false
}

/// The widgets to move for `MoveWidgets` and by how much each, the offset
/// being cut short so that no widget goes above or left of its frame while the
/// ones sharing a frame keep their shape. Empty when nothing would change.
pub(crate) fn plan_move(
    show: &Show,
    ids: &[WidgetId],
    dx: i32,
    dy: i32,
) -> Result<Vec<(WidgetId, i32, i32)>, CommandError> {
    if ids.is_empty() {
        return Err(CommandError::invalid("no widgets to move"));
    }
    let selected: BTreeSet<WidgetId> = ids.iter().copied().collect();
    // Widgets inside a selected frame go with it.
    let mut by_parent: BTreeMap<Option<WidgetId>, Vec<(WidgetId, i32, i32)>> = BTreeMap::new();
    for id in &selected {
        let w = show
            .virtual_console
            .find(*id)
            .ok_or_else(|| CommandError::not_found(*id))?;
        if has_selected_ancestor(&show.virtual_console, *id, &selected) {
            continue;
        }
        let parent = show.virtual_console.parent_of(*id).map(|p| p.id);
        by_parent
            .entry(parent)
            .or_default()
            .push((*id, w.props.x, w.props.y));
    }
    let mut plan = Vec::new();
    for group in by_parent.values() {
        let left = group.iter().map(|g| g.1).min().unwrap_or(0);
        let top = group.iter().map(|g| g.2).min().unwrap_or(0);
        let gx = dx.max(left.saturating_neg().min(0));
        let gy = dy.max(top.saturating_neg().min(0));
        if gx != 0 || gy != 0 {
            plan.extend(group.iter().map(|g| (g.0, gx, gy)));
        }
    }
    Ok(plan)
}

/// Applies a plan of `plan_move`.
pub(crate) fn apply_move(show: &mut Show, plan: &[(WidgetId, i32, i32)]) {
    for (id, dx, dy) in plan {
        if let Some(w) = find_mut(&mut show.virtual_console.widgets, *id) {
            w.props.x = w.props.x.saturating_add(*dx);
            w.props.y = w.props.y.saturating_add(*dy);
        }
    }
}

/// The new (x, y) of each of `ids` for `arrangement`; only those that change.
/// They must be two or more (three to distribute) widgets of the same frame
/// and page.
pub(crate) fn plan_arrange(
    show: &Show,
    ids: &[WidgetId],
    arrangement: Arrangement,
) -> Result<Vec<(WidgetId, i32, i32)>, CommandError> {
    let distribute = matches!(
        arrangement,
        Arrangement::DistributeHorizontal | Arrangement::DistributeVertical
    );
    let selected: BTreeSet<WidgetId> = ids.iter().copied().collect();
    let needed = if distribute { 3 } else { 2 };
    let mut found = Vec::new();
    for id in &selected {
        found.push(
            show.virtual_console
                .find(*id)
                .ok_or_else(|| CommandError::not_found(*id))?,
        );
    }
    if found.len() < needed {
        return Err(CommandError::invalid(format!(
            "arranging needs at least {needed} widgets"
        )));
    }
    let place = |w: &Widget| {
        (
            show.virtual_console.parent_of(w.id).map(|p| p.id),
            w.props.page,
        )
    };
    let first = found.first().map(|w| place(w));
    if found.iter().any(|w| Some(place(w)) != first) {
        return Err(CommandError::invalid(
            "widgets to arrange must share a frame and a page",
        ));
    }
    // (id, x, y, width, height) with sizes as i64 so that nothing overflows.
    let boxes: Vec<(WidgetId, i64, i64, i64, i64)> = found
        .iter()
        .map(|w| {
            (
                w.id,
                i64::from(w.props.x),
                i64::from(w.props.y),
                i64::from(w.props.width),
                i64::from(w.props.height),
            )
        })
        .collect();
    let left = boxes.iter().map(|b| b.1).min().unwrap_or(0);
    let top = boxes.iter().map(|b| b.2).min().unwrap_or(0);
    let right = boxes.iter().map(|b| b.1 + b.3).max().unwrap_or(0);
    let bottom = boxes.iter().map(|b| b.2 + b.4).max().unwrap_or(0);
    let mut to: Vec<(WidgetId, i64, i64)> = boxes.iter().map(|b| (b.0, b.1, b.2)).collect();
    match arrangement {
        Arrangement::Left => to.iter_mut().for_each(|t| t.1 = left),
        Arrangement::Top => to.iter_mut().for_each(|t| t.2 = top),
        Arrangement::Right => {
            for (t, b) in to.iter_mut().zip(&boxes) {
                t.1 = right - b.3;
            }
        }
        Arrangement::Bottom => {
            for (t, b) in to.iter_mut().zip(&boxes) {
                t.2 = bottom - b.4;
            }
        }
        Arrangement::CenterHorizontal => {
            for (t, b) in to.iter_mut().zip(&boxes) {
                t.1 = (left + right) / 2 - b.3 / 2;
            }
        }
        Arrangement::CenterVertical => {
            for (t, b) in to.iter_mut().zip(&boxes) {
                t.2 = (top + bottom) / 2 - b.4 / 2;
            }
        }
        Arrangement::DistributeHorizontal | Arrangement::DistributeVertical => {
            let horizontal = arrangement == Arrangement::DistributeHorizontal;
            // (start, size) along the axis, by start then id.
            let mut order: Vec<(i64, i64, usize)> = boxes
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    if horizontal {
                        (b.1, b.3, i)
                    } else {
                        (b.2, b.4, i)
                    }
                })
                .collect();
            order.sort_by_key(|o| (o.0, boxes.get(o.2).map(|b| b.0)));
            let (Some(first), Some(last)) = (order.first(), order.last()) else {
                return Ok(Vec::new());
            };
            let sizes: i64 = order.iter().map(|o| o.1).sum();
            let free = last.0 + last.1 - first.0 - sizes;
            let gaps = i64::try_from(order.len().saturating_sub(1))
                .unwrap_or(1)
                .max(1);
            let mut before = 0;
            for (k, o) in order.iter().enumerate() {
                let at = (first.0 + before + free * i64::try_from(k).unwrap_or(0) / gaps).max(0);
                if let Some(t) = to.get_mut(o.2) {
                    if horizontal {
                        t.1 = at;
                    } else {
                        t.2 = at;
                    }
                }
                before += o.1;
            }
        }
    }
    let to_i32 = |v: i64| i32::try_from(v).unwrap_or(if v < 0 { i32::MIN } else { i32::MAX });
    Ok(to
        .iter()
        .zip(&boxes)
        .filter(|(t, b)| (t.1, t.2) != (b.1, b.2))
        .map(|(t, _)| (t.0, to_i32(t.1), to_i32(t.2)))
        .collect())
}

/// Applies a plan of `plan_arrange`: the widgets go to the given places.
pub(crate) fn apply_arrange(show: &mut Show, plan: &[(WidgetId, i32, i32)]) {
    for (id, x, y) in plan {
        if let Some(w) = find_mut(&mut show.virtual_console.widgets, *id) {
            w.props.x = *x;
            w.props.y = *y;
        }
    }
}

/// What each copy of `original` is bound to, for `step`: `count` bindings
/// further on, or `None` when `step` does not touch this widget.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Next {
    Function(FunctionId),
    Channel(klight_model::vc::ChannelBinding),
}

fn next_of(
    show: &Show,
    compiled: &CompiledShow,
    original: &Widget,
    count: u16,
    step: &DuplicateStep,
) -> Result<Vec<Next>, CommandError> {
    match step {
        DuplicateStep::None => Ok(Vec::new()),
        DuplicateStep::NextFunction => {
            let Some(function) = original.function.and_then(|id| show.function(id)) else {
                return Ok(Vec::new());
            };
            let all = functions_in(show, function.kind.category(), function.folder);
            let at = all.iter().position(|id| *id == function.id).unwrap_or(0);
            let later: Vec<Next> = all
                .into_iter()
                .skip(at.saturating_add(1))
                .take(usize::from(count))
                .map(Next::Function)
                .collect();
            if later.len() < usize::from(count) {
                return Err(CommandError::invalid(format!(
                    "more copies than there are functions after \"{}\" in its folder ({} left)",
                    function.name,
                    later.len()
                )));
            }
            Ok(later)
        }
        DuplicateStep::NextChannel | DuplicateStep::NextMember { .. } => {
            let Some(binding) = &original.props.channel else {
                return Ok(Vec::new());
            };
            Ok(faders::next_bindings(show, compiled, binding, step, count)
                .map_err(CommandError::invalid)?
                .into_iter()
                .map(Next::Channel)
                .collect())
        }
    }
}

/// `DuplicateWidgets`: `count` copies of the widgets, the one `i` places on
/// shifted `i` times by the offset and bound `i` steps on.
pub(crate) fn duplicate_widgets(
    show: &mut Show,
    compiled: &CompiledShow,
    ids: &[WidgetId],
    count: u16,
    (dx, dy): (i32, i32),
    step: &DuplicateStep,
) -> Result<(), CommandError> {
    if count == 0 || count > MAX_DUPLICATES {
        return Err(CommandError::invalid(format!(
            "copies must be from 1 to {MAX_DUPLICATES}"
        )));
    }
    let selected: BTreeSet<WidgetId> = ids.iter().copied().collect();
    if selected.is_empty() {
        return Err(CommandError::invalid("nothing to duplicate"));
    }
    let mut originals: Vec<Widget> = Vec::new();
    for id in &selected {
        originals.push(
            show.virtual_console
                .find(*id)
                .ok_or_else(|| CommandError::not_found(*id))?
                .clone(),
        );
    }
    let place = |w: &Widget| {
        (
            show.virtual_console.parent_of(w.id).map(|p| p.id),
            w.props.page,
        )
    };
    let Some((parent, page)) = originals.first().map(&place) else {
        return Err(CommandError::invalid("nothing to duplicate"));
    };
    if originals.iter().any(|w| place(w) != (parent, page)) {
        return Err(CommandError::invalid(
            "widgets to duplicate must share a frame and a page",
        ));
    }
    check_parent_page(show, parent, page)?;
    let nexts = originals
        .iter()
        .map(|w| next_of(show, compiled, w, count, step))
        .collect::<Result<Vec<_>, _>>()?;
    let before = show.virtual_console.ids();
    let mut next_id = before.last().map_or(1, |id| id.0.saturating_add(1));
    let mut copies = Vec::new();
    for i in 0..count {
        let times = i32::from(i).saturating_add(1);
        for (original, nexts) in originals.iter().zip(&nexts) {
            let mut copy = original.clone();
            copy.props.x = copy.props.x.saturating_add(dx.saturating_mul(times)).max(0);
            copy.props.y = copy.props.y.saturating_add(dy.saturating_mul(times)).max(0);
            match nexts.get(usize::from(i)) {
                Some(Next::Function(f)) => copy.function = Some(*f),
                Some(Next::Channel(b)) => copy.props.channel = Some(*b),
                None => {}
            }
            faders::relabel_copy(show, compiled, original, &mut copy);
            renumber(std::slice::from_mut(&mut copy), &mut next_id)?;
            copies.push(copy);
        }
    }
    let mut candidate = show.clone();
    for w in &copies {
        insert(&mut candidate, parent, w.clone())?;
    }
    check_console(show, compiled, &candidate.virtual_console)?;
    for w in copies {
        insert(show, parent, w)?;
    }
    show.drop_stale_mappings(&before);
    Ok(())
}
