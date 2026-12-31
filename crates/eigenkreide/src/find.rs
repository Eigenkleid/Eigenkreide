// SPDX-License-Identifier: MPL-2.0
//! The search in a file of the editor or in the output.

use crate::App;
use eframe::egui::{self, Context, Key, Modifiers, TextEdit, Ui};

pub struct Finder {
    /// The number of the file; None is the command window.
    doc: Option<usize>,
    text: String,
    /// The number of the present match from 1, and of all.
    state: (usize, usize),
    fresh: bool,
}

/// The places of the text in characters, without a difference between large and small letters.
pub fn matches(text: &str, part: &str) -> Vec<usize> {
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let (text, part): (Vec<char>, Vec<char>) = (text.chars().map(fold).collect(), part.chars().map(fold).collect());
    if part.is_empty() {
        return vec![];
    }
    let (mut all, mut at) = (Vec::new(), 0);
    while at + part.len() <= text.len() {
        let good = text[at..at + part.len()] == part[..];
        if good {
            all.push(at);
        }
        at += if good { part.len() } else { 1 };
    }
    all
}

impl App {
    pub(crate) fn open_finder(&mut self, ctx: &Context, doc: Option<usize>) {
        let text = doc.and_then(|id| Some(self.state.docs.get(&id)?.selected(ctx, id))).unwrap_or_default();
        let old = self.finder.take().map(|f| f.text).unwrap_or_default();
        let text = if text.is_empty() || text.contains('\n') { old } else { text };
        self.finder = Some(Finder { doc, text, state: (0, 0), fresh: true });
        self.search(None);
    }
    pub(crate) fn find(&mut self, forward: bool) {
        self.search(Some(forward));
    }
    /// Goes to the next or previous match, or to the first one from the present place.
    fn search(&mut self, forward: Option<bool>) {
        let Some(f) = &mut self.finder else { return };
        let choose = |all: &[usize], now: usize| {
            let k = match forward {
                Some(true) => all.iter().position(|a| *a > now).unwrap_or(0),
                Some(false) => all.iter().rposition(|a| *a < now).unwrap_or(all.len().wrapping_sub(1)),
                None => all.iter().position(|a| *a >= now).unwrap_or(0),
            };
            (all.get(k).copied(), if all.is_empty() { 0 } else { k + 1 })
        };
        f.state = match f.doc.and_then(|id| self.state.docs.get_mut(&id)) {
            Some(d) => {
                let all = matches(&d.text, &f.text);
                let (place, k) = choose(&all, d.found.as_ref().map_or(0, |r| r.start));
                d.show_match(place.map(|p| p..p + f.text.chars().count()));
                (k, all.len())
            }
            None => {
                let c = &mut self.state.command;
                let all = c.lines_with(&f.text);
                // The newest line first.
                let (place, k) = choose(&all, c.found.unwrap_or(usize::MAX));
                let last = forward.is_none() && c.found.is_none();
                let (place, k) = if last { (all.last().copied(), all.len()) } else { (place, k) };
                c.show_match(place);
                (k, all.len())
            }
        };
    }
    fn close_finder(&mut self, ctx: &Context) {
        let Some(f) = self.finder.take() else { return };
        self.state.command.show_match(None);
        match f.doc.and_then(|id| self.state.docs.get_mut(&id).map(|d| (id, d))) {
            Some((id, d)) => d.end_search(ctx, id),
            None => self.state.command.take_keyboard(),
        }
    }

    pub(crate) fn finder_bar(&mut self, ui: &mut Ui) {
        let gone = |f: &Finder| f.doc.is_some_and(|id| !self.state.docs.contains_key(&id));
        if self.finder.as_ref().is_some_and(gone) {
            self.finder = None;
        }
        let Some(f) = &mut self.finder else { return };
        let (mut step, mut close, mut typed) = (None, false, false);
        egui::Panel::bottom("find").show(ui, |ui| {
            ui.horizontal(|ui| {
                let label = ui.label(if f.doc.is_some() { "Find in the file" } else { "Find in the output" });
                let r = ui.add(TextEdit::singleline(&mut f.text).desired_width(240.0)).labelled_by(label.id);
                if std::mem::take(&mut f.fresh) {
                    r.request_focus();
                }
                typed = r.changed();
                if r.lost_focus() {
                    let key = |m, k| ui.input_mut(|i| i.consume_key(m, k));
                    close = key(Modifiers::NONE, Key::Escape);
                    if key(Modifiers::SHIFT, Key::Enter) {
                        step = Some(false);
                    } else if key(Modifiers::NONE, Key::Enter) {
                        step = Some(true);
                    }
                    if step.is_some() {
                        r.request_focus();
                    }
                }
                if ui.button("Previous").clicked() {
                    step = Some(false);
                }
                if ui.button("Next").clicked() {
                    step = Some(true);
                }
                if !f.text.is_empty() {
                    ui.label(format!("{} of {}", f.state.0, f.state.1));
                }
                close |= ui.button("Done").clicked();
            });
        });
        if typed {
            self.search(None);
        }
        if step.is_some() {
            self.search(step);
        }
        if close {
            self.close_finder(ui.ctx());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn places_of_a_text() {
        assert_eq!(matches("aXaxA", "ax"), [0, 2]);
        assert_eq!(matches("aaaa", "aa"), [0, 2]);
        assert_eq!(matches("λ Äb ä", "Ä"), [2, 5]);
        assert!(matches("abc", "").is_empty() && matches("a", "ab").is_empty());
    }
}
