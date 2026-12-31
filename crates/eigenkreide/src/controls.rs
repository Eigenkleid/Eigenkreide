// SPDX-License-Identifier: MPL-2.0
//! The controls of a figure as widgets of egui.

use crate::settings::figure_font;
use eframe::egui::{self, Align, Align2, Button, Color32, Key, Rect, RichText, Stroke, StrokeKind, Ui, pos2, vec2};
use kreide_engine::{Control, Controls, Edge, Input, Kind, Side};
use std::collections::HashMap;

const EDGE: Color32 = Color32::from_gray(170);
/// The part of a slider for each arrow.
const ARROW: f32 = 18.0;
/// The width of a scroll bar.
const BAR: f32 = 10.0;

/// The values that the user set and the interpreter does not have yet.
#[derive(Default)]
pub struct Pending {
    sent: HashMap<u64, (Input, u64)>,
    /// The text of a field while the user types.
    texts: HashMap<u64, String>,
    /// The table, the cell and the text while the user types; the last value is true at the start.
    pub cell: Option<(u64, [usize; 2], String, bool)>,
}

impl Pending {
    /// Keeps a value until the interpreter has done the event with this number.
    pub fn add(&mut self, target: u64, input: Input, number: u64) {
        let value = matches!(
            input,
            Input::Switch(_)
                | Input::Slide { .. }
                | Input::Text(_)
                | Input::Select(_)
                | Input::Nodes(_)
                | Input::Cells(_)
                | Input::Edit(..)
                | Input::Tick(..)
                | Input::Move(_)
        );
        if number > 0 && value {
            self.sent.insert(target, (input, number));
        }
    }
    /// Forgets the events that are done, and controls that do not exist now.
    pub fn follow(&mut self, all: &[&Controls]) {
        let exists =
            |id: &u64| all.iter().any(|c| c.items.iter().any(|c| c.id == *id) || c.scrolls.iter().any(|s| s.id == *id));
        let done = all.iter().map(|c| c.done).max().unwrap_or(0);
        self.sent.retain(|id, (_, number)| *number > done && exists(id));
        self.texts.retain(|id, _| exists(id));
        self.cell = self.cell.take().filter(|c| exists(&c.0));
    }
    pub fn of(&self, id: u64) -> Option<&Input> {
        self.sent.get(&id).map(|s| &s.0)
    }
}

/// Shows the panels, or all other controls; the axes are between them.
pub fn show(
    ui: &mut Ui,
    area: Rect,
    all: &Controls,
    panels: bool,
    pending: &mut Pending,
    inputs: &mut Vec<(u64, Input)>,
) {
    // The old layout is stretched until the interpreter has made one for the new size.
    let scale = vec2(area.width() / all.size[0].max(1.0), area.height() / all.size[1].max(1.0));
    for c in all.items.iter().filter(|c| c.kind.is_back() == panels) {
        let [x, y, w, h] = c.area;
        let r = Rect::from_min_size(area.min + vec2(x, y) * scale, vec2(w, h) * scale);
        if !(r.width() >= 1.0 && r.height() >= 1.0) {
            continue;
        }
        let place = egui::UiBuilder::new().max_rect(r).id_salt(("control", c.id)).layout(layout(c.align));
        ui.scope_builder(place, |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(area).intersect(r.expand(2.0)));
            if let Some(clip) = c.clip {
                ui.set_clip_rect(ui.clip_rect().intersect(part_of(area, all, clip)));
            }
            if !c.enabled {
                ui.disable();
            }
            if let Kind::Tree { nodes, many } = &c.kind {
                inputs.extend(crate::grid::tree(ui, r, c, nodes, *many, pending));
            } else if let Some(input) = control(ui, r, c, pending) {
                inputs.push((c.id, input));
            }
        });
    }
}

/// A rectangle of the snapshot on the screen.
pub fn part_of(area: Rect, all: &Controls, [x, y, w, h]: [f32; 4]) -> Rect {
    let scale = vec2(area.width() / all.size[0].max(1.0), area.height() / all.size[1].max(1.0));
    Rect::from_min_size(area.min + vec2(x, y) * scale, vec2(w, h) * scale)
}

/// The wheel at this place moves a container.
pub fn scrolls(area: Rect, all: &Controls, at: egui::Pos2) -> bool {
    let more = |s: &kreide_engine::Scroll| [0, 1].iter().any(|k| s.whole[k + 2] > f64::from(s.area[k + 2]) + 0.5);
    all.scrolls.iter().any(|s| more(s) && part_of(area, all, s.area).contains(at))
}

/// The scroll bars of the containers; `wheel` is the place of the pointer when the wheel moves a container.
pub fn scroll_bars(
    ui: &mut Ui,
    area: Rect,
    all: &Controls,
    wheel: Option<egui::Pos2>,
    pending: &Pending,
    inputs: &mut Vec<(u64, Input)>,
) {
    // The innermost container is the last one.
    let mut turn = wheel.map(|p| (p, ui.input(|i| i.smooth_scroll_delta())));
    for s in all.scrolls.iter().rev() {
        let r = part_of(area, all, s.area);
        let shown = [s.area[2], s.area[3]].map(f64::from);
        let more = [0, 1].map(|k| s.whole[k + 2] > shown[k] + 0.5);
        if more == [false; 2] || !r.is_positive() {
            continue;
        }
        let now = match pending.of(s.id) {
            Some(Input::Move(to)) => *to,
            _ => s.at,
        };
        let mut next = now;
        for k in [0, 1] {
            if !more[k] {
                continue;
            }
            let bar = if k == 0 {
                Rect::from_min_max(pos2(r.left(), r.bottom() - BAR), r.max)
            } else {
                Rect::from_min_max(pos2(r.right() - BAR, r.top()), r.max)
            };
            let length = if k == 0 { bar.width() } else { bar.height() };
            let part = |x: f64| ((x - s.whole[k]) / s.whole[k + 2]) as f32 * length;
            let (from, to) = (part(now[k]), part(now[k] + shown[k]));
            // The content counts from the bottom.
            let knob = if k == 0 {
                Rect::from_x_y_ranges(bar.left() + from..=bar.left() + to, bar.y_range())
            } else {
                Rect::from_x_y_ranges(bar.x_range(), bar.bottom() - to..=bar.bottom() - from)
            };
            let answer = ui.interact(bar, egui::Id::unique(("scroll bar", s.id, k)), egui::Sense::click_and_drag());
            let name = if k == 0 { "Scroll across" } else { "Scroll down" };
            answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ScrollBar, true, name));
            ui.painter().rect_filled(bar, 4.0, Color32::from_black_alpha(18));
            let dark = if answer.hovered() || answer.dragged() { 130 } else { 170 };
            ui.painter().rect_filled(knob.shrink(2.0), 4.0, Color32::from_gray(dark));
            let d = answer.drag_delta();
            next[k] += f64::from(if k == 0 { d.x } else { -d.y } / length) * s.whole[k + 2];
        }
        if let Some((p, d)) = turn.filter(|t| r.contains(t.0)) {
            next[0] -= if more[0] { f64::from(d.x) } else { 0.0 };
            next[1] += if more[1] { f64::from(d.y) } else { 0.0 };
            turn = None;
            let _ = p;
        }
        for k in [0, 1] {
            let last = s.whole[k] + (s.whole[k + 2] - shown[k]).max(0.0);
            next[k] = next[k].clamp(s.whole[k], last);
        }
        if next != now {
            inputs.push((s.id, Input::Move(next)));
        }
    }
}

/// A triangle that points along the unit vector.
pub fn arrow(ui: &Ui, center: egui::Pos2, way: egui::Vec2) {
    let (tip, back) = (center + way * 3.5, center - way * 3.5);
    let side = way.rot90() * 3.5;
    let shape = egui::Shape::convex_polygon(vec![tip, back + side, back - side], Color32::from_gray(80), Stroke::NONE);
    ui.painter().add(shape);
}

fn layout(side: Side) -> egui::Layout {
    let align = match side {
        Side::Left => Align::Min,
        Side::Center => Align::Center,
        Side::Right => Align::Max,
    };
    egui::Layout::top_down(align)
}

pub fn color(c: Option<[u8; 3]>, otherwise: Color32) -> Color32 {
    c.map_or(otherwise, |[r, g, b]| Color32::from_rgb(r, g, b))
}

fn control(ui: &mut Ui, r: Rect, c: &Control, pending: &mut Pending) -> Option<Input> {
    let ink = color(c.color, Color32::BLACK);
    let font = figure_font(c.font_size);
    let text = |s: &str| RichText::new(s).font(font.clone()).color(ink);
    let tip = |r: egui::Response| if c.tip.is_empty() { r } else { r.on_hover_text(&c.tip) };
    let button = |ui: &mut Ui, on: bool| {
        let mut b = Button::new(text(&c.text)).truncate().selected(on).stroke(Stroke::new(1.0, EDGE));
        if let (false, Some(_)) = (on, c.background) {
            b = b.fill(color(c.background, Color32::WHITE));
        }
        tip(ui.put(r, b)).clicked()
    };
    let switched = match pending.of(c.id) {
        Some(Input::Switch(on)) => Some(*on),
        _ => None,
    };
    let fill = |ui: &Ui| {
        if c.background.is_some() {
            ui.painter().rect_filled(r, 0.0, color(c.background, Color32::WHITE));
        }
    };
    match &c.kind {
        Kind::Panel(border) => {
            fill(ui);
            let top = if c.text.is_empty() { 0.0 } else { c.font_size / 2.0 };
            let frame = Rect::from_min_max(r.min + vec2(0.0, top), r.max);
            if *border {
                ui.painter().rect_stroke(frame, 2.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
            }
            if !c.text.is_empty() {
                let at = pos2(r.left() + 8.0, r.top());
                let galley = ui.painter().layout_no_wrap(c.text.clone(), font.clone(), ink);
                let behind = Rect::from_min_size(at, galley.size()).expand2(vec2(3.0, 0.0));
                ui.painter().rect_filled(behind, 0.0, color(c.background, Color32::WHITE));
                ui.painter().galley(at, galley, ink);
            }
            None
        }
        Kind::Label => {
            fill(ui);
            tip(ui.add(egui::Label::new(text(&c.text)).selectable(false).wrap()));
            None
        }
        Kind::Button => button(ui, false).then_some(Input::Press),
        Kind::Toggle(on) => {
            let on = switched.unwrap_or(*on);
            button(ui, on).then_some(Input::Switch(!on))
        }
        Kind::Member { on, round: false } => button(ui, *on).then_some(Input::Press),
        Kind::Member { on, round: true } => {
            fill(ui);
            let answer = ui.put(r, |ui: &mut Ui| left(ui, |ui| ui.radio(*on, text(&c.text))));
            tip(answer).clicked().then_some(Input::Press)
        }
        Kind::Spinner { value, range, step, editable } => {
            let now = match pending.of(c.id) {
                Some(Input::Slide { value, .. }) => *value,
                _ => *value,
            };
            let split = r.right() - ARROW.min(r.width() / 3.0);
            let mut next = None;
            for (name, way) in [("More", 1.0), ("Less", -1.0)] {
                let middle = r.center().y;
                let y = if way > 0.0 { r.top()..=middle } else { middle..=r.bottom() };
                let part = Rect::from_x_y_ranges(split..=r.right(), y);
                let b = ui.put(part, Button::new("").stroke(Stroke::new(1.0, EDGE)));
                b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                arrow(ui, part.center(), vec2(0.0, -way));
                if b.clicked() {
                    let value = (now + f64::from(way) * step).clamp(range[0], range[1]);
                    next = Some(Input::Slide { value, end: true });
                }
            }
            let field = Rect::from_min_max(r.min, pos2(split, r.bottom()));
            let typed = edit(ui, field, c, [false, *editable, false], &font, ink, pending);
            typed.or(next)
        }
        Kind::Tabs { items, selected, edge } => tabs(ui, r, items, *selected, *edge, c, pending),
        Kind::Table(t) => crate::grid::table(ui, r, c, t, pending),
        Kind::Tree { .. } => None,
        Kind::Check(on) | Kind::Radio(on) => {
            fill(ui);
            let mut now = switched.unwrap_or(*on);
            ui.set_width(r.width());
            let clicked = if matches!(c.kind, Kind::Check(_)) {
                tip(ui.put(r, |ui: &mut Ui| left(ui, |ui| ui.checkbox(&mut now, text(&c.text))))).clicked()
            } else {
                tip(ui.put(r, |ui: &mut Ui| left(ui, |ui| ui.radio(now, text(&c.text))))).clicked()
            };
            let next = if matches!(c.kind, Kind::Check(_)) { now } else { true };
            clicked.then_some(Input::Switch(next))
        }
        Kind::Edit { lines, editable, follow } => edit(ui, r, c, [*lines, *editable, *follow], &font, ink, pending),
        Kind::Slider { value, range, step } => {
            let now = match pending.of(c.id) {
                Some(Input::Slide { value, .. }) => *value,
                _ => *value,
            };
            slider(ui, r, now, *range, *step)
        }
        Kind::List { items, selected, many } => {
            let now = chosen(pending, c.id).unwrap_or(selected);
            ui.painter().rect(r, 2.0, Color32::WHITE, Stroke::new(1.0, EDGE), StrokeKind::Inside);
            let mut result = None;
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.with_layout(egui::Layout::top_down_justified(Align::Min), |ui| {
                    for (k, item) in items.iter().enumerate() {
                        if ui.selectable_label(now.contains(&k), text(item)).clicked() {
                            let m = ui.input(|i| i.modifiers);
                            result = Some(select(now, k, *many && (m.command || m.ctrl), *many && m.shift));
                        }
                    }
                });
            });
            result.map(Input::Select)
        }
        Kind::Popup { items, selected } => {
            let now = chosen(pending, c.id).and_then(|s| s.first().copied()).or(*selected);
            let mut next = now;
            let shown = now.and_then(|k| items.get(k)).map_or("", String::as_str);
            ui.spacing_mut().interact_size.y = r.height();
            egui::ComboBox::from_id_salt("items").width(r.width()).truncate().selected_text(text(shown)).show_ui(
                ui,
                |ui| {
                    for (k, item) in items.iter().enumerate() {
                        ui.selectable_value(&mut next, Some(k), text(item));
                    }
                },
            );
            next.filter(|_| next != now).map(|k| Input::Select(vec![k]))
        }
    }
}

/// The titles of tabs; the pages are panels of their own.
fn tabs(
    ui: &mut Ui,
    r: Rect,
    items: &[String],
    selected: Option<usize>,
    edge: Edge,
    c: &Control,
    pending: &Pending,
) -> Option<Input> {
    let now = chosen(pending, c.id).and_then(|s| s.first().copied()).or(selected);
    let upright = matches!(edge, Edge::Left | Edge::Right);
    let mut next = None;
    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("tabs"));
    let show = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::splat(1.0);
        for (k, item) in items.iter().enumerate() {
            let on = now == Some(k);
            let label = RichText::new(item).font(figure_font(c.font_size)).color(Color32::BLACK);
            let fill = if on { Color32::WHITE } else { Color32::from_gray(222) };
            let size = if upright { vec2(r.width(), 24.0) } else { vec2(0.0, r.height()) };
            let b = Button::new(label).fill(fill).stroke(Stroke::new(1.0, EDGE)).corner_radius(3.0).min_size(size);
            if ui.add(b).clicked() && !on {
                next = Some(Input::Select(vec![k]));
            }
        }
    };
    if upright {
        egui::ScrollArea::vertical().show(&mut content, show);
    } else {
        egui::ScrollArea::horizontal().show(&mut content, |ui| ui.horizontal(show));
    }
    next
}

fn left(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> egui::Response) -> egui::Response {
    ui.with_layout(egui::Layout::left_to_right(Align::Center), add).inner
}

fn chosen(pending: &Pending, id: u64) -> Option<&Vec<usize>> {
    match pending.of(id) {
        Some(Input::Select(s)) => Some(s),
        _ => None,
    }
}

/// The selection of a list after a click; `add` is with Ctrl or Cmd, and `extend` with Shift.
pub fn select(now: &[usize], k: usize, add: bool, extend: bool) -> Vec<usize> {
    let mut all = now.to_vec();
    if extend && !all.is_empty() {
        let from = all[0];
        return (from.min(k)..=from.max(k)).collect();
    }
    if !add {
        return vec![k];
    }
    match all.iter().position(|x| *x == k) {
        Some(p) => drop(all.remove(p)),
        None => all.push(k),
    }
    all.sort_unstable();
    all
}

fn edit(
    ui: &mut Ui,
    r: Rect,
    c: &Control,
    [lines, editable, follow]: [bool; 3],
    font: &egui::FontId,
    ink: Color32,
    pending: &mut Pending,
) -> Option<Input> {
    let known = match pending.of(c.id) {
        Some(Input::Text(t)) => t.clone(),
        // The new number of a spinner after a click on an arrow.
        Some(Input::Slide { value, .. }) => value.to_string(),
        _ => c.text.clone(),
    };
    let mut text = pending.texts.get(&c.id).unwrap_or(&known).clone();
    let field = if lines { egui::TextEdit::multiline(&mut text) } else { egui::TextEdit::singleline(&mut text) };
    let align = match c.align {
        Side::Left => Align::Min,
        Side::Center => Align::Center,
        Side::Right => Align::Max,
    };
    let field = field
        .interactive(editable)
        .id(ui.scope_id().with("text"))
        .font(font.clone())
        .text_color(ink)
        .background_color(color(c.background, Color32::WHITE))
        .align(Align2([align, if lines { Align::Min } else { Align::Center }]));
    let answer = ui.put(r, field);
    ui.painter().rect_stroke(r, 2.0, Stroke::new(1.0, EDGE), StrokeKind::Inside);
    if answer.lost_focus() {
        let entered = pending.texts.remove(&c.id).filter(|_| !ui.input(|i| i.key_pressed(Key::Escape)));
        let enter = !lines && ui.input(|i| i.key_pressed(Key::Enter));
        return entered.filter(|t| enter || *t != known).map(Input::Text);
    }
    if answer.has_focus() {
        pending.texts.insert(c.id, text.clone());
    }
    (follow && answer.changed()).then_some(Input::Typing(text))
}

/// A slider with an arrow at each end; it is vertical when it is higher than wide.
fn slider(ui: &mut Ui, r: Rect, value: f64, [low, high]: [f64; 2], step: [f64; 2]) -> Option<Input> {
    let span = high - low;
    if !(span > 0.0 && span.is_finite()) {
        return None;
    }
    let upright = r.height() > r.width();
    let length = if upright { r.height() } else { r.width() };
    let arrow = ARROW.min(length / 4.0);
    // Along the slider from the low end to the high end.
    let along = |a: f32, b: f32| {
        if upright {
            Rect::from_x_y_ranges(r.x_range(), r.bottom() - b..=r.bottom() - a)
        } else {
            Rect::from_x_y_ranges(r.left() + a..=r.left() + b, r.y_range())
        }
    };
    let mut next = None;
    for (name, part, way) in [("Less", along(0.0, arrow), -1.0), ("More", along(length - arrow, length), 1.0)] {
        let b = ui.put(part, Button::new("").stroke(Stroke::new(1.0, EDGE)));
        self::arrow(ui, part.center(), if upright { vec2(0.0, -way) } else { vec2(way, 0.0) });
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if b.clicked() {
            next = Some((value + f64::from(way) * step[0] * span, true));
        }
    }
    let track = along(arrow, length - arrow);
    ui.painter().rect(track, 2.0, Color32::from_gray(235), Stroke::new(1.0, EDGE), StrokeKind::Inside);
    let knob = 12.0_f32.min((length - 2.0 * arrow) / 2.0);
    let room = length - 2.0 * arrow - knob;
    let part = ((value - low) / span).clamp(0.0, 1.0) as f32;
    let from = arrow + part * room;
    let handle = along(from, from + knob);
    let answer = ui.interact(track, ui.scope_id().with("track"), egui::Sense::click_and_drag());
    answer.widget_info(|| egui::WidgetInfo::slider(true, value, "Slider"));
    let look = ui.style().interact(&answer);
    ui.painter().rect(
        handle.shrink(1.0),
        2.0,
        look.bg_fill,
        Stroke::new(1.0, Color32::from_gray(110)),
        StrokeKind::Inside,
    );
    let grip = ui.scope_id().with("grip");
    let place = |p: egui::Pos2| if upright { r.bottom() - p.y } else { p.x - r.left() };
    if let Some(p) = answer.interact_pointer_pos() {
        if answer.drag_started() {
            let press = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
            // The distance between the pointer and the start of the knob stays the same.
            let hold = if handle.contains(press) { place(press) - from } else { knob / 2.0 };
            ui.data_mut(|d| d.insert_temp(grip, hold));
        }
        let hold: f32 = ui.data(|d| d.get_temp(grip)).unwrap_or(knob / 2.0);
        if answer.dragged() || answer.drag_stopped() {
            let part = f64::from((place(p) - hold - arrow) / room.max(1.0));
            next = Some((low + part * span, answer.drag_stopped()));
        } else if answer.clicked() && !handle.contains(p) {
            let way = if place(p) < from { -1.0 } else { 1.0 };
            next = Some((value + way * step[1] * span, true));
        }
    }
    let (next, end) = next?;
    let next = next.clamp(low, high);
    (end || next != value).then_some(Input::Slide { value: next, end })
}

/// Tells above a figure that the program waits for points.
pub fn pick_note(ui: &Ui, area: Rect) {
    let text = "Click a point, or press Enter to end";
    let at = pos2(area.center().x, area.bottom() - 4.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), figure_font(12.0), Color32::WHITE);
    let r = Align2::CENTER_BOTTOM.anchor_size(at, galley.size() + vec2(12.0, 4.0));
    ui.painter().rect_filled(r, 4.0, Color32::from_rgb(0, 90, 160));
    ui.painter().galley(r.min + vec2(6.0, 2.0), galley, Color32::WHITE);
    let note = ui.interact(r, ui.scope_id().with("pick note"), egui::Sense::hover());
    note.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_of_a_list() {
        assert_eq!(select(&[1], 3, false, false), [3]);
        assert_eq!(select(&[1], 3, true, false), [1, 3]);
        assert_eq!(select(&[1, 3], 1, true, false), [3]);
        assert_eq!(select(&[3], 1, false, true), [1, 2, 3]);
    }
    #[test]
    fn a_value_waits_for_its_event() {
        let item = |done| Controls {
            done,
            items: vec![Control {
                id: 7,
                kind: Kind::Button,
                area: [0.0; 4],
                text: String::new(),
                tip: String::new(),
                enabled: true,
                color: None,
                background: None,
                clip: None,
                font_size: 12.0,
                align: Side::Left,
            }],
            ..Default::default()
        };
        let mut p = Pending::default();
        p.add(7, Input::Switch(true), 4);
        p.follow(&[&item(3)]);
        assert!(p.of(7).is_some());
        p.follow(&[&item(4)]);
        assert!(p.of(7).is_none());
        p.add(7, Input::Switch(true), 5);
        p.follow(&[]);
        assert!(p.of(7).is_none(), "the control is gone");
    }
}
