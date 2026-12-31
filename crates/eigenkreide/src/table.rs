// SPDX-License-Identifier: MPL-2.0
use crate::Action;
use eframe::egui::{self, Align, Layout, RichText, Ui};
use egui_extras::{Column, TableBuilder};
use kreide_engine::{Content, Variable, size_text};

/// Columns in the table at one time; the user selects the first one.
const MAX_COLUMNS: usize = 100;

pub fn variable(ui: &mut Ui, v: &Variable, actions: &mut Vec<Action>) {
    let show: &dyn Fn(usize) -> String = match &v.content {
        Content::Text(text) => {
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(text).monospace()).extend());
            });
            return;
        }
        Content::Numeric(a) => &|k| a.show(k),
        Content::Cells(c) => &|k| c.get(k).cloned().unwrap_or_else(|| "…".into()),
    };
    let rows = v.dims.first().copied().unwrap_or(0);
    let columns: usize = v.dims[1..].iter().product();
    let first = ui.make_persistent_id(("first column", &v.name));
    let mut from: usize = ui.data(|d| d.get_temp(first)).unwrap_or(0);
    ui.horizontal(|ui| {
        ui.label(format!("{} {}", size_text(&v.dims), v.class));
        if columns > MAX_COLUMNS {
            let mut shown = from + 1;
            ui.label("First column");
            ui.add(egui::DragValue::new(&mut shown).range(1..=columns - MAX_COLUMNS + 1));
            from = shown - 1;
            ui.data_mut(|d| d.insert_temp(first, from));
        }
    });
    if rows == 0 || columns == 0 {
        return;
    }
    let from = from.min(columns.saturating_sub(MAX_COLUMNS));
    let count = columns.min(MAX_COLUMNS);
    let height = crate::row_height(ui);
    egui::ScrollArea::horizontal().auto_shrink(false).show(ui, |ui| {
        TableBuilder::new(ui)
            .id_salt(&v.name)
            .striped(true)
            .auto_shrink(false)
            .column(Column::exact(60.0))
            .columns(Column::initial(90.0).resizable(true).clip(true), count)
            .header(height, |mut h| {
                h.col(|_| {});
                for c in from..from + count {
                    h.col(|ui| drop(ui.strong(index(&v.dims, c, None))));
                }
            })
            .body(|body| {
                body.rows(height, rows, |mut row| {
                    let r = row.index();
                    row.col(|ui| drop(ui.strong((r + 1).to_string())));
                    for c in from..from + count {
                        row.col(|ui| {
                            let text = show(c * rows + r);
                            let label = egui::Label::new(RichText::new(&text).monospace()).selectable(false).truncate();
                            let label = label.sense(egui::Sense::click());
                            let cell = ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(label)).inner;
                            if cell.double_clicked() && matches!(v.content, Content::Numeric(_)) {
                                let at = index(&v.dims, c, Some(r));
                                actions.push(Action::Edit(format!("{}({at}) = {}", v.name, text)));
                            }
                        });
                    }
                });
            });
    });
}

/// The index of a column that counts through all pages, for example "2,1,3".
fn index(dims: &[usize], mut column: usize, row: Option<usize>) -> String {
    let mut parts: Vec<String> = row.map(|r| (r + 1).to_string()).into_iter().collect();
    for d in &dims[1..] {
        parts.push((column % d + 1).to_string());
        column /= d;
    }
    parts.join(",")
}

#[cfg(test)]
mod tests {
    #[test]
    fn index_of_pages() {
        assert_eq!(super::index(&[2, 3], 2, Some(1)), "2,3");
        assert_eq!(super::index(&[2, 3, 4], 7, None), "2,3");
    }
}
