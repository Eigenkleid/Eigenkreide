// SPDX-License-Identifier: MPL-2.0
//! The text of the prompt and the editing commands of Emacs. All places are counted in characters.

use std::collections::VecDeque;

const MAX_KILLS: usize = 60;
const MAX_UNDO: usize = 1000;
/// The number of typed characters that one undo removes.
const TYPED: usize = 20;

/// The kind of the last command, for commands that continue it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Last {
    #[default]
    Other,
    Typed(usize),
    Kill,
    /// The place and the number of the inserted entry of the kill ring.
    Yank(usize, usize),
}

#[derive(Default)]
pub struct Editor {
    pub text: String,
    pub cursor: usize,
    /// The other end of the selection.
    pub anchor: usize,
    last: Last,
    kills: VecDeque<String>,
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
}

impl Editor {
    fn byte(&self, at: usize) -> usize {
        self.text.char_indices().nth(at).map_or(self.text.len(), |c| c.0)
    }
    fn length(&self) -> usize {
        self.text.chars().count()
    }
    pub fn before(&self) -> &str {
        &self.text[..self.byte(self.cursor)]
    }
    pub fn after(&self) -> &str {
        &self.text[self.byte(self.cursor)..]
    }
    fn selection(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }
    /// Takes the cursor of the widget.
    pub fn place(&mut self, cursor: usize, anchor: usize) {
        if (cursor, anchor) != (self.cursor, self.anchor) {
            self.last = Last::Other;
        }
        let end = self.length();
        (self.cursor, self.anchor) = (cursor.min(end), anchor.min(end));
    }
    fn go(&mut self, to: usize) {
        (self.cursor, self.anchor) = (to, to);
        self.last = Last::Other;
    }
    pub fn select_all(&mut self) {
        self.go(self.length());
        self.anchor = 0;
    }
    /// Keeps a text for undo.
    pub fn remember(&mut self, text: String, cursor: usize) {
        if self.undo.len() == MAX_UNDO {
            self.undo.remove(0);
        }
        self.undo.push((text, cursor));
        self.redo.clear();
        self.last = Last::Other;
    }
    fn replace(&mut self, from: usize, to: usize, with: &str) {
        let bytes = self.byte(from)..self.byte(to);
        self.text.replace_range(bytes, with);
        let end = from + with.chars().count();
        (self.cursor, self.anchor) = (end, end);
    }
    fn change(&mut self, from: usize, to: usize, with: &str) {
        self.remember(self.text.clone(), self.cursor);
        self.replace(from, to, with);
    }
    /// A new text with the cursor at its end.
    pub fn set(&mut self, text: &str) {
        self.change(0, self.length(), text);
    }
    /// An empty prompt for the next command.
    pub fn reset(&mut self) {
        *self = Self { kills: std::mem::take(&mut self.kills), ..Self::default() };
    }

    pub fn insert(&mut self, text: &str) {
        let (from, to) = self.selection();
        let last = self.last;
        match last {
            Last::Typed(n) if n < TYPED && from == to => {
                self.replace(from, to, text);
                self.last = Last::Typed(n + 1);
            }
            _ => {
                self.change(from, to, text);
                self.last = Last::Typed(1);
            }
        }
    }

    fn target(&self, to: Move) -> usize {
        let word = |c: &char| c.is_alphanumeric();
        let line = |c: &char| *c != '\n';
        let back = |keep: &dyn Fn(&char) -> bool| self.before().chars().rev().take_while(keep).count();
        let on = |keep: &dyn Fn(&char) -> bool| self.after().chars().take_while(keep).count();
        match to {
            Move::Left => self.cursor.saturating_sub(1),
            Move::Right => (self.cursor + 1).min(self.length()),
            Move::WordLeft => {
                let gap = back(&|c| !word(c));
                self.cursor - gap - self.before().chars().rev().skip(gap).take_while(word).count()
            }
            Move::WordRight => {
                let gap = on(&|c| !word(c));
                self.cursor + gap + self.after().chars().skip(gap).take_while(word).count()
            }
            Move::LineStart => self.cursor - back(&line),
            Move::LineEnd => self.cursor + on(&line),
        }
    }
    /// The place of the other parenthesis, bracket or brace of the pair at the cursor.
    fn pair(&self) -> Option<usize> {
        const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];
        let text: Vec<char> = self.text.chars().collect();
        let at = [Some(self.cursor), self.cursor.checked_sub(1)].into_iter().flatten();
        let (at, (open, close)) = at
            .filter_map(|k| Some((k, *PAIRS.iter().find(|p| text.get(k).is_some_and(|c| [p.0, p.1].contains(c)))?)))
            .next()?;
        let forward = text[at] == open;
        let mut depth = 0;
        let mut test = |k: &usize| {
            depth += i32::from(text[*k] == open) - i32::from(text[*k] == close);
            depth == 0
        };
        if forward { (at..text.len()).find(&mut test) } else { (0..=at).rev().find(&mut test) }
    }
    pub fn go_to_pair(&mut self) {
        if let Some(k) = self.pair() {
            self.go(k);
        }
    }
    pub fn go_to(&mut self, to: Move) {
        self.go(self.target(to));
    }
    /// One line up or down in the same column; false at the first or last line.
    pub fn go_line(&mut self, up: bool) -> bool {
        let (start, end) = (self.target(Move::LineStart), self.target(Move::LineEnd));
        let column = self.cursor - start;
        if if up { start == 0 } else { end == self.length() } {
            return false;
        }
        self.go(if up { start - 1 } else { end + 1 });
        let (start, end) = (self.target(Move::LineStart), self.target(Move::LineEnd));
        self.go((start + column).min(end));
        true
    }

    /// Removes the selection, or else the text up to a place.
    pub fn delete(&mut self, to: Move) {
        let (mut from, mut end) = self.selection();
        if from == end {
            let to = self.target(to);
            (from, end) = (self.cursor.min(to), self.cursor.max(to));
        }
        if from != end {
            self.change(from, end, "");
        }
    }
    fn kill_range(&mut self, to: usize) {
        let (from, end, back) = (self.cursor.min(to), self.cursor.max(to), to < self.cursor);
        let again = self.last == Last::Kill;
        if from != end {
            let text = self.text[self.byte(from)..self.byte(end)].to_owned();
            self.change(from, end, "");
            match self.kills.front_mut().filter(|_| again) {
                Some(k) if back => k.insert_str(0, &text),
                Some(k) => k.push_str(&text),
                None => self.kills.push_front(text),
            }
            self.kills.truncate(MAX_KILLS);
        }
        self.last = Last::Kill;
    }
    /// Moves the text up to a place to the kill ring; at the end of a line also the line break.
    pub fn kill(&mut self, to: Move) {
        let mut end = self.target(to);
        if to == Move::LineEnd && end == self.cursor {
            end = self.target(Move::Right);
        }
        self.kill_range(end);
    }
    /// Kills the selection, or else back to the last space.
    pub fn kill_back(&mut self) {
        let (from, to) = self.selection();
        if from != to {
            self.go(to);
            return self.kill_range(from);
        }
        let space = |c: &char| c.is_whitespace();
        let gap = self.before().chars().rev().take_while(space).count();
        let word = self.before().chars().rev().skip(gap).take_while(|c| !space(c)).count();
        self.kill_range(self.cursor - gap - word);
    }
    pub fn yank(&mut self) {
        let Some(text) = self.kills.front().cloned() else { return };
        let (from, to) = self.selection();
        self.change(from, to, &text);
        self.last = Last::Yank(from, 0);
    }
    /// Replaces the text of the last yank by the next entry of the kill ring.
    pub fn yank_next(&mut self) {
        let Last::Yank(from, k) = self.last else { return };
        let k = (k + 1) % self.kills.len();
        let text = self.kills[k].clone();
        self.replace(from, self.cursor, &text);
        self.last = Last::Yank(from, k);
    }

    /// Exchanges the characters around the cursor; at the end of a line the last two.
    pub fn exchange(&mut self) {
        let start = self.target(Move::LineStart);
        let at = if self.cursor == self.target(Move::LineEnd) { self.cursor.saturating_sub(1) } else { self.cursor };
        if at <= start {
            return;
        }
        let pair: String = self.text.chars().skip(at - 1).take(2).collect();
        self.change(at - 1, at + 1, &pair.chars().rev().collect::<String>());
    }

    pub fn undo(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some((text, cursor)) = from.pop() {
            to.push((std::mem::replace(&mut self.text, text), self.cursor));
            self.go(cursor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` is the cursor.
    fn at(text: &str) -> Editor {
        let cursor = text.chars().position(|c| c == '|').unwrap();
        Editor { text: text.replace('|', ""), cursor, anchor: cursor, ..Default::default() }
    }
    fn shown(e: &Editor) -> String {
        format!("{}|{}", e.before(), e.after())
    }
    fn after(text: &str, f: impl Fn(&mut Editor)) -> String {
        let mut e = at(text);
        f(&mut e);
        shown(&e)
    }

    #[test]
    fn moves() {
        use Move::*;
        for (from, to, end) in [
            ("aλ|b", Left, "a|λb"),
            ("|a", Left, "|a"),
            ("a|", Right, "a|"),
            ("sin(x_1)|", WordLeft, "sin(x_|1)"),
            ("|  sin(x)", WordRight, "  sin|(x)"),
            ("a\nbc|d\ne", LineStart, "a\n|bcd\ne"),
            ("a\nbc|d\ne", LineEnd, "a\nbcd|\ne"),
        ] {
            assert_eq!(after(from, |e| e.go_to(to)), end);
        }
        assert_eq!(after("abc\nd\nef|g", |e| assert!(e.go_line(true))), "abc\nd|\nefg");
        assert_eq!(after("ab|c\nd", |e| assert!(!e.go_line(true) && e.go_line(false))), "abc\nd|");
    }
    #[test]
    fn kill_ring() {
        let mut e = at("one two| three");
        e.kill(Move::WordLeft);
        e.kill(Move::WordLeft);
        assert_eq!(shown(&e), "| three");
        e.go_to(Move::LineEnd);
        e.yank();
        assert_eq!(shown(&e), " threeone two|", "kills one after the other are one entry");
        e.kill(Move::LineStart);
        e.yank();
        e.yank_next();
        assert_eq!(shown(&e), "one two|");
        e.yank_next();
        assert_eq!(shown(&e), " threeone two|");
        e.go_to(Move::Left);
        e.yank_next();
        assert_eq!(shown(&e), " threeone tw|o", "only directly after a yank");
    }
    #[test]
    fn kills_and_deletes() {
        assert_eq!(after("a|b\nc", |e| e.kill(Move::LineEnd)), "a|\nc");
        assert_eq!(after("a|\nc", |e| e.kill(Move::LineEnd)), "a|c");
        assert_eq!(after("x = sin(1) |+", |e| e.kill_back()), "x = |+");
        assert_eq!(after("aλ|b", |e| e.delete(Move::Left)), "a|b");
        assert_eq!(after("a|λb", |e| e.delete(Move::Right)), "a|b");
        let mut e = at("abcd|");
        e.place(1, 3);
        e.kill_back();
        assert_eq!(shown(&e), "a|d");
        e.yank();
        assert_eq!(shown(&e), "abc|d");
    }
    #[test]
    fn pairs() {
        assert_eq!(after("f|([a (b)] c)", Editor::go_to_pair), "f([a (b)] c|)");
        assert_eq!(after("f([a (b)]| c)", Editor::go_to_pair), "f(|[a (b)] c)");
        assert_eq!(after("(a|", Editor::go_to_pair), "(a|");
        assert_eq!(after("(|a", Editor::go_to_pair), "(|a");
    }
    #[test]
    fn exchange() {
        assert_eq!(after("ab|c", Editor::exchange), "acb|");
        assert_eq!(after("abc|", Editor::exchange), "acb|");
        assert_eq!(after("|abc", Editor::exchange), "|abc");
        assert_eq!(after("a|", Editor::exchange), "a|");
    }
    #[test]
    fn undo_and_redo() {
        let mut e = at("|");
        for c in ["a", "b", "c"] {
            e.insert(c);
        }
        e.kill(Move::LineStart);
        e.undo(true);
        assert_eq!(shown(&e), "abc|");
        e.undo(true);
        assert_eq!(shown(&e), "|", "typed characters are one step");
        e.undo(true);
        e.undo(false);
        assert_eq!(e.text, "abc");
    }
}
