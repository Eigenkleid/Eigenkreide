// SPDX-License-Identifier: MPL-2.0
//! The window with the version and the license notices of other authors.
use eframe::egui::{self, Context, RichText, ScrollArea, TextStyle};
use std::sync::LazyLock;

const COPYRIGHT: &str = "Copyright (C) 2026 Michael Tesch";
const LICENSE: &str = "The source code of Eigenkreide and of Eigenkleid has the Mozilla Public License 2.0. Its text is in the \
    notices.";

fn version(number: &str, commit: &str) -> String {
    if commit.is_empty() { number.into() } else { format!("{number} ({commit})") }
}

/// The notices of all parts of the program from other authors.
pub fn notices() -> &'static str {
    static TEXT: LazyLock<String> = LazyLock::new(|| {
        format!(
            "Eigenkreide\n{COPYRIGHT}\n\n{LICENSE}\n\nTHIRD-PARTY NOTICES\n\nEigenkreide has parts from other authors. Their notices are below.\n\n{line}\n{}\n{line}\n{}",
            kreide_engine::EIGENKLEID_NOTICES,
            include_str!(concat!(env!("OUT_DIR"), "/notices.txt")),
            line = "-".repeat(76),
        )
    });
    &TEXT
}

pub(crate) fn window(ctx: &Context, open: &mut bool) {
    if !*open {
        return;
    }
    static LINES: LazyLock<Vec<&str>> = LazyLock::new(|| notices().lines().collect());
    egui::Window::new("About Eigenkreide").open(open).default_pos([180.0, 60.0]).default_size([760.0, 520.0]).show(
        ctx,
        |ui| {
            ui.heading("Eigenkreide");
            ui.label(format!("Version {}", version(env!("CARGO_PKG_VERSION"), env!("KREIDE_COMMIT"))));
            let lab = version(kreide_engine::EIGENKLEID_VERSION, kreide_engine::EIGENKLEID_COMMIT);
            ui.label(format!("With Eigenkleid {lab}"));
            ui.label(COPYRIGHT);
            ui.label(LICENSE);
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong("Licenses and third-party notices");
                if ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(notices().into());
                }
            });
            let height = ui.text_style_height(&TextStyle::Monospace);
            ScrollArea::both().auto_shrink(false).show_rows(ui, height, LINES.len(), |ui, rows| {
                for line in &LINES[rows] {
                    ui.add(egui::Label::new(RichText::new(*line).monospace()).extend());
                }
            });
        },
    );
}
