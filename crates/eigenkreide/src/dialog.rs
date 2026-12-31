// SPDX-License-Identifier: MPL-2.0
//! Dialogs that a program waits for.

use eframe::egui::{self, Color32, Context, Key, RichText, TextEdit, Ui};
use kreide_engine::{Ask, AskKind, Input};
use std::{path::Path, sync::mpsc::Sender};

pub struct Dialog {
    pub ask: Ask,
    texts: Vec<String>,
    chosen: Vec<usize>,
    /// The first field or button still needs the keyboard.
    fresh: bool,
}

impl Dialog {
    pub fn new(ask: Ask) -> Self {
        let text = |k: usize| ask.defaults.get(k).cloned().unwrap_or_default();
        Self { texts: (0..ask.items.len()).map(text).collect(), chosen: ask.selected.clone(), fresh: true, ask }
    }
    /// Shows the dialog, and gives the answer at its end.
    pub fn show(&mut self, ctx: &Context) -> Option<Input> {
        let mut open = true;
        let title = if self.ask.title.is_empty() { " " } else { &self.ask.title }.to_owned();
        let shown = egui::Window::new(title)
            .id(egui::Id::unique(("dialog", self.ask.id)))
            .open(&mut open)
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(self.ask.kind == AskKind::List)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| self.content(ui));
        let fresh = std::mem::take(&mut self.fresh);
        let answer = shown.and_then(|s| s.inner).flatten();
        let escape = !fresh && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if answer.is_none() && (escape || !open) {
            let label = self.ask.cancel.clone();
            return Some(match self.ask.kind {
                AskKind::Message => reply(vec![], vec![]),
                AskKind::Question if escape && !label.is_empty() => reply(vec![label], vec![]),
                _ => Input::Cancel,
            });
        }
        answer
    }

    fn content(&mut self, ui: &mut Ui) -> Option<Input> {
        let a = &self.ask;
        ui.set_max_width(480.0);
        ui.horizontal(|ui| {
            if let Some((sign, color)) = sign(&a.icon) {
                ui.label(RichText::new(sign).size(26.0).strong().color(color));
            }
            if !a.text.is_empty() {
                ui.add(egui::Label::new(&a.text).wrap());
            }
        });
        match a.kind {
            AskKind::Input => {
                let mut enter = false;
                for (k, prompt) in a.items.iter().enumerate() {
                    ui.label(prompt);
                    let lines = a.lines.get(k).copied().unwrap_or(1);
                    let text = &mut self.texts[k];
                    let field = if lines > 1 {
                        TextEdit::multiline(text).desired_rows(lines)
                    } else {
                        TextEdit::singleline(text)
                    };
                    let r = ui.add(field.desired_width(300.0));
                    if self.fresh && k == 0 {
                        r.request_focus();
                    }
                    enter |= lines <= 1 && r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                }
                let end = self.end(ui, false, true).or(enter.then_some(true))?;
                Some(if end { reply(self.texts.clone(), vec![]) } else { Input::Cancel })
            }
            AskKind::List => {
                let mut twice = false;
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                        for (k, item) in a.items.iter().enumerate() {
                            let r = ui.selectable_label(self.chosen.contains(&k), item);
                            if r.clicked() {
                                let m = ui.input(|i| i.modifiers);
                                let (add, extend) = (a.multiple && (m.command || m.ctrl), a.multiple && m.shift);
                                self.chosen = crate::controls::select(&self.chosen, k, add, extend);
                            }
                            twice |= r.double_clicked();
                        }
                    });
                });
                if a.multiple && ui.button("Select all").clicked() {
                    self.chosen = (0..a.items.len()).collect();
                }
                let end = self.end(ui, self.fresh, !self.chosen.is_empty()).or(twice.then_some(true))?;
                Some(if end { reply(vec![], self.chosen.clone()) } else { Input::Cancel })
            }
            AskKind::Question => {
                ui.horizontal(|ui| {
                    let mut answer = None;
                    for label in &a.items {
                        let r = ui.button(label);
                        if self.fresh && a.defaults.first() == Some(label) {
                            r.request_focus();
                        }
                        if r.clicked() {
                            answer = Some(reply(vec![label.clone()], vec![]));
                        }
                    }
                    answer
                })
                .inner
            }
            _ => {
                let r = ui.button("OK");
                if self.fresh {
                    r.request_focus();
                }
                r.clicked().then(|| reply(vec![], vec![]))
            }
        }
    }

    /// The buttons at the end: true for OK and false for Cancel.
    fn end(&self, ui: &mut Ui, focus: bool, ready: bool) -> Option<bool> {
        let label = |own: &str, usual: &str| if own.is_empty() { usual } else { own }.to_owned();
        ui.horizontal(|ui| {
            let ok = ui.add_enabled(ready, egui::Button::new(label(&self.ask.ok, "OK")));
            if focus {
                ok.request_focus();
            }
            let cancel = ui.button(label(&self.ask.cancel, "Cancel"));
            if ok.clicked() { Some(true) } else { cancel.clicked().then_some(false) }
        })
        .inner
    }
}

fn reply(texts: Vec<String>, indices: Vec<usize>) -> Input {
    Input::Reply { texts, indices }
}

fn sign(icon: &str) -> Option<(&'static str, Color32)> {
    Some(match icon {
        "error" => ("!", Color32::from_rgb(200, 30, 30)),
        "warn" | "warning" => ("!", Color32::from_rgb(210, 140, 0)),
        "help" | "question" => ("?", Color32::from_rgb(40, 110, 200)),
        "info" => ("i", Color32::from_rgb(40, 110, 200)),
        _ => return None,
    })
}

/// The extensions of a filter such as "*.png;*.jpg"; none when it accepts all files.
fn extensions(pattern: &str) -> Vec<String> {
    let all: Vec<_> = pattern.split(';').map(|p| p.trim().trim_start_matches("*.").to_owned()).collect();
    if all.iter().any(|e| e.is_empty() || e.contains('*')) { vec![] } else { all }
}

/// The position of the first filter that accepts the file, because the dialog of the system does not tell it.
fn filter_of(filters: &[(String, String)], file: &Path) -> usize {
    let own = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let fits = |(pattern, _): &(String, String)| {
        let all = extensions(pattern);
        all.is_empty() || all.iter().any(|e| e.to_lowercase() == own)
    };
    filters.iter().position(fits).unwrap_or(0)
}

/// Opens a file dialog of the system; must be called on the main thread. The answer comes through the channel.
pub fn ask_file(a: &Ask, answers: Sender<(u64, Input)>, wake: impl FnOnce() + Send + 'static) {
    let mut d = rfd::AsyncFileDialog::new().set_title(&a.title);
    let start = Path::new(&a.path);
    let folder = if start.is_dir() || a.kind == AskKind::Folder { Some(start) } else { start.parent() };
    if let Some(f) = folder.filter(|f| f.is_dir()) {
        d = d.set_directory(f);
    }
    if a.kind != AskKind::Folder {
        if let Some(n) = start.file_name().filter(|_| !start.is_dir()) {
            d = d.set_file_name(n.to_string_lossy());
        }
        for (pattern, name) in &a.filters {
            let mut e = extensions(pattern);
            if e.is_empty() {
                e.push("*".into());
            }
            d = d.add_filter(name, &e);
        }
    }
    let one = |f: Option<rfd::FileHandle>| f.into_iter().collect::<Vec<_>>();
    type Files = std::pin::Pin<Box<dyn Future<Output = Vec<rfd::FileHandle>> + Send>>;
    let files: Files = match (a.kind, a.multiple) {
        (AskKind::Folder, _) => {
            let f = d.pick_folder();
            Box::pin(async move { one(f.await) })
        }
        (AskKind::SaveFile, _) => {
            let f = d.save_file();
            Box::pin(async move { one(f.await) })
        }
        (_, true) => {
            let f = d.pick_files();
            Box::pin(async move { f.await.unwrap_or_default() })
        }
        _ => {
            let f = d.pick_file();
            Box::pin(async move { one(f.await) })
        }
    };
    let (id, filters) = (a.id, a.filters.clone());
    std::thread::spawn(move || {
        let files = pollster::block_on(files);
        let answer = match files.first() {
            Some(first) => {
                let used = filter_of(&filters, first.path());
                reply(files.iter().map(|f| f.path().to_string_lossy().into_owned()).collect(), vec![used])
            }
            None => Input::Cancel,
        };
        let _ = answers.send((id, answer));
        wake();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_of_files() {
        assert_eq!(extensions("*.png;*.jpg"), ["png", "jpg"]);
        assert!(extensions("*.*").is_empty() && extensions("*").is_empty());
        let f = [("*.m".to_owned(), String::new()), ("*.mat;*.MA2".to_owned(), String::new())];
        assert_eq!([filter_of(&f, Path::new("/a/b.ma2")), filter_of(&f, Path::new("/a/b"))], [1, 0]);
    }
}
