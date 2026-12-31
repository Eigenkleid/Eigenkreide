// SPDX-License-Identifier: MPL-2.0
//! The colors of the editor.
use eframe::egui::{Color32, FontId, TextFormat, text::LayoutJob};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Class {
    Plain,
    Keyword,
    Comment,
    Text,
    Number,
}

const KEYWORDS: [&str; 26] = [
    "arguments",
    "break",
    "case",
    "catch",
    "classdef",
    "continue",
    "else",
    "elseif",
    "end",
    "enumeration",
    "events",
    "for",
    "function",
    "global",
    "if",
    "methods",
    "otherwise",
    "parfor",
    "persistent",
    "properties",
    "return",
    "spmd",
    "switch",
    "try",
    "until",
    "while",
];
/// Words that are keywords only at the start of a line in a class or a function.
const BLOCKS: [&str; 5] = ["arguments", "enumeration", "events", "methods", "properties"];

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The parts of the text that are not plain.
pub fn parts(text: &str) -> Vec<(Range<usize>, Class)> {
    let mut out = Vec::new();
    let mut start = 0;
    // The start and the depth of a block comment.
    let mut block: Option<(usize, usize)> = None;
    for line in text.split_inclusive('\n') {
        let end = start + line.trim_end_matches('\n').len();
        let mark = line.trim();
        if mark == "%{" {
            let (from, depth) = block.unwrap_or((start, 0));
            block = Some((from, depth + 1));
        } else if let (Some((from, depth)), "%}") = (block, mark) {
            block = (depth > 1).then_some((from, depth - 1));
            if block.is_none() {
                out.push((from..end, Class::Comment));
            }
        } else if block.is_none() {
            code(&text[start..end], start, &mut out);
        }
        start += line.len();
    }
    if let Some((from, _)) = block {
        out.push((from..text.len(), Class::Comment));
    }
    out
}

fn code(line: &str, start: usize, out: &mut Vec<(Range<usize>, Class)>) {
    let b = line.as_bytes();
    let mut k = 0;
    let mut depth = 0;
    let mut add = |r: Range<usize>, c| out.push((start + r.start..start + r.end, c));
    while k < b.len() {
        let from = k;
        let before = k.checked_sub(1).map(|p| b[p]);
        match b[k] {
            b'%' => return add(k..b.len(), Class::Comment),
            b'.' if line[k..].starts_with("...") => {
                if k + 3 < b.len() {
                    add(k + 3..b.len(), Class::Comment);
                }
                return;
            }
            // A quote directly after a value transposes it.
            b'\'' if before.is_some_and(|p| is_word(p) || p >= 128 || b")]}'\".".contains(&p)) => k += 1,
            quote @ (b'\'' | b'"') => {
                k += 1;
                while k < b.len() {
                    if b[k] == quote && b.get(k + 1) == Some(&quote) {
                        k += 2;
                    } else if b[k] == quote {
                        k += 1;
                        break;
                    } else {
                        k += 1;
                    }
                }
                add(from..k, Class::Text);
            }
            c if c.is_ascii_digit() || (c == b'.' && b.get(k + 1).is_some_and(u8::is_ascii_digit)) => {
                while k < b.len()
                    && (is_word(b[k]) || b[k] == b'.' || (b"+-".contains(&b[k]) && b"eEdD".contains(&b[k - 1])))
                {
                    // The dot of an operator such as .* is not a part of the number.
                    if b[k] == b'.' && b.get(k + 1).is_some_and(|n| b"*/\\^'".contains(n)) {
                        break;
                    }
                    k += 1;
                }
                add(from..k, Class::Number);
            }
            c if is_word(c) => {
                while k < b.len() && is_word(b[k]) {
                    k += 1;
                }
                let word = &line[from..k];
                let first = line[..from].trim().is_empty();
                // "end" in parentheses is an index, and a word after a dot is a field.
                let own = before == Some(b'.') || (word == "end" && depth > 0) || (BLOCKS.contains(&word) && !first);
                if KEYWORDS.contains(&word) && !own {
                    add(from..k, Class::Keyword);
                }
            }
            c => {
                depth += i32::from(b"([{".contains(&c)) - i32::from(b")]}".contains(&c));
                k += 1;
            }
        }
    }
}

pub fn job(text: &str, font: &FontId, plain: Color32, dark: bool) -> LayoutJob {
    let color = |c| match (c, dark) {
        (Class::Plain, _) => plain,
        (Class::Keyword, true) => Color32::from_rgb(110, 170, 255),
        (Class::Keyword, false) => Color32::from_rgb(0, 50, 200),
        (Class::Comment, true) => Color32::from_rgb(120, 185, 110),
        (Class::Comment, false) => Color32::from_rgb(20, 120, 30),
        (Class::Text, true) => Color32::from_rgb(225, 150, 235),
        (Class::Text, false) => Color32::from_rgb(150, 30, 170),
        (Class::Number, true) => Color32::from_rgb(230, 180, 110),
        (Class::Number, false) => Color32::from_rgb(160, 80, 0),
    };
    let mut job = LayoutJob::default();
    let mut add = |r: Range<usize>, c| {
        if !r.is_empty() {
            job.append(&text[r], 0.0, TextFormat::simple(font.clone(), color(c)));
        }
    };
    let mut at = 0;
    for (r, c) in parts(text) {
        add(at..r.start, Class::Plain);
        at = r.end;
        add(r, c);
    }
    add(at..text.len(), Class::Plain);
    job.wrap.max_width = f32::INFINITY;
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        let name = |c| match c {
            Class::Keyword => 'k',
            Class::Comment => 'c',
            Class::Text => 't',
            Class::Number => 'n',
            Class::Plain => 'p',
        };
        parts(text).into_iter().map(|(r, c)| format!("{}:{}", name(c), &text[r])).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn classes_of_parts() {
        for (text, end) in [
            ("for k = 1:end", "k:for|n:1|k:end"),
            ("x(end) = s.end; end", "k:end"),
            ("a' + 'it''s' % c", "t:'it''s'|c:% c"),
            ("[a' 'b'] \"x%y\"", "t:'b'|t:\"x%y\""),
            ("λ' + λ", ""),
            ("y = 1.5e-3.*2.' + x1", "n:1.5e-3|n:2"),
            ("f(1, ... rest", "n:1|c: rest"),
            ("properties (Access = private)", "k:properties"),
            ("p = properties(x)", ""),
            ("a\n%{\nfor\n%}\nif", "c:%{\nfor\n%}|k:if"),
            ("%{\nfor", "c:%{\nfor"),
            ("'open", "t:'open"),
        ] {
            assert_eq!(shown(text), end, "{text}");
        }
    }
    #[test]
    fn job_has_the_same_text() {
        let text = "for λ = 1\n  'ü' % ß\nend\n";
        assert_eq!(job(text, &FontId::monospace(12.0), Color32::BLACK, true).text, text);
    }
}
