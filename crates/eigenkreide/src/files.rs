// SPDX-License-Identifier: MPL-2.0
//! The files of the current folder. It is the folder of the process, which `cd` changes.
use crate::Action;
use eframe::egui::{self, Label, RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

/// The time between looks at the folder.
const LOOK: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    name: String,
    folder: bool,
}

/// The content of a folder when it was read.
#[derive(Default)]
struct Content {
    entries: Vec<Entry>,
    changed: Option<SystemTime>,
    error: Option<String>,
}

struct Row {
    path: PathBuf,
    name: String,
    folder: bool,
    depth: usize,
}

#[derive(Default)]
pub struct Files {
    /// The search path of the interpreter.
    pub path: HashSet<PathBuf>,
    folder: PathBuf,
    looked: Option<Instant>,
    /// The folders that were expanded, also when they are not visible now.
    open: HashSet<PathBuf>,
    /// The folders that were read: the current one and the visible open ones.
    contents: HashMap<PathBuf, Content>,
    rows: Vec<Row>,
    /// The file that was asked for, and if it is to be scrolled into view.
    shown: Option<(PathBuf, bool)>,
}

/// Folders first, without hidden files.
fn list(folder: &Path) -> Result<Vec<Entry>, String> {
    let mut all: Vec<Entry> = fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| Entry { name: e.file_name().to_string_lossy().into_owned(), folder: e.path().is_dir() })
        .filter(|e| !e.name.starts_with('.'))
        .collect();
    all.sort_by_cached_key(|e| (!e.folder, e.name.to_lowercase(), e.name.clone()));
    Ok(all)
}

/// A text between single quotes of the language.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn has_extension(name: &str, extension: &str) -> bool {
    Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

impl Content {
    fn read(folder: &Path, changed: Option<SystemTime>) -> Self {
        let (entries, error) = match list(folder) {
            Ok(all) => (all, None),
            Err(e) => (vec![], Some(e)),
        };
        Self { entries, changed, error }
    }
}

impl Files {
    /// Reads the visible folders that changed. A running program can move for a short time, so the folder waits.
    fn look(&mut self, running: bool) {
        let folder = match std::env::current_dir() {
            Ok(f) if !running || self.looked.is_none() => f,
            _ => self.folder.clone(),
        };
        let moved = folder != self.folder;
        if !moved && self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        self.folder = folder;
        self.read_all(true);
    }

    /// Goes through the visible tree; known folders are read again only when that is asked and they changed.
    fn read_all(&mut self, again: bool) {
        let mut old = std::mem::take(&mut self.contents);
        self.rows.clear();
        self.read(self.folder.clone(), 0, again, &mut old);
    }
    fn read(&mut self, folder: PathBuf, depth: usize, again: bool, old: &mut HashMap<PathBuf, Content>) {
        let changed = fs::metadata(&folder).and_then(|m| m.modified()).ok();
        // The time has a limited resolution, so a folder that changed just now is read again.
        let recent = changed.and_then(|t| t.elapsed().ok()).is_none_or(|t| t < 3 * LOOK);
        let known = old.remove(&folder).filter(|c| !again || (!recent && c.changed == changed));
        let content = known.unwrap_or_else(|| Content::read(&folder, changed));
        for e in &content.entries {
            let path = folder.join(&e.name);
            let open = e.folder && self.open.contains(&path);
            self.rows.push(Row { path: path.clone(), name: e.name.clone(), folder: e.folder, depth });
            if open {
                self.read(path, depth + 1, again, old);
            }
        }
        self.contents.insert(folder, content);
    }
    fn toggle(&mut self, folder: &Path) {
        if !self.open.remove(folder) {
            self.open.insert(folder.to_path_buf());
        }
        self.read_all(false);
    }
    /// The path in the tree, when the tree can show the file.
    fn place(&self, file: &Path) -> Option<PathBuf> {
        let path = file.canonicalize().ok()?;
        let hidden = |p: &Path| p.iter().any(|n| n.to_string_lossy().starts_with('.'));
        let below = path.strip_prefix(self.folder.canonicalize().ok()?).ok().filter(|b| !hidden(b))?;
        Some(self.folder.join(below))
    }
    pub fn holds(&self, file: &Path) -> bool {
        self.place(file).is_some()
    }
    /// Opens the folders above a file and marks it.
    pub fn reveal(&mut self, file: &Path) {
        let Some(path) = self.place(file) else { return };
        let above = path.ancestors().skip(1).take_while(|p| *p != self.folder);
        self.open.extend(above.map(Path::to_owned));
        self.shown = Some((path, true));
        self.read_all(true);
    }
    /// The name for a command, without the current folder.
    fn short(&self, path: &Path) -> String {
        path.strip_prefix(&self.folder).unwrap_or(path).to_string_lossy().into_owned()
    }

    pub fn show(&mut self, ui: &mut Ui, running: bool, actions: &mut Vec<Action>) {
        self.look(running);
        ui.ctx().request_repaint_after(2 * LOOK);
        ui.horizontal(|ui| {
            let up = ui.add_enabled(!running && self.folder.parent().is_some(), egui::Button::new("Up"));
            if up.on_hover_text("Parent folder").clicked() {
                actions.push(Action::Folder("..".into()));
            }
            if ui.button("New").on_hover_text("New file in the editor").clicked() {
                actions.push(Action::New);
            }
            let path = self.folder.to_string_lossy();
            let text = crate::end_of(ui, &path, ui.available_width());
            ui.add(Label::new(RichText::new(text).strong()).extend()).on_hover_text(path);
        });
        if let Some(e) = self.contents.get(&self.folder).and_then(|c| c.error.as_ref()) {
            ui.weak(e);
        }
        let (mut toggled, mut clicked) = (None, false);
        let height = crate::row_height(ui);
        let mut table = TableBuilder::new(ui).id_salt("files").striped(true).sense(Sense::click());
        if let Some((path, scroll @ true)) = &mut self.shown
            && let Some(k) = self.rows.iter().position(|r| r.path == *path)
        {
            *scroll = false;
            table = table.scroll_to_row(k, Some(egui::Align::Center));
        }
        table.column(Column::remainder().clip(true)).column(Column::exact(34.0)).body(|body| {
            body.rows(height, self.rows.len(), |mut row| {
                let e = &self.rows[row.index()];
                row.set_selected(self.shown.as_ref().is_some_and(|s| s.0 == e.path));
                let line = egui::Layout::left_to_right(egui::Align::Center);
                let name = |ui: &mut Ui| {
                    ui.add_space(e.depth as f32 * ui.spacing().indent);
                    let (_, icon) =
                        ui.allocate_exact_size(egui::Vec2::splat(ui.spacing().icon_width * 0.8), Sense::hover());
                    if e.folder {
                        let open = self.open.contains(&e.path);
                        egui::collapsing_header::paint_default_icon(ui, if open { 1.0 } else { 0.0 }, &icon);
                    }
                    let text = format!("{}{}", e.name, if e.folder { "/" } else { "" });
                    ui.add(Label::new(text).selectable(false).truncate());
                    if let Some(e) = self.contents.get(&e.path).and_then(|c| c.error.as_ref()) {
                        ui.add(Label::new(RichText::new(e).weak()).selectable(false).truncate());
                    }
                };
                row.col(|ui| drop(ui.with_layout(line, name)));
                let code = !e.folder && has_extension(&e.name, "m");
                let place = if e.folder { Some(&*e.path) } else { e.path.parent().filter(|_| code) };
                let found = place.is_some_and(|p| self.path.contains(p));
                row.col(|ui| {
                    if found {
                        ui.add(Label::new(RichText::new("path").weak()).selectable(false));
                    }
                });
                let r = row.response();
                clicked |= r.clicked();
                let r = if found { r.on_hover_text("On the search path") } else { r };
                r.context_menu(|ui| {
                    crate::paths::items(ui, Some(&e.path), "");
                    if e.folder {
                        ui.separator();
                        if ui.add_enabled(!running, egui::Button::new("Set as current folder")).clicked() {
                            actions.push(Action::Folder(self.short(&e.path)));
                            ui.close();
                        }
                    }
                });
                if e.folder {
                    // The second click of a double click takes back the first one.
                    if r.clicked() {
                        toggled = Some(e.path.clone());
                    }
                    if r.double_clicked() && !running {
                        actions.push(Action::Folder(self.short(&e.path)));
                    }
                } else if !r.double_clicked() {
                } else if code {
                    actions.push(Action::OpenFile(e.path.clone(), None));
                } else if has_extension(&e.name, "mat") && !running {
                    actions.push(Action::Load(self.short(&e.path)));
                }
            });
        });
        if clicked {
            self.shown = None;
        }
        if let Some(f) = toggled {
            self.toggle(&f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_of_the_list() {
        let dir = std::env::temp_dir().join(format!("kreide-files-{}", std::process::id()));
        fs::create_dir_all(dir.join("zoo")).unwrap();
        for f in ["b.m", "A.mat", ".hidden"] {
            fs::write(dir.join(f), "").unwrap();
        }
        let names: Vec<_> = list(&dir).unwrap().into_iter().map(|e| (e.name, e.folder)).collect();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(names, [("zoo".into(), true), ("A.mat".into(), false), ("b.m".into(), false)]);
        assert!(list(&dir).is_err());
        assert_eq!(quoted("it's"), "'it''s'");
        assert!(has_extension("a.MAT", "mat") && !has_extension("mat", "mat"));
    }
    #[test]
    fn a_tree_reads_only_open_folders() {
        let dir = std::env::temp_dir().join(format!("kreide-tree-{}", std::process::id()));
        fs::create_dir_all(dir.join("a/deep")).unwrap();
        fs::create_dir_all(dir.join("b")).unwrap();
        fs::write(dir.join("a/deep/x.m"), "").unwrap();
        let mut f = Files { folder: dir.clone(), ..Files::default() };
        f.read_all(true);
        let shown = |f: &Files| f.rows.iter().map(|r| format!("{}{}", r.depth, r.name)).collect::<Vec<_>>().join(" ");
        assert_eq!((shown(&f).as_str(), f.contents.len()), ("0a 0b", 1));
        f.toggle(&dir.join("a"));
        f.toggle(&dir.join("a/deep"));
        assert_eq!((shown(&f).as_str(), f.contents.len()), ("0a 1deep 2x.m 0b", 3));
        fs::write(dir.join("a/deep/y.m"), "").unwrap();
        f.read_all(true);
        assert_eq!(shown(&f), "0a 1deep 2x.m 2y.m 0b", "a refresh keeps the open folders");
        f.toggle(&dir.join("a"));
        assert_eq!(shown(&f), "0a 0b");
        f.toggle(&dir.join("a"));
        assert_eq!(shown(&f), "0a 1deep 2x.m 2y.m 0b");
        assert_eq!(f.short(&dir.join("a/deep")), "a/deep");
        fs::remove_dir_all(&dir).unwrap();
        f.read_all(true);
        assert!(f.rows.is_empty() && f.contents[&dir].error.is_some());
    }
}
