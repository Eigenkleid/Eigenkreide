// SPDX-License-Identifier: MPL-2.0
//! Files in the editor.
use crate::{Action, files::quoted, syntax};
use eframe::egui::{
    self, Align, Align2, Color32, Context, FontId, Rect, RichText, TextEdit, TextStyle, Ui, pos2,
    text::{CCursor, CCursorRange, LayoutJob},
    vec2,
};
use std::{
    collections::HashSet,
    fs, io,
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

const LOOK: Duration = Duration::from_secs(1);
const MAX_BYTES: u64 = 4 << 20;

/// The text field of a file.
pub fn field(id: usize) -> egui::Id {
    egui::Id::unique(("editor", id))
}

/// How the file has its text; it is written in the same way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Format {
    latin1: bool,
    crlf: bool,
}

pub struct Doc {
    pub path: Option<PathBuf>,
    pub text: String,
    /// The text in the file.
    saved: String,
    format: Format,
    /// The time of the file when it was read or written.
    time: Option<SystemTime>,
    looked: Instant,
    /// The line to show next, from 1.
    pub go: Option<usize>,
    fresh: bool,
    /// The characters that the search found, and if they are to be scrolled into view.
    pub found: Option<Range<usize>>,
    scroll: bool,
    /// The file does not have the text yet, although the text is the same.
    unsaved: bool,
    colors: Option<(FontId, bool, LayoutJob)>,
}

fn decode(bytes: Vec<u8>) -> (String, Format) {
    let (text, latin1) = match String::from_utf8(bytes) {
        Ok(t) => (t, false),
        Err(e) => (e.into_bytes().into_iter().map(char::from).collect(), true),
    };
    // Only a file with the same end at all lines can be written back.
    let lines = text.matches('\n').count();
    let crlf = lines > 0 && text.matches("\r\n").count() == lines;
    (if crlf { text.replace("\r\n", "\n") } else { text }, Format { latin1, crlf })
}
fn encode(text: &str, f: Format) -> Vec<u8> {
    let text = if f.crlf { text.replace('\n', "\r\n") } else { text.to_owned() };
    let latin1 = || text.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect::<Option<Vec<u8>>>();
    // A character that the old format does not have makes the file UTF-8.
    f.latin1.then(latin1).flatten().unwrap_or(text.into_bytes())
}
fn time(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Default for Doc {
    fn default() -> Self {
        Self {
            path: None,
            text: String::new(),
            saved: String::new(),
            format: Format::default(),
            time: None,
            looked: Instant::now(),
            go: None,
            fresh: true,
            found: None,
            scroll: false,
            unsaved: false,
            colors: None,
        }
    }
}

impl Doc {
    pub fn open(path: &Path) -> io::Result<Self> {
        let info = fs::metadata(path)?;
        if !info.is_file() || info.len() > MAX_BYTES {
            return Err(io::Error::other("the editor opens only files with at most 4 MB"));
        }
        let (text, format) = decode(fs::read(path)?);
        let path = Some(path.to_path_buf());
        Ok(Self { path, saved: text.clone(), text, format, time: info.modified().ok(), ..Self::default() })
    }
    /// Does not take the keyboard when it is shown.
    pub fn quiet(self) -> Self {
        Self { fresh: false, ..self }
    }
    /// Reads and removes the changes that an earlier session kept in this file.
    pub fn take_unsaved(file: &Path) -> Vec<Self> {
        let list = fs::read(file).ok().and_then(|b| serde_json::from_slice::<Vec<(String, String)>>(&b).ok());
        let Some(list) = list else { return vec![] };
        let _ = fs::remove_file(file);
        let doc = |(path, text): (String, String)| {
            let path = (!path.is_empty()).then(|| PathBuf::from(path));
            let known = path.as_deref().and_then(|p| Self::open(p).ok()).unwrap_or_default();
            Self { path, text, unsaved: true, ..known }
        };
        list.into_iter().map(doc).collect()
    }
    /// Adds changes to the file for the next session.
    pub fn keep_unsaved<'a>(file: &Path, docs: impl Iterator<Item = &'a Self>) -> io::Result<()> {
        let old = fs::read(file).ok().and_then(|b| serde_json::from_slice::<Vec<(String, String)>>(&b).ok());
        let mut list = old.unwrap_or_default();
        let count = list.len();
        let path = |d: &Self| d.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        list.extend(docs.filter(|d| d.is_changed()).map(|d| (path(d), d.text.clone())));
        if list.len() == count { Ok(()) } else { fs::write(file, serde_json::to_vec(&list)?) }
    }
    pub fn name(&self) -> String {
        let name = self.path.as_ref().and_then(|p| p.file_name());
        name.map_or("untitled.m".into(), |n| n.to_string_lossy().into_owned())
    }
    /// The next save writes a file with this name.
    pub fn rename(&mut self, path: &Path) {
        self.path = Some(path.to_path_buf());
        self.time = time(path);
        // The dialog asked before it gave the name of an existing file.
        self.unsaved = true;
    }
    pub fn is_changed(&self) -> bool {
        self.unsaved || self.text != self.saved
    }
    /// Another program wrote the file.
    pub fn is_stale(&self) -> bool {
        self.path.as_deref().and_then(time).is_some_and(|t| Some(t) != self.time)
    }
    pub fn save(&mut self) -> io::Result<()> {
        let path = self.path.as_ref().ok_or_else(|| io::Error::other("the file has no name"))?;
        fs::write(path, encode(&self.text, self.format))?;
        self.time = time(path);
        self.saved.clone_from(&self.text);
        self.unsaved = false;
        Ok(())
    }
    /// The selected text.
    pub fn selected(&self, ctx: &Context, id: usize) -> String {
        let state = egui::text_edit::TextEditState::load(ctx, field(id));
        let range = state.and_then(|s| s.cursor.char_range()).map(|r| r.as_sorted_char_range()).unwrap_or_default();
        self.text.chars().skip(range.start.0).take(range.end.0 - range.start.0).collect()
    }
    /// The selected text, or the line with the cursor.
    pub fn selection(&self, ctx: &Context, id: usize) -> String {
        let text = self.selected(ctx, id);
        if !text.is_empty() {
            return text;
        }
        let state = egui::text_edit::TextEditState::load(ctx, field(id));
        let at = state.and_then(|s| s.cursor.char_range()).map_or(0, |r| r.primary.index.0);
        let line = self.text.chars().take(at).filter(|c| *c == '\n').count();
        self.text.split('\n').nth(line).unwrap_or_default().to_owned()
    }
    pub fn show_match(&mut self, found: Option<Range<usize>>) {
        self.scroll = found.is_some();
        self.found = found;
    }
    /// Selects the last match and gives the keyboard to the text.
    pub fn end_search(&mut self, ctx: &Context, id: usize) {
        if let Some(r) = self.found.take() {
            let mut state = egui::text_edit::TextEditState::load(ctx, field(id)).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(r.start), CCursor::new(r.end))));
            state.store(ctx, field(id));
        }
        ctx.memory_mut(|m| m.request_focus(field(id)));
    }
    /// Takes the new text of the file, if there are no own changes.
    fn follow(&mut self) {
        if self.looked.elapsed() < LOOK {
            return;
        }
        self.looked = Instant::now();
        if self.is_changed() || !self.is_stale() {
            return;
        }
        if let Some(new) = self.path.as_deref().and_then(|p| Self::open(p).ok()) {
            (self.text, self.saved, self.format, self.time) = (new.text, new.saved, new.format, new.time);
        }
    }

    /// The command that runs the file.
    pub fn command(&self, folder: &Path, search: &HashSet<PathBuf>, variables: &[&str]) -> Option<String> {
        let path = self.path.as_ref()?;
        let (parent, name) = (path.parent()?, path.file_stem()?.to_string_lossy().into_owned());
        let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !variables.contains(&name.as_str());
        if parent == folder && is_name {
            return Some(name);
        }
        // run does not call the function of a file.
        if is_name && has_function(&self.text) {
            let known = search.contains(parent);
            let add = format!("addpath({}); ", quoted(&parent.to_string_lossy()));
            return Some(if known { name } else { add + &name });
        }
        Some(format!("run({})", quoted(&path.to_string_lossy())))
    }

    pub fn show(&mut self, ui: &mut Ui, id: usize, running: bool, actions: &mut Vec<Action>) {
        self.follow();
        ui.ctx().request_repaint_after(2 * LOOK);
        let field = field(id);
        ui.horizontal(|ui| {
            if ui.add_enabled(!running, egui::Button::new("Run")).on_hover_text("Save and run").clicked() {
                actions.push(Action::RunDoc(id));
            }
            if ui.add_enabled(self.is_changed(), egui::Button::new("Save")).clicked() {
                actions.push(Action::Save(id));
            }
            if ui.button("Save as...").clicked() {
                actions.push(Action::SaveAs(id));
            }
            if self.is_changed() && self.is_stale() {
                ui.colored_label(ui.visuals().warn_fg_color, "Another program changed the file");
            }
            let path = self.path.as_ref().map(|p| p.to_string_lossy()).unwrap_or_default();
            ui.add(egui::Label::new(RichText::new(path).weak()).truncate());
        });
        egui::ScrollArea::both().id_salt(field).auto_shrink(false).show(ui, |ui| self.text(ui, field));
    }

    fn text(&mut self, ui: &mut Ui, field: egui::Id) {
        let font = TextStyle::Monospace.resolve(ui.style());
        let (plain, dark) = (ui.visuals().text_color(), ui.visuals().dark_mode);
        let lines = self.text.matches('\n').count() + 1;
        let digit = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
        let gutter = digit * (lines.to_string().len().max(3) as f32 + 1.5);
        let colors = &mut self.colors;
        let mut layout = |ui: &Ui, text: &dyn egui::TextBuffer, _: f32| {
            let good = |c: &(FontId, bool, LayoutJob)| c.0 == font && c.1 == dark && c.2.text == text.as_str();
            if !colors.as_ref().is_some_and(good) {
                *colors = Some((font.clone(), dark, syntax::job(text.as_str(), &font, plain, dark)));
            }
            let job = colors.as_ref().map(|c| c.2.clone()).unwrap_or_default();
            ui.fonts_mut(|f| f.layout_job(job))
        };
        if let Some(line) = self.go {
            let at: usize =
                self.text.split_inclusive('\n').take(line.saturating_sub(1)).map(|l| l.chars().count()).sum();
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), field).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::one(CCursor::new(at))));
            state.store(ui.ctx(), field);
        }
        let space = ui.available_size();
        let out = ui
            .horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(gutter);
                TextEdit::multiline(&mut self.text)
                    .id(field)
                    .frame(egui::Frame::NONE)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .min_size(vec2(space.x - gutter, space.y))
                    .layouter(&mut layout)
                    .show(ui)
            })
            .inner;
        ui.ctx().accesskit_node_builder(field, |n| n.set_label("Editor"));
        if std::mem::take(&mut self.fresh) || self.go.is_some() {
            out.response.request_focus();
        }
        if let Some(line) = self.go.take()
            && let Some(row) = out.galley.rows.get(line - 1)
        {
            ui.scroll_to_rect(row.rect().translate(out.galley_pos.to_vec2()), Some(Align::Center));
        }
        if let Some(r) = &self.found {
            let at = |k| out.galley.pos_from_cursor(CCursor::new(k)).translate(out.galley_pos.to_vec2());
            let mark = at(r.start).union(at(r.end));
            let color = ui.visuals().warn_fg_color;
            ui.painter().rect_filled(mark, 2.0, color.gamma_multiply(0.3));
            if std::mem::take(&mut self.scroll) {
                ui.scroll_to_rect(mark, Some(Align::Center));
            }
        }
        // The numbers stay at the left edge when the text moves to the side.
        let clip = ui.clip_rect();
        let strip = Rect::from_min_max(clip.left_top(), pos2(clip.left() + gutter, clip.bottom()));
        let paint = ui.painter();
        paint.rect_filled(strip, 0.0, ui.visuals().panel_fill);
        let weak: Color32 = ui.visuals().weak_text_color();
        let top = clip.top() - out.galley_pos.y;
        let first = out.galley.rows.partition_point(|r| r.rect().bottom() < top);
        for (k, row) in out.galley.rows.iter().enumerate().skip(first) {
            let y = out.galley_pos.y + row.rect().top();
            if y > clip.bottom() {
                break;
            }
            let at = pos2(strip.right() - digit, y);
            paint.text(at, Align2::RIGHT_TOP, (k + 1).to_string(), font.clone(), weak);
        }
    }
}

/// The first statement of the file starts a function or a class.
fn has_function(text: &str) -> bool {
    let comments = syntax::parts(text).into_iter().filter(|p| p.1 == syntax::Class::Comment);
    let mut at = 0;
    for (r, _) in comments {
        if !text[at..r.start].trim().is_empty() {
            break;
        }
        at = r.end;
    }
    let first = text[at..].trim_start().split(|c: char| !c.is_ascii_alphanumeric()).next();
    matches!(first, Some("function" | "classdef"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_of_files() {
        for (bytes, text) in [
            (&b"a\r\nb\r\n"[..], "a\nb\n"),
            (b"a\r\nb\n", "a\r\nb\n"),
            (b"% \xfc", "% ü"),
            ("% ü\n".as_bytes(), "% ü\n"),
            (b"", ""),
        ] {
            let (t, f) = decode(bytes.to_vec());
            assert_eq!(t, text);
            assert_eq!(encode(&t, f), bytes);
        }
        assert_eq!(encode("λ", Format { latin1: true, crlf: false }), "λ".as_bytes());
    }
    #[test]
    fn commands_that_run_a_file() {
        let doc = |path: &str, text: &str| Doc { path: Some(path.into()), text: text.into(), ..Doc::default() };
        let run = |d: &Doc| d.command(Path::new("/w"), &["/p".into()].into(), &["x"]).unwrap();
        assert_eq!(run(&doc("/w/a.m", "x = 1")), "a");
        assert_eq!(run(&doc("/w/x.m", "x = 1")), "run('/w/x.m')", "a variable has the name");
        assert_eq!(run(&doc("/w/a b.m", "x = 1")), "run('/w/a b.m')");
        assert_eq!(run(&doc("/o'/a.m", "x = 1")), "run('/o''/a.m')");
        assert_eq!(run(&doc("/p/a.m", "% text\n\nfunction a\n")), "a");
        assert_eq!(run(&doc("/o/a.m", "%{\nx\n%}\nfunction a\n")), "addpath('/o'); a");
        assert!(Doc::default().command(Path::new("/w"), &HashSet::new(), &[]).is_none());
    }
    #[test]
    fn unsaved_changes_survive() {
        let file = std::env::temp_dir().join(format!("kreide-unsaved-{}.json", std::process::id()));
        let docs = ["a = 1", "b = 2"].map(|t| Doc { text: t.into(), ..Doc::default() });
        Doc::keep_unsaved(&file, [Doc::default()].iter()).unwrap();
        assert!(!file.exists(), "nothing to keep");
        for d in &docs {
            Doc::keep_unsaved(&file, std::iter::once(d)).unwrap();
        }
        let all = Doc::take_unsaved(&file);
        assert!(all.iter().map(|d| &d.text).eq(["a = 1", "b = 2"]) && all.iter().all(Doc::is_changed));
        assert!(Doc::take_unsaved(&file).is_empty());
    }
    #[test]
    fn changes_and_other_programs() {
        let file = std::env::temp_dir().join(format!("kreide-doc-{}.m", std::process::id()));
        fs::write(&file, "x = 1").unwrap();
        let mut d = Doc::open(&file).unwrap();
        d.text.push('2');
        assert!(d.is_changed() && !d.is_stale());
        d.save().unwrap();
        assert!(!d.is_changed() && !d.is_stale());
        fs::write(&file, "y").unwrap();
        fs::File::options().write(true).open(&file).unwrap().set_modified(SystemTime::UNIX_EPOCH).unwrap();
        assert!(d.is_stale());
        d.looked -= LOOK;
        d.follow();
        assert_eq!(d.text, "y");
        let _ = fs::remove_file(&file);
    }
}
