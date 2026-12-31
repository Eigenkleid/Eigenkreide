// SPDX-License-Identifier: MPL-2.0
//! Tables and trees in a figure.

use crate::controls::{Pending, arrow, color, select};
use eframe::egui::{self, Align, Color32, Key, Rect, RichText, Sense, Stroke, StrokeKind, Ui, vec2};
use egui_extras::{Column, TableBuilder};
use kreide_engine::{CellKind, Control, Input, Node, Table};

const EDGE: Color32 = Color32::from_gray(170);
/// The most pixels of a column whose width is not given.
const WIDEST: f32 = 240.0;

/// The width of each column; weights share the pixels that are free.
fn widths(t: &Table, free: f32, size: f32) -> Vec<f32> {
    let measure = |s: &str| s.chars().count() as f32 * size * 0.6 + 14.0;
    let count = t.columns.len();
    let own = |k: usize| {
        let cells = t.cells.iter().skip(k).step_by(count).take(50);
        let choice = if t.columns[k].kind == CellKind::Choice && t.columns[k].editable { 22.0 } else { 0.0 };
        let most = cells.map(|s| measure(s)).fold(measure(&t.columns[k].name), f32::max);
        (most + choice).clamp(40.0, WIDEST)
    };
    let mut all: Vec<f32> = t
        .columns
        .iter()
        .enumerate()
        .map(|(k, c)| if c.weight > 0.0 { 0.0 } else { c.width.unwrap_or_else(|| own(k)) })
        .collect();
    let rest = (free - all.iter().sum::<f32>()).max(0.0);
    let weights: f32 = t.columns.iter().map(|c| c.weight).sum();
    for (w, c) in all.iter_mut().zip(&t.columns).filter(|x| x.1.weight > 0.0) {
        *w = (rest * c.weight / weights).max(30.0);
    }
    all
}

pub fn table(ui: &mut Ui, r: Rect, c: &Control, t: &Table, pending: &mut Pending) -> Option<Input> {
    let [odd, even] = t.stripes.map(|s| color(Some(s), Color32::WHITE));
    let ink = color(c.color, Color32::BLACK);
    let font = crate::settings::figure_font(c.font_size);
    let text = |s: &str| RichText::new(s).font(font.clone()).color(ink);
    ui.painter().rect(r, 0.0, odd, Stroke::new(1.0, EDGE), StrokeKind::Inside);
    let count = t.columns.len();
    if count == 0 {
        return None;
    }
    let chosen: Vec<[usize; 2]> = match pending.of(c.id) {
        Some(Input::Cells(all)) => all.clone(),
        _ => t.chosen.clone(),
    };
    let is_chosen = |at: [usize; 2]| match t.whole {
        [true, _] => chosen.iter().any(|x| x[0] == at[0]),
        [_, true] => chosen.iter().any(|x| x[1] == at[1]),
        _ => chosen.contains(&at),
    };
    let height = c.font_size * 1.3 + 6.0;
    let names = if t.row_names.is_empty() {
        0.0
    } else {
        t.row_names.iter().take(200).map(|s| s.chars().count()).max().unwrap_or(0) as f32 * c.font_size * 0.6 + 14.0
    };
    let widths = widths(t, r.width() - names - 14.0, c.font_size);
    let rows = (t.cells.len() / count).min(t.rows);
    let mut answer = None;
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    ui.visuals_mut().table.cell_margin = egui::Margin::ZERO;
    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(1.0)).id_salt("cells"));
    let ui = &mut content;
    egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
        let mut table = TableBuilder::new(ui).id_salt("table").striped(false).auto_shrink(false);
        table = table.sense(Sense::click()).cell_layout(egui::Layout::left_to_right(Align::Center));
        if names > 0.0 {
            table = table.column(Column::exact(names));
        }
        for w in &widths {
            table = table.column(Column::initial(*w).at_least(20.0).resizable(true).clip(true));
        }
        let title = if t.titled { height } else { 0.0 };
        let table = table.header(title, |mut row| {
            let head = |ui: &mut Ui, s: &str| {
                ui.painter().rect_filled(ui.max_rect(), 0.0, Color32::from_gray(225));
                ui.add_space(5.0);
                ui.add(egui::Label::new(text(s).strong()).selectable(false).truncate());
            };
            if names > 0.0 {
                row.col(|ui| {
                    if t.titled {
                        head(ui, "")
                    }
                });
            }
            for column in &t.columns {
                row.col(|ui| {
                    if t.titled {
                        head(ui, &column.name)
                    }
                });
            }
        });
        table.body(|body| {
            body.rows(height, rows, |mut row| {
                let k = row.index();
                if names > 0.0 {
                    row.col(|ui| {
                        ui.painter().rect_filled(ui.max_rect(), 0.0, Color32::from_gray(225));
                        ui.add_space(5.0);
                        ui.add(egui::Label::new(text(t.row_names.get(k).map_or("", String::as_str))).selectable(false));
                    });
                }
                for (j, column) in t.columns.iter().enumerate() {
                    let at = [k, j];
                    let known = &t.cells[k * count + j];
                    let waits = match pending.of(c.id) {
                        Some(Input::Edit(p, s)) if *p == at => Some(s.clone()),
                        Some(Input::Tick(p, on)) if *p == at => Some(if *on { "1" } else { "0" }.to_owned()),
                        _ => None,
                    };
                    let shown = waits.as_ref().unwrap_or(known);
                    let mut inner = None;
                    let (_, cell) = row.col(|ui| {
                        let back = if k % 2 == 1 { even } else { odd };
                        let fill = if is_chosen(at) { Color32::from_rgb(180, 210, 250) } else { back };
                        let whole = ui.max_rect();
                        ui.painter().rect(
                            whole,
                            0.0,
                            fill,
                            Stroke::new(0.5, Color32::from_gray(215)),
                            StrokeKind::Inside,
                        );
                        inner = cell_content(ui, whole, c.id, at, column, shown, &text, pending);
                    });
                    if inner.is_some() {
                        answer = inner;
                    }
                    if cell.double_clicked()
                        && column.editable
                        && !matches!(column.kind, CellKind::Check | CellKind::Choice)
                    {
                        pending.cell = Some((c.id, at, known.clone(), true));
                    } else if cell.clicked() && answer.is_none() {
                        let m = ui_modifiers(&cell);
                        let mut next = if t.many && (m.command || m.ctrl) { chosen.clone() } else { vec![] };
                        match next.iter().position(|x| *x == at) {
                            Some(p) => drop(next.remove(p)),
                            None if t.many && m.shift && !chosen.is_empty() => next = block(chosen[0], at),
                            None => next.push(at),
                        }
                        answer = Some(Input::Cells(next));
                    }
                }
            });
        });
    });
    answer
}

fn ui_modifiers(r: &egui::Response) -> egui::Modifiers {
    r.ctx.input(|i| i.modifiers)
}

/// The cells between two corners.
fn block(a: [usize; 2], b: [usize; 2]) -> Vec<[usize; 2]> {
    let range = |k: usize| a[k].min(b[k])..=a[k].max(b[k]);
    range(1).flat_map(|j| range(0).map(move |i| [i, j])).collect()
}

#[allow(clippy::too_many_arguments)]
fn cell_content(
    ui: &mut Ui,
    r: Rect,
    id: u64,
    at: [usize; 2],
    column: &kreide_engine::Column,
    shown: &str,
    text: &dyn Fn(&str) -> RichText,
    pending: &mut Pending,
) -> Option<Input> {
    if let Some((_, _, now, fresh)) = pending.cell.as_mut().filter(|c| c.0 == id && c.1 == at) {
        let field = egui::TextEdit::singleline(now).id(ui.scope_id().with("cell")).frame(egui::Frame::NONE);
        let answer = ui.put(r.shrink2(vec2(4.0, 0.0)), field);
        if std::mem::take(fresh) {
            answer.request_focus();
        } else if answer.lost_focus() || !answer.has_focus() {
            let now = pending.cell.take().map(|c| c.2).unwrap_or_default();
            let escape = ui.input(|i| i.key_pressed(Key::Escape));
            return (!escape && now != shown).then_some(Input::Edit(at, now));
        }
        return None;
    }
    match column.kind {
        CellKind::Check => {
            let mut on = shown == "1";
            let place = Rect::from_center_size(r.center(), vec2(16.0, 16.0));
            let changed = ui.add_enabled_ui(column.editable, |ui| ui.put(place, egui::Checkbox::without_text(&mut on)));
            changed.inner.changed().then_some(Input::Tick(at, on))
        }
        CellKind::Choice if column.editable => {
            let mut next = shown.to_owned();
            egui::ComboBox::from_id_salt(at).width(r.width()).truncate().selected_text(text(shown)).show_ui(ui, |ui| {
                for item in &column.choices {
                    ui.selectable_value(&mut next, item.clone(), text(item));
                }
            });
            (next != shown).then_some(Input::Edit(at, next))
        }
        kind => {
            let label = egui::Label::new(text(shown)).selectable(false).truncate();
            if kind == CellKind::Number {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(5.0);
                    ui.add(label);
                });
            } else {
                ui.add_space(5.0);
                ui.add(label);
            }
            None
        }
    }
}

/// The input belongs to the tree, or to the node that was opened.
pub fn tree(ui: &mut Ui, r: Rect, c: &Control, nodes: &[Node], many: bool, pending: &Pending) -> Option<(u64, Input)> {
    let font = crate::settings::figure_font(c.font_size);
    let ink = color(c.color, Color32::BLACK);
    ui.painter().rect(r, 2.0, color(c.background, Color32::WHITE), Stroke::new(1.0, EDGE), StrokeKind::Inside);
    let on = |n: &Node| match pending.of(c.id) {
        Some(Input::Nodes(ids)) => ids.contains(&n.id),
        _ => n.on,
    };
    let mut answer = None;
    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(3.0)).id_salt("nodes"));
    egui::ScrollArea::both().auto_shrink(false).show(&mut content, |ui| {
        for (k, n) in nodes.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(n.depth as f32 * 16.0);
                let (place, handle) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::click());
                if !n.leaf {
                    let name = if n.open { "Close" } else { "Open" };
                    handle.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name} {}", n.text))
                    });
                    arrow(ui, place.center(), if n.open { vec2(0.0, 1.0) } else { vec2(1.0, 0.0) });
                }
                let label = ui.selectable_label(on(n), RichText::new(&n.text).font(font.clone()).color(ink));
                if !n.leaf && (handle.clicked() || label.double_clicked()) {
                    answer = Some((n.id, Input::Switch(!n.open)));
                } else if label.clicked() {
                    let m = ui.input(|i| i.modifiers);
                    let now: Vec<usize> = (0..nodes.len()).filter(|k| on(&nodes[*k])).collect();
                    let next = select(&now, k, many && (m.command || m.ctrl), many && m.shift);
                    answer = Some((c.id, Input::Nodes(next.into_iter().map(|k| nodes[k].id).collect())));
                }
            });
        }
    });
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_and_blocks() {
        let column = |width, weight| kreide_engine::Column { width, weight, ..Default::default() };
        let columns = vec![column(Some(50.0), 0.0), column(None, 1.0), column(None, 3.0)];
        let t = Table { columns, ..Default::default() };
        assert_eq!(widths(&t, 250.0, 12.0), [50.0, 50.0, 150.0]);
        assert_eq!(block([1, 0], [0, 1]), [[0, 0], [1, 0], [0, 1], [1, 1]]);
    }
}
