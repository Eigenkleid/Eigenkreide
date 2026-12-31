// SPDX-License-Identifier: MPL-2.0
//! The page for the settings that the program eigenkleid also uses.

use eframe::egui::{self, TextEdit, Ui};
use kreide_engine::ConfigFile;

/// Key, name, and the usual value.
const FIELDS: [(&str, &str, &str); 8] = [
    ("prompt", "Prompt", "λ"),
    ("continuation_prompt", "Prompt of the next lines", ".."),
    ("history_size", "Commands in the history", "1000"),
    ("path", "Folders of the search path", "~/eigenkleid/tools"),
    ("startup", "Startup script", "~/eigenkleid/startup.m"),
    ("workers", "Workers", "number of processors"),
    ("max_elements", "Largest array, in elements", "536870912"),
    ("max_unpacked_bytes", "Largest unpacked file, in bytes", "17179869184"),
];
const FORMATS: [&str; 2] = ["short", "long"];

pub struct Shared {
    pub file: ConfigFile,
    texts: [String; FIELDS.len()],
    format: String,
    error: String,
}

impl Shared {
    pub fn new(file: ConfigFile) -> Self {
        Self { file, texts: Default::default(), format: String::new(), error: String::new() }
    }
    pub fn start(&mut self) {
        self.error.clear();
        self.read();
    }
    fn read(&mut self) {
        for ((key, ..), text) in FIELDS.iter().zip(&mut self.texts) {
            *text = saved(&self.file, key);
        }
        self.format = self.file.get("format").pop().unwrap_or_else(|| FORMATS[0].to_owned());
    }

    /// Gives the keys that the user changed.
    pub fn show(&mut self, ui: &mut Ui) -> Vec<&'static str> {
        let mut changed = Vec::new();
        egui::Grid::new("shared").num_columns(2).show(ui, |ui| self.fields(ui, &mut changed));
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        ui.separator();
        ui.weak("An empty field gives the usual value. \"none\" is no folder or no script.");
        ui.weak("The history, the script and a folder that you remove change at the next start.");
        ui.weak(format!("File: {}", self.file.path().display()));
        changed
    }

    fn fields(&mut self, ui: &mut Ui, changed: &mut Vec<&'static str>) {
        for ((key, name, usual), text) in FIELDS.iter().zip(&mut self.texts) {
            let label = ui.label(*name);
            let edit =
                if *key == "path" { TextEdit::multiline(text).desired_rows(2) } else { TextEdit::singleline(text) };
            let r = ui.add(edit.hint_text(*usual).desired_width(280.0)).labelled_by(label.id);
            ui.end_row();
            if !r.lost_focus() || *text == saved(&self.file, key) {
                continue;
            }
            let values: Vec<&str> = if *key == "path" {
                text.lines().map(str::trim).filter(|l| !l.is_empty()).collect()
            } else {
                Some(text.as_str()).filter(|t| !t.is_empty()).into_iter().collect()
            };
            self.error = match self.file.set(key, &values) {
                Ok(()) => {
                    changed.push(*key);
                    String::new()
                }
                Err(e) => e,
            };
        }
        ui.label("Number format");
        ui.horizontal(|ui| {
            for f in FORMATS {
                if ui.radio(self.format == f, f).clicked() {
                    match self.file.set("format", &[f]) {
                        Ok(()) => {
                            self.format = f.to_owned();
                            changed.push("format");
                        }
                        Err(e) => self.error = e,
                    }
                }
            }
        });
        ui.end_row();
    }
}

/// The text of a field for the values in the file.
fn saved(file: &ConfigFile, key: &str) -> String {
    let mut all = file.get(key);
    if key == "path" { all.join("\n") } else { all.pop().unwrap_or_default() }
}
