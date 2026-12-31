// SPDX-License-Identifier: MPL-2.0
//! The selection in the output: from one place in a line to another, also in lines that are not visible.

use eframe::egui::{
    CursorIcon, Event, Galley, Id, Pos2, Rect, Response, Sense, Ui,
    text::CCursor,
    text_selection::{
        CCursorRange, LabelSelectionState, text_cursor_state::is_word_char, visuals::paint_text_selection,
    },
};
use std::{ops::Range, sync::Arc};

/// The number of a line and of a character in it.
type Spot = (usize, usize);

#[derive(Default)]
pub struct Selection {
    from: Spot,
    to: Spot,
}

/// A visible line.
pub struct Row {
    pub line: usize,
    pub at: Pos2,
    pub galley: Arc<Galley>,
}

impl Row {
    fn rect(&self) -> Rect {
        Rect::from_min_size(self.at, self.galley.size())
    }
    /// The place nearest to the pointer; a long line can have more rows.
    fn spot(&self, p: Pos2) -> Spot {
        let y = (p.y - self.at.y).clamp(1.0, (self.galley.size().y - 1.0).max(1.0));
        (self.line, self.galley.cursor_from_pos(eframe::egui::vec2(p.x - self.at.x, y)).index.0)
    }
    fn end(&self) -> Spot {
        (self.line, self.galley.text().chars().count())
    }
}

/// The place in the text nearest to the pointer; `last` is the last line of all.
fn nearest(rows: &[Row], p: Pos2, last: usize) -> Option<Spot> {
    let row = rows.iter().find(|r| p.y < r.rect().bottom()).or(rows.last())?;
    let below = row.line == last && p.y > row.rect().bottom();
    Some(if below { row.end() } else { row.spot(p) })
}

/// The word around a character, or the run of other characters.
fn word(line: &str, at: usize) -> Range<usize> {
    let kinds: Vec<u8> =
        line.chars().map(|c| if c.is_whitespace() { 0 } else { 1 + u8::from(is_word_char(c)) }).collect();
    let Some(kind) = kinds.get(at.min(kinds.len().saturating_sub(1))) else { return 0..0 };
    let at = at.min(kinds.len() - 1);
    let from = kinds[..at].iter().rposition(|k| k != kind).map_or(0, |k| k + 1);
    let to = kinds[at..].iter().position(|k| k != kind).map_or(kinds.len(), |k| at + k);
    from..to
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.from == self.to
    }
    pub fn clear(&mut self) {
        self.to = self.from;
    }
    /// The first line went away.
    pub fn drop_line(&mut self) {
        for s in [&mut self.from, &mut self.to] {
            *s = if s.0 == 0 { (0, 0) } else { (s.0 - 1, s.1) };
        }
    }
    fn ends(&self) -> (Spot, Spot) {
        (self.from.min(self.to), self.from.max(self.to))
    }
    /// The selected characters of a line.
    fn part(&self, line: usize) -> Option<Range<usize>> {
        let (a, b) = self.ends();
        let from = if line == a.0 { a.1 } else { 0 };
        let to = if line == b.0 { b.1 } else { usize::MAX };
        (a != b && (a.0..=b.0).contains(&line)).then_some(from..to)
    }
    pub fn text<'a>(&self, line: impl Fn(usize) -> Option<&'a str>) -> String {
        let (a, b) = self.ends();
        let part = |k| {
            let r = self.part(k)?;
            Some(line(k)?.chars().skip(r.start).take(r.end - r.start).collect::<String>())
        };
        (a.0..=b.0).filter_map(part).collect::<Vec<_>>().join("\n")
    }

    /// The area takes the mouse before the lines are known.
    pub fn sense(ui: &Ui) -> Response {
        let r = ui.interact(ui.clip_rect(), Id::unique("output"), Sense::click_and_drag());
        r.on_hover_cursor(CursorIcon::Text)
    }

    /// Follows the mouse; returns the line of a click.
    pub fn follow(&mut self, ui: &mut Ui, area: &Response, rows: &[Row], last: usize) -> Option<usize> {
        let p = area.interact_pointer_pos()?;
        let spot = nearest(rows, p, last)?;
        let (pressed, shift) = ui.input(|i| (i.pointer.primary_pressed(), i.modifiers.shift));
        if area.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
            if pressed && !shift {
                self.from = spot;
            }
            self.to = spot;
            ui.ctx().with_plugin(LabelSelectionState::clear_selection);
            // The text moves while the pointer is outside.
            let view = area.rect;
            let past = |x: f32, low: f32, high: f32| (low - x).max(0.0) - (x - high).max(0.0);
            let by = eframe::egui::vec2(past(p.x, view.left(), view.right()), past(p.y, view.top(), view.bottom()));
            if !pressed && by != eframe::egui::Vec2::ZERO {
                ui.scroll_with_delta(by * 0.3);
                ui.ctx().request_repaint();
            }
        }
        let row = rows.iter().find(|r| r.line == spot.0)?;
        if area.triple_clicked() {
            (self.from, self.to) = ((spot.0, 0), row.end());
        } else if area.double_clicked() {
            let w = word(row.galley.text(), row.galley_character(p));
            (self.from, self.to) = ((spot.0, w.start), (spot.0, w.end));
        } else if area.clicked() && !shift {
            self.clear();
            return row.rect().contains(p).then_some(row.line);
        }
        None
    }

    pub fn paint(&self, ui: &Ui, row: Row) {
        let mut galley = row.galley;
        if let Some(r) = self.part(row.line) {
            let end = r.end.min(galley.text().chars().count());
            let range = CCursorRange::two(CCursor::new(r.start), CCursor::new(end));
            paint_text_selection(&mut galley, ui.visuals(), &range, None);
        }
        ui.painter().galley(row.at, galley, ui.visuals().text_color());
    }

    /// Takes the copy command when there is a selection.
    pub fn copy<'a>(&self, ui: &Ui, line: impl Fn(usize) -> Option<&'a str>) -> bool {
        let asked = !self.is_empty() && ui.input(|i| i.events.contains(&Event::Copy));
        if asked {
            ui.input_mut(|i| i.events.retain(|e| *e != Event::Copy));
            ui.ctx().copy_text(self.text(line));
        }
        asked
    }
}

impl Row {
    /// The character below the pointer.
    fn galley_character(&self, p: Pos2) -> usize {
        let near = self.spot(p).1;
        let left = self.at.x + self.galley.pos_from_cursor(CCursor::new(near)).left();
        if p.x < left { near.saturating_sub(1) } else { near }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_text() {
        assert_eq!((word("ab c_1 +=", 0), word("ab c_1 +=", 4), word("ab c_1 +=", 8)), (0..2, 3..6, 7..9));
        assert_eq!((word("", 0), word("ab", 7)), (0..0, 0..2));
        let lines = ["one", "λ two", "", "four"];
        let mut s = Selection { from: (3, 2), to: (1, 0) };
        assert_eq!(s.text(|k| lines.get(k).copied()), "λ two\n\nfo");
        s.drop_line();
        assert_eq!(s.text(|k| lines.get(k + 1).copied()), "λ two\n\nfo");
        s.drop_line();
        s.drop_line();
        assert_eq!(s.text(|k| lines.get(k + 3).copied()), "fo");
        s.drop_line();
        assert!(s.is_empty());
    }
}
