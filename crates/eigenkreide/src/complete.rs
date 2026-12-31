// SPDX-License-Identifier: MPL-2.0
//! The list of candidates at the prompt, with the keys of isocline.
use crate::edit::Editor;
use eframe::egui::{self, Event, Key, Modifiers, Pos2, RichText, TextStyle, Ui};
use kreide_engine::Completion;

const ROWS: usize = 9;

pub struct Menu {
    /// The input without a selected candidate.
    text: String,
    cursor: usize,
    /// The byte in `text` where the candidates start.
    start: usize,
    items: Vec<(String, String)>,
    selected: Option<usize>,
    /// The list must show the selected candidate.
    moved: bool,
}

#[derive(Debug, PartialEq)]
pub enum Taken {
    /// The key is done, and the menu stays.
    Stays,
    /// The key is done, and the menu ends.
    Ends,
    /// The menu ends, and the key has its usual effect.
    Passes,
}

/// The number of bytes at the end of a candidate that the text after the cursor already has.
fn overlap(candidate: &str, after: &str) -> usize {
    let ends = candidate.char_indices().map(|(k, _)| k);
    ends.map(|k| &candidate[k..]).find(|end| after.starts_with(end)).map_or(0, str::len)
}

/// The text with the candidate, and the cursor after it in characters.
fn with(text: &str, start: usize, at: usize, candidate: &str) -> (String, usize) {
    let after = &text[at..];
    let head = format!("{}{candidate}", &text[..start]);
    let cursor = head.chars().count();
    (head + &after[overlap(candidate, after)..], cursor)
}

fn put(input: &mut Editor, (text, cursor): (String, usize)) {
    if text != input.text {
        input.remember(input.text.clone(), input.cursor);
        input.text = text;
    }
    input.place(cursor, cursor);
}

impl Menu {
    /// Puts the only candidate or the common start into the input; more candidates make a menu.
    pub fn open(input: &mut Editor, c: Completion) -> Option<Self> {
        if c.text != input.before() || c.candidates.is_empty() {
            return None;
        }
        // An empty common start must not remove the word.
        if c.prefix.len() >= c.text.len() - c.start {
            put(input, with(&input.text, c.start, c.text.len(), &c.prefix));
        }
        let (text, cursor) = (input.text.clone(), input.cursor);
        let more = c.candidates.len() > 1;
        more.then_some(Self { text, cursor, start: c.start, items: c.candidates, selected: None, moved: false })
    }

    fn at(&self) -> usize {
        self.text.char_indices().nth(self.cursor).map_or(self.text.len(), |c| c.0)
    }
    fn select(&mut self, input: &mut Editor, to: usize) {
        (self.selected, self.moved) = (Some(to), true);
        let (text, cursor) = with(&self.text, self.start, self.at(), &self.items[to].0);
        input.text = text;
        input.place(cursor, cursor);
    }
    pub fn cancel(&self, input: &mut Editor) {
        input.text.clone_from(&self.text);
        input.place(self.cursor, self.cursor);
    }
    fn accept(&self, input: &mut Editor) {
        let Some(k) = self.selected else { return };
        self.cancel(input);
        put(input, with(&self.text, self.start, self.at(), &self.items[k].0));
    }

    pub fn event(&mut self, input: &mut Editor, event: &Event) -> Option<Taken> {
        let count = self.items.len();
        let (key, m) = match event {
            Event::Text(t) => {
                if let Some(k) = t.parse::<usize>().ok().filter(|k| (1..=ROWS.min(count)).contains(k)) {
                    self.selected = Some(k - 1);
                    self.accept(input);
                    return Some(Taken::Ends);
                }
                self.accept(input);
                return Some(Taken::Passes);
            }
            Event::Paste(_) => {
                self.accept(input);
                return Some(Taken::Passes);
            }
            Event::Key { key, pressed: true, modifiers, .. } => (*key, *modifiers),
            _ => return None,
        };
        let next = |k: Option<usize>| k.map_or(0, |k| (k + 1) % count);
        let previous = |k: Option<usize>| k.unwrap_or(0).checked_sub(1).unwrap_or(count - 1);
        match key {
            Key::Tab if m.is_none() => self.select(input, next(self.selected)),
            Key::Tab if m == Modifiers::SHIFT => self.select(input, previous(self.selected)),
            Key::ArrowDown if m.is_none() => self.select(input, next(self.selected)),
            Key::ArrowUp if m.is_none() => self.select(input, previous(self.selected)),
            Key::PageDown => self.select(input, self.selected.map_or(0, |k| (k + ROWS).min(count - 1))),
            Key::PageUp => self.select(input, self.selected.map_or(0, |k| k.saturating_sub(ROWS))),
            Key::Escape => {
                self.cancel(input);
                return Some(Taken::Ends);
            }
            Key::Enter | Key::ArrowRight | Key::End if m.is_none() && self.selected.is_some() => {
                self.accept(input);
                return Some(Taken::Ends);
            }
            // egui sends the key of a character before its text.
            _ if !m.ctrl && !m.alt && !m.command && is_character(key) => return None,
            _ if key == Key::Backspace || m.ctrl || m.alt => {
                self.accept(input);
                return Some(Taken::Passes);
            }
            _ => {
                self.cancel(input);
                return Some(Taken::Passes);
            }
        }
        Some(Taken::Stays)
    }

    /// Shows the list above the point; true after a click on a candidate.
    pub fn show(&mut self, ui: &Ui, input: &mut Editor, above: Pos2, below: Pos2) -> bool {
        let mut clicked = None;
        let height = ui.text_style_height(&TextStyle::Monospace) + 2.0;
        let rows = self.items.len().min(ROWS);
        let up = above.y - ui.ctx().content_rect().top() > height * (rows as f32 + 2.0);
        let (pivot, at) = if up { (egui::Align2::LEFT_BOTTOM, above) } else { (egui::Align2::LEFT_TOP, below) };
        let area = egui::Area::new(egui::Id::unique("candidates")).order(egui::Order::Foreground);
        area.pivot(pivot).fixed_pos(at).constrain(true).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.spacing_mut().button_padding.y = 1.0;
                ui.spacing_mut().interact_size.y = height;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let wide = self.items.iter().map(|i| i.0.chars().count()).max().unwrap_or(0).min(60);
                let mut list = egui::ScrollArea::vertical().max_height(height * rows as f32).auto_shrink([true, true]);
                if std::mem::take(&mut self.moved) {
                    let first = self.selected.unwrap_or(0).saturating_sub(ROWS / 2);
                    list = list.vertical_scroll_offset(first as f32 * height);
                }
                list.show_rows(ui, height, self.items.len(), |ui, range| {
                    for k in range {
                        let (name, kind) = &self.items[k];
                        let number = if k < ROWS { (k + 1).to_string() } else { " ".into() };
                        let text = RichText::new(format!("{number} {name:<wide$}  {kind}")).monospace();
                        if ui.selectable_label(self.selected == Some(k), text).clicked() {
                            clicked = Some(k);
                        }
                    }
                });
            });
        });
        if let Some(k) = clicked {
            self.selected = Some(k);
            self.accept(input);
        }
        clicked.is_some()
    }
    /// The place of the candidates in characters.
    pub fn place(&self) -> usize {
        self.text[..self.start].chars().count()
    }
}

fn is_character(key: Key) -> bool {
    use Key::*;
    !matches!(
        key,
        ArrowDown
            | ArrowLeft
            | ArrowRight
            | ArrowUp
            | Escape
            | Tab
            | Backspace
            | Enter
            | Insert
            | Delete
            | Home
            | End
            | PageUp
            | PageDown
            | Copy
            | Cut
            | Paste
    ) && !key.name().strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` is the cursor.
    fn input(text: &str) -> Editor {
        let mut e = Editor::default();
        e.set(&text.replace('|', ""));
        let at = text.chars().position(|c| c == '|').unwrap();
        e.place(at, at);
        e
    }
    fn shown(e: &Editor) -> String {
        format!("{}|{}", e.before(), e.after())
    }
    fn answer(e: &Editor, start: usize, prefix: &str, names: &[&str]) -> Completion {
        let candidates = names.iter().map(|n| (n.to_string(), "function".to_string())).collect();
        Completion { text: e.before().into(), start, prefix: prefix.into(), candidates }
    }
    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn one_candidate() {
        let mut e = input("λ(si|) + 1");
        let c = answer(&e, 3, "sin", &["sin"]);
        assert!(Menu::open(&mut e, c.clone()).is_none());
        assert_eq!(shown(&e), "λ(sin|) + 1");
        assert!(Menu::open(&mut e, c).is_none(), "the text is a different one now");
        e.undo(true);
        assert_eq!(shown(&e), "λ(si|) + 1");
        let mut e = input("lin|space(1)");
        let c = answer(&e, 0, "linspace", &["linspace"]);
        Menu::open(&mut e, c);
        assert_eq!(shown(&e), "linspace|(1)");
        let mut e = input("no|");
        let c = answer(&e, 0, "", &[]);
        assert!(Menu::open(&mut e, c).is_none());
        assert_eq!(shown(&e), "no|");
    }
    #[test]
    fn keys_of_the_menu() {
        let none = Modifiers::NONE;
        let open = || {
            let mut e = input("y = l|;");
            let c = answer(&e, 4, "lin", &["line", "lines", "linspace"]);
            let m = Menu::open(&mut e, c).unwrap();
            assert_eq!(shown(&e), "y = lin|;");
            (e, m)
        };
        let (mut e, mut m) = open();
        for (k, with, text) in [
            (Key::Tab, none, "y = line|;"),
            (Key::ArrowDown, none, "y = lines|;"),
            (Key::Tab, Modifiers::SHIFT, "y = line|;"),
            (Key::ArrowUp, none, "y = linspace|;"),
            (Key::Tab, none, "y = line|;"),
            (Key::PageDown, none, "y = linspace|;"),
        ] {
            assert_eq!(m.event(&mut e, &key(k, with)), Some(Taken::Stays));
            assert_eq!(shown(&e), text);
        }
        assert_eq!(m.event(&mut e, &key(Key::Enter, none)), Some(Taken::Ends));
        assert_eq!(shown(&e), "y = linspace|;");
        e.undo(true);
        assert_eq!(shown(&e), "y = lin|;", "one step");

        let (mut e, mut m) = open();
        assert_eq!(m.event(&mut e, &key(Key::Enter, none)), Some(Taken::Passes), "nothing is selected");
        let (mut e, mut m) = open();
        m.event(&mut e, &key(Key::Tab, none));
        assert_eq!(m.event(&mut e, &key(Key::Escape, none)), Some(Taken::Ends));
        assert_eq!(shown(&e), "y = lin|;");
        let (mut e, mut m) = open();
        assert_eq!(m.event(&mut e, &Event::Text("2".into())), Some(Taken::Ends));
        assert_eq!(shown(&e), "y = lines|;");
        let (mut e, mut m) = open();
        m.event(&mut e, &key(Key::Tab, none));
        assert_eq!(m.event(&mut e, &key(Key::OpenBracket, none)), None, "its text comes next");
        assert_eq!(m.event(&mut e, &Event::Text("(".into())), Some(Taken::Passes));
        assert_eq!(shown(&e), "y = line|;");
        let (mut e, mut m) = open();
        m.event(&mut e, &key(Key::Tab, none));
        assert_eq!(m.event(&mut e, &key(Key::ArrowLeft, none)), Some(Taken::Passes));
        assert_eq!(shown(&e), "y = lin|;");
    }
}
