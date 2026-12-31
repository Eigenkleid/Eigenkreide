// SPDX-License-Identifier: MPL-2.0
use crate::hands::{control_character, key_name};
use crate::{
    Action,
    complete::{Menu, Taken},
    edit::{Editor, Move},
    history::History,
    select::{Row, Selection},
};
use eframe::egui::{
    self, Color32, Event, FontId, Galley, Key, Modifiers, RichText, TextEdit, TextStyle, TextWrapMode, Ui,
    text::CCursor,
};
use kreide_engine::{Completion, KeyPress, Syntax};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

/// A line in a file.
type Place = (PathBuf, usize);

const MAX_LINES: usize = 10_000;
/// The copy that the menu asked for comes within this time.
const COPY_COMES: Duration = Duration::from_millis(500);
/// A frame measures lines for this time.
const MEASURE_TIME: Duration = Duration::from_millis(6);
const MAX_LINE: usize = 10_000;
/// A longer question of a program is above the prompt and not in its line.
const LONG_SIGN: usize = 40;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Input,
    Output,
    Error,
}

/// The text before a command, and before its next lines.
pub struct Prompts(pub String, pub String);

impl Default for Prompts {
    fn default() -> Self {
        Self("λ".to_owned(), "..".to_owned())
    }
}

#[derive(Default)]
pub struct Command {
    pub prompts: Prompts,
    /// The program waits for any key.
    pub paused: bool,
    /// The lines that programs wait for, with their numbers and the text before them; the last one is next.
    reads: Vec<(u64, String)>,
    /// The text of the prompt before a program asked for a line.
    kept: Option<Editor>,
    /// The top bar shows that something runs.
    pub works: bool,
    lines: VecDeque<(Kind, String, Option<Place>)>,
    /// The height of each line; None is not known yet.
    heights: VecDeque<Option<f32>>,
    /// The width of the pane and the font that the heights belong to.
    measured: Option<(f32, FontId, f32)>,
    /// Long lines continue in the next row.
    pub wrap: bool,
    selected: Selection,
    /// The last line has no line break yet.
    open: bool,
    input: Editor,
    /// The place in the history and the text that the search started with.
    recall: Option<(usize, String)>,
    search: Option<Search>,
    menu: Option<Menu>,
    /// An answer about completion is still to come.
    asked: bool,
    /// The text of the last search.
    searched: String,
    /// The prompt needs the keyboard and the cursor of `input`.
    moved: bool,
    started: bool,
    /// The time when the menu asked for a copy, which is not Ctrl+C.
    pub copies: Option<Instant>,
    /// The text field of the prompt.
    pub id: Option<egui::Id>,
    /// The line that the search found, and if it is to be scrolled into view.
    pub found: Option<usize>,
    scroll: bool,
}

/// An incremental search in the history.
struct Search {
    text: String,
    back: bool,
    /// The entry that is shown.
    at: usize,
    failed: bool,
    /// The input before the search.
    before: (String, usize),
}

/// The key that ends a pause; keys with Ctrl or Cmd keep their function.
fn pause_key(e: &Event) -> Option<KeyPress> {
    let (character, name) = match e {
        Event::Text(t) => (t.clone(), t.to_lowercase()),
        Event::Key { key, pressed: true, modifiers: m, .. } if !m.ctrl && !m.command && !m.alt => {
            let own = matches!(key, Key::ArrowDown | Key::ArrowUp | Key::ArrowLeft | Key::ArrowRight);
            let character = control_character(*key);
            if !own && character.is_empty() {
                return None;
            }
            (character.to_owned(), key_name(*key))
        }
        _ => return None,
    };
    Some(KeyPress { down: true, character, name, modifiers: Default::default() })
}

impl Command {
    pub fn new(prompts: Prompts) -> Self {
        Self { prompts, ..Self::default() }
    }
    pub fn echo(&mut self, code: &str) {
        self.open = false;
        for (k, l) in code.lines().enumerate() {
            self.push(Kind::Input, format!("{} {l}", if k == 0 { &self.prompts.0 } else { &self.prompts.1 }));
        }
    }
    pub fn output(&mut self, text: &str, error: bool) {
        let kind = if error { Kind::Error } else { Kind::Output };
        for part in text.split_inclusive('\n') {
            let line = part.trim_end_matches(['\n', '\r']);
            match self.lines.back_mut() {
                Some((k, last, _)) if self.open && *k == kind && last.len() < MAX_LINE => {
                    last.push_str(line);
                    self.heights.pop_back();
                    self.heights.push_back(None);
                }
                _ => self.push(kind, line.to_owned()),
            }
            self.open = !part.ends_with('\n');
        }
    }
    /// A program waits for a line of the user.
    pub fn read(&mut self, number: u64, prompt: &str, focus: bool) {
        let at = prompt.rfind('\n').map_or(0, |k| k + 1);
        let (before, mut sign) = prompt.split_at(at);
        self.output(before, false);
        if sign.chars().count() > LONG_SIGN {
            self.output(sign, false);
            sign = "";
        }
        if self.reads.is_empty() {
            self.kept = Some(std::mem::take(&mut self.input));
            self.changed(focus);
        }
        self.reads.push((number, sign.to_owned()));
    }
    pub fn read_ends(&mut self, number: u64, focus: bool) {
        let before = self.reads.len();
        self.reads.retain(|r| r.0 != number);
        if self.reads.len() < before {
            self.restore(focus);
        }
    }
    fn restore(&mut self, focus: bool) {
        if self.reads.is_empty()
            && let Some(e) = self.kept.take()
        {
            self.input = e;
            self.changed(focus);
        }
    }
    fn changed(&mut self, focus: bool) {
        let moved = self.moved;
        self.edited();
        self.moved = moved || focus;
    }
    /// The text before the line that a program waits for.
    pub fn reads(&self) -> Option<&str> {
        self.reads.last().map(|r| r.1.as_str())
    }
    /// Shows the answer, and gives the number of the question; None is the end of the input.
    pub fn answer(&mut self, line: Option<&str>, focus: bool) -> Option<u64> {
        let (number, sign) = self.reads.pop()?;
        self.output(&format!("{sign}{}\n", line.unwrap_or_default()), false);
        self.input.reset();
        self.restore(focus);
        Some(number)
    }
    /// The place of the error in the last line.
    pub fn place(&mut self, file: PathBuf, line: usize) {
        if let Some(l) = self.lines.back_mut().filter(|l| l.0 == Kind::Error) {
            l.2 = Some((file, line));
        }
    }
    /// The last lines, for the remote control.
    pub fn last(&self, count: usize) -> String {
        let from = self.lines.len().saturating_sub(count);
        self.lines.range(from..).map(|l| l.1.as_str()).collect::<Vec<_>>().join("\n")
    }
    pub fn clear(&mut self) {
        self.lines.clear();
        self.heights.clear();
        self.selected = Selection::default();
        self.open = false;
    }
    /// The lines that contain the text.
    pub fn lines_with(&self, text: &str) -> Vec<usize> {
        let good = |l: &str| !crate::find::matches(l, text).is_empty();
        self.lines.iter().enumerate().filter(|(_, l)| good(&l.1)).map(|(k, _)| k).collect()
    }
    pub fn show_match(&mut self, line: Option<usize>) {
        self.scroll = line.is_some();
        self.found = line;
    }
    pub fn take_keyboard(&mut self) {
        self.moved = true;
    }
    /// Undo and Redo of the menu.
    pub fn undo(&mut self, back: bool) {
        self.input.undo(back);
        self.edited();
    }
    /// Select All of the menu.
    pub fn select_all(&mut self) {
        self.selected.clear();
        self.input.select_all();
        self.edited();
    }
    fn edited(&mut self) {
        (self.recall, self.search, self.menu) = (None, None, None);
        self.moved = true;
    }
    pub fn set_input(&mut self, code: String) {
        self.input.set(&code);
        self.recall = None;
        self.search = None;
        self.moved = true;
    }
    fn push(&mut self, kind: Kind, line: String) {
        if self.lines.len() == MAX_LINES {
            self.lines.pop_front();
            self.heights.pop_front();
            self.selected.drop_line();
        }
        self.lines.push_back((kind, line, None));
        self.heights.push_back(None);
    }
    /// The text of a line as it is drawn.
    fn galley(&self, ui: &Ui, k: usize, width: f32) -> Arc<Galley> {
        let (kind, line, place) = &self.lines[k];
        let text = RichText::new(line).monospace();
        let mark = ui.visuals().warn_fg_color.gamma_multiply(0.3);
        let text = if self.found == Some(k) { text.background_color(mark) } else { text };
        let text = match kind {
            Kind::Input => text.strong(),
            Kind::Output => text,
            Kind::Error => text.color(error_color(ui)),
        };
        let text = if place.is_some() { text.underline() } else { text };
        let mode = if self.wrap { TextWrapMode::Wrap } else { TextWrapMode::Extend };
        egui::WidgetText::from(text).into_galley(ui, Some(mode), width, TextStyle::Monospace)
    }
    /// Finds the heights of all lines, from the last one; after a time limit, the rest are estimates until the next frame.
    fn measure(&mut self, ui: &Ui, width: f32, row: f32) -> Vec<f32> {
        let font = TextStyle::Monospace.resolve(ui.style());
        let now = Some((if self.wrap { width } else { f32::INFINITY }, font.clone(), ui.pixels_per_point()));
        if self.measured != now {
            self.measured = now;
            self.heights.iter_mut().for_each(|h| *h = None);
        }
        let columns = (width / ui.fonts_mut(|f| f.glyph_width(&font, 'm')) - 1.0).max(1.0);
        let begin = Instant::now();
        let mut all = vec![row; self.lines.len()];
        for k in (0..self.lines.len()).rev() {
            let line = &self.lines[k].1;
            let simple = || line.bytes().all(|b| (b' '..=b'~').contains(&b));
            if self.heights[k].is_none() {
                if !self.wrap || line.len() as f32 <= columns && simple() {
                    self.heights[k] = Some(row);
                } else if begin.elapsed() < MEASURE_TIME {
                    self.heights[k] = Some(self.galley(ui, k, width).size().y.max(row));
                }
            }
            all[k] = self.heights[k].unwrap_or_else(|| {
                ui.ctx().request_repaint();
                (line.len() as f32 / columns).ceil() * row
            });
        }
        all
    }

    pub fn show(&mut self, ui: &mut Ui, history: &History, running: bool, actions: &mut Vec<Action>) {
        let whole = ui.max_rect();
        let rows = self.input.text.split('\n').count();
        let height = ui.text_style_height(&TextStyle::Monospace);
        let prompt = height * rows.min(10) as f32 + 12.0;
        let mut area = egui::ScrollArea::new([!self.wrap, true])
            .id_salt(self.wrap)
            .auto_shrink(false)
            .stick_to_bottom(true)
            .max_height((ui.available_height() - prompt).max(height));
        let gap = ui.spacing().item_spacing.y;
        let width = ui.available_width();
        let heights = self.measure(ui, width, height);
        // The place of each line, and the end of the last one.
        let mut tops = vec![0.0];
        tops.extend(heights.iter().scan(0.0, |y, h| {
            *y += h + gap;
            Some(*y)
        }));
        if let Some(k) = self.found.filter(|_| std::mem::take(&mut self.scroll)) {
            area = area
                .stick_to_bottom(false)
                .vertical_scroll_offset((tops[k.min(self.lines.len())] - ui.available_height() / 3.0).max(0.0));
        }
        let (mut left, mut dragged) = (false, false);
        let last = self.lines.len().saturating_sub(1);
        area.show_viewport(ui, |ui, view| {
            ui.set_height((tops[self.lines.len()] - gap).max(0.0));
            let first = tops.partition_point(|y| *y <= view.top()).saturating_sub(1);
            let end = tops.partition_point(|y| *y < view.bottom()).min(self.lines.len());
            let origin = ui.max_rect().min;
            let area = Selection::sense(ui);
            let mut rows = Vec::new();
            for (k, (_, line, place)) in self.lines.iter().enumerate().take(end).skip(first) {
                let galley = self.galley(ui, k, width);
                let at = origin + egui::vec2(0.0, tops[k]);
                let rect = egui::Rect::from_min_size(at, galley.size());
                ui.expand_to_include_rect(rect);
                let r = ui.interact(rect, ui.scope_id().with(k), egui::Sense::hover());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, line));
                if let Some((file, line)) = place {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
                    r.on_hover_text(format!("Open {name} at line {line}"));
                }
                rows.push(Row { line: k, at, galley });
            }
            let clicked = self.selected.follow(ui, &area, &rows, last);
            if let Some((file, line)) = clicked.and_then(|k| self.lines.get(k)?.2.as_ref()) {
                actions.push(Action::OpenFile(file.clone(), Some(*line)));
                left = true;
            }
            dragged = area.drag_stopped();
            rows.into_iter().for_each(|r| self.selected.paint(ui, r));
        });
        self.copy_selected(ui, running);
        ui.horizontal_top(|ui| {
            let sign = match &self.search {
                Some(s) => {
                    let kind = if s.failed { "no match" } else { "search" };
                    format!("{kind} '{}' {}", s.text, self.prompts.0)
                }
                None => match self.reads() {
                    Some("") => "?".to_owned(),
                    Some(s) => s.trim_end().to_owned(),
                    None => self.prompts.0.clone(),
                },
            };
            ui.add(egui::Label::new(RichText::new(sign).monospace().strong()).selectable(false));
            egui::ScrollArea::vertical().max_height(prompt).show(ui, |ui| self.prompt(ui, history, running, actions));
        });
        // A click on the output also gives the keyboard to the prompt.
        let clicked = ui.input(|i| i.pointer.primary_clicked()) && ui.rect_contains_pointer(whole);
        if (clicked || dragged) && !left && ui.memory(|m| m.focused().is_none()) {
            self.moved = true;
            ui.ctx().request_repaint();
        }
    }

    fn copy_selected(&mut self, ui: &Ui, running: bool) {
        let focus = ui.memory(|m| m.focused());
        if focus.is_some() && focus != self.id {
            return;
        }
        if self.selected.copy(ui, |k| self.lines.get(k).map(|l| l.1.as_str())) {
            self.copies = None;
            // The next Ctrl+C can stop the command.
            if running && !ui.ctx().os().is_mac() {
                self.selected.clear();
            }
        }
        let command = |e: &Event| matches!(e, Event::Key { modifiers: m, .. } if m.command || m.ctrl);
        let types = |e: &Event| starts_typing(e) && !command(e);
        let above = |i: &egui::InputState| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten();
        let prompt = ui.available_rect_before_wrap();
        let own = ui.input(above).is_some_and(|p| prompt.contains(p) && ui.rect_contains_pointer(prompt));
        if own || ui.input(|i| i.events.iter().any(types)) {
            self.selected.clear();
        }
    }

    fn prompt(&mut self, ui: &mut Ui, history: &History, running: bool, actions: &mut Vec<Action>) {
        let id = ui.make_persistent_id("prompt");
        self.id = Some(id);
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        // Without a different target, typed text is for the prompt.
        let free = ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.events.iter().any(starts_typing));
        self.moved |= free;
        if free || ui.memory(|m| m.has_focus(id)) {
            if let Some(r) = state.cursor.char_range().filter(|_| !self.moved) {
                self.input.place(r.primary.index.0, r.secondary.index.0);
            }
            let events = ui.input_mut(|i| std::mem::take(&mut i.events));
            let mac = ui.ctx().os().is_mac();
            let rest = self.events(events, history, running, mac, actions);
            ui.input_mut(|i| i.events = rest);
        }
        if std::mem::take(&mut self.moved) || !self.started {
            let [primary, secondary] = [self.input.cursor, self.input.anchor].map(CCursor::new);
            state.cursor.set_char_range(Some(egui::text::CCursorRange { primary, secondary, h_pos: None }));
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
            self.started = true;
        }
        // The usual cursor blinks when the program waits for the user.
        if self.works && !self.paused && self.reads.is_empty() {
            let color = working(ui);
            let cursor = &mut ui.visuals_mut().text_cursor;
            cursor.blink = false;
            cursor.stroke.color = color;
        }
        let before = (self.input.text.clone(), self.input.cursor);
        let edit = TextEdit::multiline(&mut self.input.text)
            .id(id)
            .font(TextStyle::Monospace)
            .frame(egui::Frame::NONE)
            .desired_rows(1)
            .desired_width(f32::INFINITY)
            .lock_focus(true);
        let out = edit.show(ui);
        ui.ctx().accesskit_node_builder(id, |n| n.set_label("Command"));
        // Escape ends a search and must not take the keyboard away from the prompt.
        let filter = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        if let Some(menu) = &mut self.menu {
            let at = out.galley.pos_from_cursor(CCursor::new(menu.place())).translate(out.galley_pos.to_vec2());
            let space = egui::vec2(0.0, 6.0);
            let moved = out.response.clicked();
            if menu.show(ui, &mut self.input, at.left_top() - space, at.left_bottom() + space) || moved {
                self.menu = None;
                self.moved = !moved;
                ui.ctx().request_repaint();
            }
        }
        if out.response.changed() {
            self.menu = None;
            self.input.remember(before.0, before.1);
            self.recall = None;
            self.search = None;
        }
    }

    /// Does the commands of the prompt, and gives back the events for the text widget.
    fn events(
        &mut self,
        events: Vec<Event>,
        history: &History,
        mut running: bool,
        mac: bool,
        actions: &mut Vec<Action>,
    ) -> Vec<Event> {
        let mut rest = Vec::new();
        // The answers of these events; the lines that programs wait for change later.
        let mut answered = 0;
        let mut events = events.into_iter().peekable();
        while let Some(event) = events.next() {
            if self.paused
                && let Some(key) = pause_key(&event)
            {
                actions.push(Action::Key(key));
                continue;
            }
            if let Some(menu) = &mut self.menu {
                let taken = menu.event(&mut self.input, &event);
                if taken.is_some() {
                    self.moved = true;
                }
                if matches!(taken, Some(Taken::Ends | Taken::Passes)) {
                    self.menu = None;
                }
                if matches!(taken, Some(Taken::Stays | Taken::Ends)) {
                    continue;
                }
            }
            let done = match &event {
                Event::Text(t) => {
                    self.typed(t, history);
                    true
                }
                Event::Paste(t) => {
                    self.search = None;
                    self.input.insert(t);
                    self.recall = None;
                    true
                }
                // Ctrl+C is a copy command on Linux.
                Event::Copy if self.copies.take().is_some_and(|t| t.elapsed() < COPY_COMES) => false,
                Event::Copy if running && !mac => {
                    actions.push(Action::Interrupt);
                    true
                }
                Event::Key { key, pressed: true, modifiers: m, .. } if m.alt && !m.ctrl && !m.command && !m.shift => {
                    let text = match events.peek() {
                        Some(Event::Text(t)) => Some(t.as_str()),
                        _ => None,
                    };
                    let done = alt_key(*key, text).is_some_and(|k| self.alt(k));
                    if done && text.is_some() {
                        events.next();
                    }
                    done
                }
                Event::Key { key: Key::D, pressed: true, modifiers: m, .. }
                    if m.ctrl
                        && !m.alt
                        && !m.mac_cmd
                        && !m.shift
                        && self.reads.len() > answered
                        && self.input.text.is_empty() =>
                {
                    answered += 1;
                    actions.push(Action::Answer(None));
                    true
                }
                Event::Key { key, pressed: true, modifiers: m, .. } if m.ctrl && !m.alt && !m.mac_cmd => {
                    if running && *key == Key::C {
                        actions.push(Action::Interrupt);
                        true
                    } else {
                        self.ctrl(*key, m.shift, history, actions)
                    }
                }
                Event::Key { key: Key::Enter, pressed: true, modifiers: m, .. } if m.is_none() => {
                    self.search = None;
                    if self.reads.len() > answered {
                        answered += 1;
                        actions.push(Action::Answer(Some(std::mem::take(&mut self.input.text))));
                        self.input.reset();
                    } else if !running && kreide_engine::check(&self.input.text) == Syntax::Incomplete {
                        self.input.insert("\n");
                    } else if !running {
                        running = !self.input.text.trim().is_empty();
                        actions.push(Action::Run(self.input.text.trim_end().to_owned()));
                        self.input.reset();
                        self.recall = None;
                    }
                    true
                }
                Event::Key { key: Key::Tab, pressed: true, modifiers: m, .. }
                    if m.is_none() && !self.reads.is_empty() =>
                {
                    true
                }
                Event::Key { key: Key::Tab, pressed: true, modifiers: m, .. } if m.is_none() => {
                    self.search = None;
                    self.asked = true;
                    actions.push(Action::Complete(self.input.before().to_owned()));
                    true
                }
                Event::Key { key, pressed: true, modifiers: m, .. } => self.plain(*key, *m, history),
                _ => false,
            };
            if done {
                self.moved = true;
            } else {
                rest.push(event);
            }
        }
        rest
    }

    fn typed(&mut self, text: &str, history: &History) {
        match &mut self.search {
            Some(s) => {
                s.text.push_str(text);
                self.find(history, false);
            }
            None => {
                self.input.insert(text);
                self.recall = None;
            }
        }
    }

    /// Keys without Ctrl and Alt; false when the text widget must do them.
    fn plain(&mut self, key: Key, m: Modifiers, history: &History) -> bool {
        if m.command {
            let undo = key == Key::Z;
            if undo {
                self.input.undo(!m.shift);
                self.recall = None;
            }
            return undo;
        }
        if let Some(s) = &mut self.search {
            if key == Key::Backspace {
                s.text.pop();
                s.at = if s.back { history.entries.len() } else { 0 };
                self.find(history, false);
                return true;
            }
            self.search = None;
        }
        match key {
            Key::ArrowUp | Key::ArrowDown if m.is_none() => return self.vertical(history, key == Key::ArrowUp),
            Key::Enter | Key::Tab if m.shift => self.input.insert("\n"),
            Key::Backspace => self.input.delete(Move::Left),
            Key::Delete => self.input.delete(Move::Right),
            _ => {
                self.recall = None;
                return false;
            }
        }
        self.recall = None;
        true
    }

    fn ctrl(&mut self, key: Key, shift: bool, history: &History, actions: &mut Vec<Action>) -> bool {
        // Ctrl+_ is Shift+Minus or Slash, depending on the keyboard.
        if matches!(key, Key::Minus if shift) || key == Key::Slash {
            self.input.undo(true);
            self.recall = None;
            return true;
        }
        if key == Key::Z {
            self.input.undo(!shift);
            self.recall = None;
            return true;
        }
        if shift {
            return false;
        }
        if matches!(key, Key::R | Key::S) {
            self.search_on(history, key == Key::R);
            return true;
        }
        if let Some(s) = self.search.take()
            && key == Key::G
        {
            self.input.set(&s.before.0);
            self.input.place(s.before.1, s.before.1);
            return true;
        }
        match key {
            Key::P | Key::N => {
                if !self.vertical(history, key == Key::P) {
                    self.input.go_line(key == Key::P);
                }
                return true;
            }
            Key::A => self.input.go_to(Move::LineStart),
            Key::E => self.input.go_to(Move::LineEnd),
            Key::B => self.input.go_to(Move::Left),
            Key::F => self.input.go_to(Move::Right),
            Key::D => self.input.delete(Move::Right),
            Key::H => self.input.delete(Move::Left),
            Key::K => self.input.kill(Move::LineEnd),
            Key::U => self.input.kill(Move::LineStart),
            Key::W => self.input.kill_back(),
            Key::Y => self.input.yank(),
            Key::T => self.input.exchange(),
            Key::J => self.input.insert("\n"),
            Key::G => self.input.place(self.input.cursor, self.input.cursor),
            Key::L => actions.push(Action::Clear),
            _ => return false,
        }
        self.recall = None;
        true
    }

    fn alt(&mut self, key: Key) -> bool {
        match key {
            Key::B => self.input.go_to(Move::WordLeft),
            Key::F => self.input.go_to(Move::WordRight),
            Key::D => self.input.kill(Move::WordRight),
            Key::Backspace => self.input.kill(Move::WordLeft),
            Key::Y => self.input.yank_next(),
            Key::M => self.input.go_to_pair(),
            _ => return false,
        }
        self.search = None;
        self.recall = None;
        true
    }

    /// An earlier or later command, except inside a text with more lines.
    fn vertical(&mut self, history: &History, up: bool) -> bool {
        let part = if up { self.input.before() } else { self.input.after() };
        if self.recall.is_none() && part.contains('\n') {
            return false;
        }
        self.step(history, up);
        true
    }

    /// Starts a search, or goes to the next match.
    fn search_on(&mut self, history: &History, back: bool) {
        let Some(s) = &mut self.search else {
            let before = (self.input.text.clone(), self.input.cursor);
            let at = if back { history.entries.len() } else { 0 };
            self.search = Some(Search { text: String::new(), back, at, failed: false, before });
            self.recall = None;
            return;
        };
        s.back = back;
        let first = s.text.is_empty();
        if first {
            s.text.clone_from(&self.searched);
        }
        self.find(history, !first);
    }

    /// Shows the nearest entry with the text of the search; `next` leaves out the entry that is shown.
    fn find(&mut self, history: &History, next: bool) {
        let Some(s) = &mut self.search else { return };
        self.searched.clone_from(&s.text);
        if s.text.is_empty() {
            s.failed = false;
            return;
        }
        let shown = next.then_some(self.input.text.as_str());
        match history.search(s.at, s.back, &s.text, shown) {
            Some((at, from)) => {
                (s.at, s.failed) = (at, false);
                let end = from + s.text.chars().count();
                self.input.set(&history.entries[at]);
                self.input.place(from, end);
            }
            None => s.failed = true,
        }
    }

    fn step(&mut self, history: &History, back: bool) {
        let (from, prefix) = self.recall.clone().unwrap_or((history.entries.len(), self.input.text.clone()));
        let next = history.find(from, back, &prefix);
        let (at, text) = match next {
            Some(k) => (k, history.entries[k].clone()),
            None if back => return,
            None => (history.entries.len(), prefix.clone()),
        };
        self.set_input(text);
        self.recall = Some((at, prefix));
    }

    /// Takes the candidates, if the text is still the one that they are for.
    pub fn completed(&mut self, c: Completion) {
        if std::mem::take(&mut self.asked) && self.search.is_none() {
            self.menu = Menu::open(&mut self.input, c);
            self.moved = true;
            self.recall = None;
        }
    }
    /// The places of history entries must stay.
    pub fn uses_history(&self) -> bool {
        self.recall.is_some() || self.search.is_some()
    }
}

/// The prompt has its own function for this key with Ctrl; Undo and Redo are the ones of the menu.
pub fn takes(key: Key, shift: bool) -> bool {
    use Key::*;
    match key {
        Slash => true,
        Minus => shift,
        A | B | D | E | F | G | H | J | K | L | N | P | R | S | T | U | W | Y => !shift,
        _ => false,
    }
}

fn starts_typing(event: &Event) -> bool {
    match event {
        Event::Text(_) | Event::Paste(_) => true,
        Event::Key { key, pressed, modifiers, .. } => {
            use Key::*;
            // A key such as Cmd comes before the key that it changes.
            let changes = matches!(
                key,
                ShiftLeft | ShiftRight | ControlLeft | ControlRight | AltLeft | AltRight | SuperLeft | SuperRight
            );
            *pressed && !modifiers.mac_cmd && !changes && !matches!(key, Escape | Tab)
        }
        _ => false,
    }
}

/// The key of a command with Alt. On macOS, Option makes a character, which can be on a different key than on a US
/// keyboard; None when the character must go into the text.
fn alt_key(key: Key, text: Option<&str>) -> Option<Key> {
    match text {
        Some("∫") => Some(Key::B),
        Some("ƒ") => Some(Key::F),
        Some("∂") => Some(Key::D),
        Some("¥") => Some(Key::Y),
        Some("µ") => Some(Key::M),
        Some("Ω") => None,
        Some(t) if cfg!(target_os = "macos") && t.is_ascii() => None,
        _ => Some(key),
    }
}

fn error_color(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(255, 120, 110) } else { Color32::from_rgb(190, 20, 20) }
}
/// The color of the cursor while something runs.
fn working(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(90, 170, 255) } else { Color32::from_rgb(0, 110, 255) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_joins_parts_and_has_a_limit() {
        let mut c = Command::default();
        c.output("a", false);
        c.output("b\nc", false);
        c.output("bad\n", true);
        let text: Vec<_> = c.lines.iter().map(|l| l.1.as_str()).collect();
        assert_eq!(text, ["ab", "c", "bad"]);
        c.output(&"x\n".repeat(MAX_LINES + 5), false);
        assert_eq!(c.lines.len(), MAX_LINES);
    }
    #[test]
    fn keys_of_the_prompt() {
        for (key, shift) in Key::ALL.iter().flat_map(|k| [(*k, false), (*k, true)]).filter(|k| k.0 != Key::Z) {
            let done = Command::default().ctrl(key, shift, &History::default(), &mut vec![]);
            assert_eq!(done, takes(key, shift), "{key:?} {shift}");
        }
    }
    #[test]
    fn copy_of_the_menu_does_not_stop_a_command() {
        let mut c = Command { copies: Some(Instant::now()), ..Default::default() };
        let mut actions = vec![];
        let mut copy =
            |c: &mut Command, mac| c.events(vec![Event::Copy], &History::default(), true, mac, &mut actions).len();
        assert_eq!([copy(&mut c, false), copy(&mut c, true), copy(&mut c, false)], [1, 1, 0]);
        // A copy that never came does not change a later Ctrl+C.
        c.copies = Instant::now().checked_sub(2 * COPY_COMES);
        assert!(c.copies.is_some());
        assert_eq!([copy(&mut c, false), copy(&mut c, false)], [0, 0]);
        assert!(matches!(actions[..], [Action::Interrupt, Action::Interrupt, Action::Interrupt]));
    }
    #[test]
    fn option_key_of_macos() {
        assert_eq!(alt_key(Key::B, Some("∫")), Some(Key::B));
        assert_eq!(alt_key(Key::Z, Some("¥")), Some(Key::Y), "German keyboard");
        assert_eq!(alt_key(Key::Y, Some("Ω")), None);
        assert_eq!(alt_key(Key::B, None), Some(Key::B));
        assert_eq!(alt_key(Key::Num5, Some("[")).is_none(), cfg!(target_os = "macos"));
    }
}
