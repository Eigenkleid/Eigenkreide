// SPDX-License-Identifier: MPL-2.0
//! The question before the first start creates files.

use crate::{dialog, places};
use eframe::egui::{self, Label, RichText, Ui};
use kreide_engine::{Ask, AskKind, FirstStart, Input};
use std::sync::mpsc::{Receiver, Sender, channel};

type Answer = (u64, Input);

const SIZE: [f32; 2] = [660.0, 480.0];

pub struct Question {
    pub first: FirstStart,
    error: String,
    /// The answer: true after the files exist.
    pub answer: Option<bool>,
    folders: (Sender<Answer>, Receiver<Answer>),
    /// For tests: the answer in place of the folder dialog.
    pub select: Option<fn() -> String>,
}

impl Question {
    pub fn new(first: FirstStart) -> Self {
        Self { first, error: String::new(), answer: None, folders: channel(), select: None }
    }
    pub fn show(&mut self, ui: &mut Ui) {
        while let Ok((_, answer)) = self.folders.1.try_recv() {
            if let Input::Reply { texts, .. } = answer {
                self.take(texts.first().map_or("", |t| t));
            }
        }
        let f = &self.first;
        let path = |ui: &mut Ui, text: &str| drop(ui.add(Label::new(RichText::new(text).monospace()).wrap()));
        if let Some(old) = f.old_folder() {
            ui.label("The program EigenRab2 has the new name EigenKreide. About to move the folder");
            path(ui, &old.to_string_lossy());
            ui.label("with your settings, history and workbenches to");
            path(ui, &kreide_engine::user_folder().unwrap_or_default().to_string_lossy());
            ui.add_space(8.0);
        }
        if f.makes_config() {
            ui.label("About to create the settings file");
            path(ui, &f.text("config"));
            ui.add_space(8.0);
        }
        ui.label(if f.makes_workbench() {
            "No default workbench exists. Create one at the following folder?"
        } else {
            "The default workbench is in the folder"
        });
        path(ui, &f.text("workbench"));
        ui.weak("A workbench keeps your variables, the layout of the window and the open files.");
        let (history, start) = (f.text("octave_history"), f.text("octave_start"));
        let (folders, runs) = (f.texts("octave_folders"), f.is_on("start_runs"));
        if !history.is_empty() || !start.is_empty() {
            ui.add_space(12.0);
            ui.strong("From GNU Octave");
            ui.weak("The files of Octave stay as they are. Octave has no default workbench.");
            let mut check = |ui: &mut Ui, key: &str, text: String| {
                let mut on = self.first.is_on(key);
                if ui.checkbox(&mut on, text).changed() {
                    self.first.turn(key, on);
                }
            };
            if !history.is_empty() {
                check(ui, "copy_history", format!("Copy the history {history}"));
            }
            if !folders.is_empty() {
                check(ui, "use_folders", format!("Use the folders that savepath kept: {}", folders.join(", ")));
            }
            if runs {
                check(ui, "run_start", format!("Run {start} at each start"));
            } else if !start.is_empty() {
                ui.weak(format!("{start} cannot run here, because it has syntax that only Octave knows."));
            }
        }
        if !self.error.is_empty() {
            ui.add_space(8.0);
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        ui.add_space(16.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("OK").clicked() {
                self.create();
            }
            if ui.button("Select another folder for the default workbench...").clicked() {
                self.select_folder(ui);
            }
            if ui.button("No, quit").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.answer = Some(false);
            }
        });
    }
    fn create(&mut self) {
        let old = self.first.old_folder();
        if old.as_ref().is_some_and(|f| places::is_used(f)) {
            self.error = "EigenRab2 is open. Close all its windows, then click OK.".into();
            return;
        }
        match self.first.create() {
            Ok(()) => self.answer = Some(true),
            Err(e) => {
                self.error = e;
                // Another program can have moved the folder.
                if old.is_some_and(|f| !f.exists()) {
                    match FirstStart::look() {
                        Some(f) => self.first = f,
                        None => self.answer = Some(true),
                    }
                }
            }
        }
    }
    fn select_folder(&mut self, ui: &Ui) {
        if let Some(f) = self.select {
            return self.take(&f());
        }
        let home = std::env::home_dir().unwrap_or_default();
        let ask = Ask {
            kind: AskKind::Folder,
            title: "Select the folder of the default workbench".into(),
            path: home.to_string_lossy().into_owned(),
            ..Ask::default()
        };
        let ctx = ui.ctx().clone();
        dialog::ask_file(&ask, self.folders.0.clone(), move || ctx.request_repaint());
    }
    fn take(&mut self, folder: &str) {
        self.error = self.first.select(folder).err().unwrap_or_default();
    }
}

struct Window<'a>(Question, &'a mut bool);

impl eframe::App for Window<'_> {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.0.show(ui));
        });
        if let Some(a) = self.0.answer {
            *self.1 = a;
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Shows the question in a window of its own; false when the user wants to quit.
pub fn ask(first: FirstStart, mut options: eframe::NativeOptions) -> eframe::Result<bool> {
    options.viewport = egui::ViewportBuilder::default()
        .with_title("EigenKreide: first start")
        .with_inner_size(SIZE)
        .with_icon(crate::icon())
        .with_app_id("eigenkreide");
    let mut good = false;
    eframe::run_native("eigenkreide", options, Box::new(|_| Ok(Box::new(Window(Question::new(first), &mut good)))))?;
    Ok(good)
}
