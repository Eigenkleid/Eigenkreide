// SPDX-License-Identifier: MPL-2.0
//! Theme and fonts, their file, and the window that selects the fonts.

use crate::{command::Prompts, history::MAX_ENTRIES, shared::Shared};
use eframe::egui::{
    self, Context, FontData, FontDefinitions,
    FontFamily::{self, Monospace, Proportional},
    FontId, TextStyle, ThemePreference, Ui,
};
use kreide_engine::ConfigFile;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
};

const SIZES: std::ops::RangeInclusive<f32> = 8.0..=32.0;
const SIZE: f32 = 13.0;

/// A font of the computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    name: String,
    path: PathBuf,
    /// The place in a file with more fonts.
    index: u32,
}

#[derive(Clone, Debug, PartialEq)]
struct Choice {
    /// None is the font of the program.
    font: Option<Font>,
    size: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct Values {
    theme: ThemePreference,
    /// Menus, tables and labels.
    text: Choice,
    /// Command window and values.
    code: Choice,
    /// The start opens the workbenches of the last end.
    reopen: bool,
    /// Long lines of the output continue in the next row.
    wrap: bool,
}

impl Default for Values {
    fn default() -> Self {
        let choice = Choice { font: None, size: SIZE };
        Self { theme: ThemePreference::System, text: choice.clone(), code: choice, reopen: true, wrap: true }
    }
}

pub const THEMES: [(ThemePreference, &str, &str); 3] = [
    (ThemePreference::System, "system", "System theme"),
    (ThemePreference::Light, "light", "Light"),
    (ThemePreference::Dark, "dark", "Dark"),
];

impl Values {
    fn json(&self) -> Value {
        let choice = |c: &Choice| {
            let font = c.font.as_ref().map(|f| json!({"name": f.name, "path": f.path, "index": f.index}));
            json!({"font": font, "size": c.size})
        };
        let theme = THEMES.iter().find(|t| t.0 == self.theme).map(|t| t.1);
        let (text, code) = (choice(&self.text), choice(&self.code));
        json!({"theme": theme, "text": text, "code": code, "reopen": self.reopen, "wrap": self.wrap})
    }
    /// A value that is missing or not valid gets its default.
    fn from_json(v: &Value) -> Self {
        let choice = |c: &Value| Choice {
            font: c["font"].as_object().and_then(|f| {
                Some(Font {
                    name: f.get("name")?.as_str()?.to_owned(),
                    path: f.get("path")?.as_str()?.into(),
                    index: u32::try_from(f.get("index")?.as_u64()?).ok()?,
                })
            }),
            size: c["size"].as_f64().map_or(SIZE, |s| (s as f32).clamp(*SIZES.start(), *SIZES.end())),
        };
        let theme = THEMES.iter().find(|t| v["theme"] == t.1).map_or(ThemePreference::System, |t| t.0);
        let (reopen, wrap) = (v["reopen"] != false, v["wrap"] != false);
        Self { theme, text: choice(&v["text"]), code: choice(&v["code"]), reopen, wrap }
    }
}

/// The fonts of the program. Figures have a family of their own, so that the settings do not change them.
pub fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mono = fonts.families.get(&Monospace).cloned().unwrap_or_default();
    // The monospace fonts have mathematical characters.
    let all = fonts.families.entry(Proportional).or_default();
    let more: Vec<_> = mono.into_iter().filter(|f| !all.contains(f)).collect();
    all.extend(more);
    let all = all.clone();
    fonts.families.insert(figure_family(), all);
    fonts
}

fn figure_family() -> FontFamily {
    FontFamily::Name("figure".into())
}
pub fn figure_font(size: f32) -> FontId {
    FontId::new(size, figure_family())
}
/// Gives the texts of a figure their font and size.
pub fn set_figure_style(ui: &mut Ui) {
    let mut styles = egui::style::default_text_styles();
    for (style, font) in &mut styles {
        if *style != TextStyle::Monospace {
            font.family = figure_family();
        }
    }
    ui.style_mut().text_styles = styles;
}

/// The data of a font that egui can read; egui stops the program for other files.
fn read(f: &Font) -> Result<FontData, String> {
    let data = fs::read(&f.path).map_err(|e| format!("{}: {e}", f.path.display()))?;
    if !usable(&data, f.index) {
        return Err(format!("{} is not a font with letters", f.path.display()));
    }
    let mut font = FontData::from_owned(data);
    font.index = f.index;
    Ok(font)
}

fn usable(data: &[u8], index: u32) -> bool {
    struct Seen;
    impl ttf_parser::OutlineBuilder for Seen {
        fn move_to(&mut self, _: f32, _: f32) {}
        fn line_to(&mut self, _: f32, _: f32) {}
        fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) {}
        fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {}
        fn close(&mut self) {}
    }
    let Ok(face) = ttf_parser::Face::parse(data, index) else { return false };
    let letters =
        "aZ0(=".chars().all(|c| face.glyph_index(c).is_some_and(|g| face.outline_glyph(g, &mut Seen).is_some()));
    letters && skrifa::FontRef::from_index(data, index).is_ok()
}

/// Some fixed-width fonts do not have the mark for it in their files.
fn same_widths(data: &[u8], index: u32) -> bool {
    let Ok(face) = ttf_parser::Face::parse(data, index) else { return false };
    let width = |c| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g));
    "iW0.m(".chars().all(|c| width(c) == width('a'))
}

/// The upright fonts with letters, by name; the flag tells that all characters have the same width.
fn system_fonts() -> Vec<(Font, bool)> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut found: BTreeMap<String, (u16, Font)> = BTreeMap::new();
    for f in db.faces() {
        let fontdb::Source::File(path) = &f.source else { continue };
        let Some((name, _)) = f.families.first().filter(|n| !n.0.starts_with('.')) else { continue };
        if f.style != fontdb::Style::Normal || f.stretch != fontdb::Stretch::Normal {
            continue;
        }
        let far = f.weight.0.abs_diff(400);
        if found.get(name).is_none_or(|o| far < o.0) {
            let font = Font { name: name.clone(), path: path.clone(), index: f.index };
            found.insert(name.clone(), (far, font));
        }
    }
    let look = |f: Font| {
        let data = fs::read(&f.path).ok().filter(|d| usable(d, f.index))?;
        let same = same_widths(&data, f.index);
        Some((f, same))
    };
    let mut all: Vec<_> = found.into_values().filter_map(|(_, f)| look(f)).collect();
    all.sort_by_key(|(f, _)| f.name.to_lowercase());
    all
}

enum List {
    Unread,
    Reading(Receiver<Vec<(Font, bool)>>),
    Ready(Vec<(Font, bool)>),
}

pub struct Settings {
    values: Values,
    file: Option<PathBuf>,
    list: List,
    /// The window is open.
    open: bool,
    /// The second page of the window is shown.
    second: bool,
    search: [String; 2],
    error: String,
    /// The settings that the program eigenkleid also has.
    shared: Option<Shared>,
}

impl Settings {
    /// The setting for the start, before there is a window.
    pub fn reopens(file: &Path) -> bool {
        let json = fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok());
        Values::from_json(&json.unwrap_or(Value::Null)).reopen
    }
    /// Reads the file and gives its values to the user interface.
    pub fn load(ctx: &Context, file: Option<PathBuf>) -> Self {
        let text = file.as_ref().and_then(|f| fs::read_to_string(f).ok());
        let json = text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let values = Values::from_json(&json);
        let mut s = Self {
            values,
            file,
            list: List::Unread,
            open: false,
            second: false,
            search: Default::default(),
            error: String::new(),
            shared: None,
        };
        s.apply(ctx);
        s
    }

    pub fn share(mut self, file: Option<ConfigFile>) -> Self {
        self.shared = file.map(Shared::new);
        self
    }
    fn shared_value(&self, key: &str) -> Option<String> {
        self.shared.as_ref()?.file.get(key).pop()
    }
    pub fn prompts(&self) -> Prompts {
        let usual = Prompts::default();
        Prompts(
            self.shared_value("prompt").unwrap_or(usual.0),
            self.shared_value("continuation_prompt").unwrap_or(usual.1),
        )
    }
    pub fn history_size(&self) -> usize {
        // The value can have an exponent.
        self.shared_value("history_size").and_then(|v| v.parse::<f64>().ok()).map_or(MAX_ENTRIES, |n| n as usize)
    }

    fn apply(&mut self, ctx: &Context) {
        ctx.set_theme(self.values.theme);
        let mut all = fonts();
        self.error.clear();
        for (family, choice) in [(Proportional, &self.values.text), (Monospace, &self.values.code)] {
            let Some(f) = &choice.font else { continue };
            match read(f) {
                Ok(data) => {
                    let name = format!("{family:?} {}", f.name);
                    all.font_data.insert(name.clone(), Arc::new(data));
                    // The other fonts stay for characters that this one does not have.
                    all.families.entry(family).or_default().insert(0, name);
                }
                Err(e) => self.error = e,
            }
        }
        ctx.set_fonts(all);
        let (text, code) = (self.values.text.size, self.values.code.size);
        ctx.all_styles_mut(|s| {
            for (style, font) in &mut s.text_styles {
                let normal = egui::style::default_text_styles().get(style).map_or(SIZE, |f| f.size);
                font.size = if *style == TextStyle::Monospace { code } else { (normal * text / SIZE).round() };
            }
        });
    }

    fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else { return Ok(()) };
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = file.with_extension("part");
        fs::write(&part, format!("{:#}\n", self.values.json()))?;
        fs::rename(part, file)
    }

    fn change(&mut self, ctx: &Context, values: Values) {
        if values == self.values {
            return;
        }
        self.values = values;
        self.apply(ctx);
        if let Err(e) = self.save() {
            self.error = format!("The settings are not saved: {e}");
        }
    }

    pub fn wraps(&self) -> bool {
        self.values.wrap
    }
    pub fn turn_wrap(&mut self, ctx: &Context) {
        self.change(ctx, Values { wrap: !self.values.wrap, ..self.values.clone() });
    }
    pub fn theme(&self) -> ThemePreference {
        self.values.theme
    }
    pub fn set_theme(&mut self, ctx: &Context, theme: ThemePreference) {
        self.change(ctx, Values { theme, ..self.values.clone() });
    }
    /// Makes both texts larger or smaller; 0 gives the usual size.
    pub fn resize(&mut self, ctx: &Context, by: i8) {
        let mut v = self.values.clone();
        for c in [&mut v.text, &mut v.code] {
            c.size = if by == 0 { SIZE } else { (c.size + f32::from(by)).clamp(*SIZES.start(), *SIZES.end()) };
        }
        self.change(ctx, v);
    }
    pub fn open(&mut self) {
        self.open = true;
        if let Some(s) = &mut self.shared {
            s.start();
        }
    }

    /// Gives the keys of the shared settings that the user changed.
    pub fn window(&mut self, ctx: &Context) -> Vec<&'static str> {
        if !self.open {
            return vec![];
        }
        self.read_list(ctx);
        let (mut open, mut values, mut changed) = (true, self.values.clone(), vec![]);
        egui::Window::new("Settings").open(&mut open).default_pos([140.0, 70.0]).default_size([580.0, 440.0]).show(
            ctx,
            |ui| {
                if self.shared.is_some() {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.second, false, "EigenKreide");
                        ui.selectable_value(&mut self.second, true, "Shared with eigenkleid");
                    });
                    ui.separator();
                }
                match self.shared.as_mut().filter(|_| self.second) {
                    Some(s) => changed = s.show(ui),
                    None => self.page(ui, &mut values),
                }
            },
        );
        self.open = open;
        self.change(ctx, values);
        changed
    }
    fn page(&mut self, ui: &mut Ui, values: &mut Values) {
        ui.horizontal(|ui| {
            ui.label("Theme");
            for (theme, _, name) in THEMES {
                ui.radio_value(&mut values.theme, theme, name);
            }
        });
        ui.checkbox(&mut values.wrap, "Wrap long lines in Commands");
        ui.checkbox(&mut values.reopen, "Open the last workbenches at the start");
        if ui.button("Default settings").clicked() {
            *values = Values::default();
        }
        ui.separator();
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        let List::Ready(all) = &self.list else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("The fonts of the computer are being read.");
            });
            return;
        };
        ui.columns(2, |sides| {
            let [text, code] = &mut self.search;
            select(&mut sides[0], "Text", all, text, &mut values.text, false);
            select(&mut sides[1], "Commands and values", all, code, &mut values.code, true);
        });
    }

    fn read_list(&mut self, ctx: &Context) {
        match &self.list {
            List::Unread => {
                let (sender, list) = channel();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = sender.send(system_fonts());
                    ctx.request_repaint();
                });
                self.list = List::Reading(list);
            }
            List::Reading(r) => {
                if let Ok(l) = r.try_recv() {
                    self.list = List::Ready(l);
                }
            }
            List::Ready(_) => {}
        }
    }
}

/// One column of the window: the size, a search and the list.
fn select(ui: &mut Ui, title: &str, all: &[(Font, bool)], search: &mut String, choice: &mut Choice, mono: bool) {
    ui.push_id(title, |ui| {
        ui.strong(title);
        ui.horizontal(|ui| {
            ui.label("Size");
            ui.add(egui::DragValue::new(&mut choice.size).range(SIZES).speed(0.1).max_decimals(0));
        });
        ui.add(egui::TextEdit::singleline(search).hint_text("Search").desired_width(f32::INFINITY));
        let part = search.to_lowercase();
        let fit = |f: &&(Font, bool)| (!mono || f.1) && f.0.name.to_lowercase().contains(&part);
        let shown: Vec<_> = all.iter().filter(fit).collect();
        let height = ui.spacing().interact_size.y;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, height, shown.len() + 1, |ui, rows| {
            for k in rows {
                let font = k.checked_sub(1).map(|k| &shown[k].0);
                let name = font.map_or("Default", |f| &f.name);
                if ui.selectable_label(choice.font.as_ref() == font, name).clicked() {
                    choice.font = font.cloned();
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive_the_file() {
        let font = Font { name: "A".into(), path: "/a/b.ttc".into(), index: 3 };
        let v = Values {
            theme: ThemePreference::Light,
            text: Choice { font: Some(font), size: 15.0 },
            code: Choice { font: None, size: 11.0 },
            reopen: false,
            wrap: false,
        };
        assert_eq!(Values::from_json(&v.json()), v);
        assert_eq!(Values::from_json(&Value::Null), Values::default());
        assert_eq!(Values::from_json(&json!({"theme": 3, "code": {"size": 1e9}})).code.size, *SIZES.end());
    }
    #[test]
    fn unusable_fonts_are_refused() {
        assert!(!usable(b"no font", 0));
        for (name, data) in &fonts().font_data {
            if !name.contains("moji") && !name.contains("icons") {
                assert!(usable(data.font.as_ref().as_ref(), 0), "{name}");
            }
        }
    }
    #[test]
    fn egui_accepts_each_system_font() {
        let all = system_fonts();
        assert!(!all.is_empty());
        if cfg!(target_os = "macos") {
            let mono = |name: &str| all.iter().any(|(f, m)| f.name == name && *m);
            assert!(mono("Menlo") && mono("Monaco") && mono("Courier New") && !mono("Helvetica"));
        }
        for (f, _) in all {
            let ctx = Context::default();
            let mut defs = fonts();
            defs.font_data.insert("new".into(), Arc::new(read(&f).unwrap()));
            defs.families.insert(Proportional, vec!["new".into()]);
            ctx.set_fonts(defs);
            ctx.run_ui(Default::default(), |ui| drop(ui.label("x = sin(1);"))).textures_delta.clear();
        }
    }
}
