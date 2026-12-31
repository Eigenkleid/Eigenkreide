// SPDX-License-Identifier: MPL-2.0
use kreide_engine::HistoryFile;
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub const MAX_ENTRIES: usize = 1000;
/// The time between looks for the commands of other programs.
const LOOK: Duration = Duration::from_secs(1);

/// Earlier commands, also those of other programs with the same file.
#[derive(Default)]
pub struct History {
    pub entries: Vec<String>,
    file: Option<HistoryFile>,
    looked: Option<Instant>,
}

impl History {
    /// The file of the program `eigenkleid`.
    pub fn shared(limit: usize) -> Self {
        Self { file: HistoryFile::open(None, limit), ..Self::default() }
    }
    pub fn open(file: &Path) -> Self {
        Self { file: HistoryFile::open(Some(file), MAX_ENTRIES), ..Self::default() }
    }
    /// Takes the new entries of the file. The places of entries change.
    pub fn look(&mut self) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        for e in self.file.as_mut().map(|f| f.read()).unwrap_or_default() {
            self.push(e);
        }
    }
    fn push(&mut self, entry: String) {
        self.entries.retain(|e| *e != entry);
        self.entries.push(entry);
    }
    pub fn add(&mut self, code: &str) {
        // The program eigenkleid does not keep single characters either.
        if code.len() < 2 {
            return;
        }
        if let Some(f) = &mut self.file {
            f.add(code);
        }
        self.push(code.to_owned());
    }
    /// The newest entry before `from` that starts with `prefix`, or the oldest after it.
    pub fn find(&self, from: usize, back: bool, prefix: &str) -> Option<usize> {
        let matches = |k: &usize| self.entries[*k].starts_with(prefix);
        if back { (0..from).rev().find(matches) } else { (from + 1..self.entries.len()).find(matches) }
    }
    /// The nearest entry that contains `text`, and the place of the text in it. Without capital letters in `text`,
    /// all letters match. An entry equal to `not` is left out.
    pub fn search(&self, from: usize, back: bool, text: &str, not: Option<&str>) -> Option<(usize, usize)> {
        let exact = text.chars().any(char::is_uppercase);
        let same = |a: char, b: char| a == b || (!exact && a.to_lowercase().eq(b.to_lowercase()));
        let place = |e: &str| {
            let (e, t): (Vec<char>, Vec<char>) = (e.chars().collect(), text.chars().collect());
            e.windows(t.len().max(1)).position(|w| w.iter().zip(&t).all(|(a, b)| same(*a, *b)))
        };
        let test = |k: usize| {
            let e = &self.entries[k];
            if not == Some(e) { None } else { place(e).map(|p| (k, p)) }
        };
        let end = self.entries.len();
        if back { (0..end.min(from + 1)).rev().find_map(test) } else { (from..end).find_map(test) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_programs_with_one_file() {
        let file = std::env::temp_dir().join(format!("kreide-history-{}", std::process::id()));
        let (mut a, mut b) = (History::open(&file), History::open(&file));
        a.add("x = 1");
        a.add("λ");
        b.look();
        b.add("for k = 1:3\n  k\nend");
        b.add("x = 1");
        a.looked = None;
        a.look();
        assert_eq!(a.entries, ["λ", "for k = 1:3\n  k\nend", "x = 1"]);
        assert_eq!(a.entries, b.entries);
        let _ = std::fs::remove_file(&file);
    }
    #[test]
    fn search_by_prefix() {
        let h = History { entries: ["a1", "b", "a2"].map(String::from).to_vec(), ..Default::default() };
        assert_eq!(h.find(3, true, "a"), Some(2));
        assert_eq!(h.find(2, true, "a"), Some(0));
        assert_eq!(h.find(0, true, "a"), None);
        assert_eq!(h.find(0, false, "a"), Some(2));
    }
    #[test]
    fn search_inside() {
        let h = History { entries: ["x = Sin(1)", "b", "sin(2)"].map(String::from).to_vec(), ..Default::default() };
        assert_eq!(h.search(3, true, "sin", None), Some((2, 0)));
        assert_eq!(h.search(2, true, "sin", Some("sin(2)")), Some((0, 4)));
        assert_eq!(h.search(0, false, "sin", Some("x = Sin(1)")), Some((2, 0)));
        assert_eq!(h.search(3, true, "Sin", None), Some((0, 4)));
        assert_eq!(h.search(3, true, "none", None), None);
    }
}
