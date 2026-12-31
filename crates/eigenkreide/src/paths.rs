// SPDX-License-Identifier: MPL-2.0
//! The part of a menu about a file or a folder.

use eframe::egui::{Button, Context, Label, TextWrapMode, Ui};
use std::{
    path::Path,
    process::{Command, Stdio},
};

pub const COPY: &str = "Copy Full Path";
pub const OPEN: &str = if cfg!(target_os = "macos") { "Open in Finder" } else { "Open in File Manager" };
pub const OPEN_PARENT: &str = "Open Containing Folder";
const WIDTH: f32 = 600.0;

/// The path and its actions; `none` is the text without a path.
pub fn items(ui: &mut Ui, path: Option<&Path>, none: &str) {
    let text = path.map_or(none.into(), Path::to_string_lossy);
    let label = ui.add(Label::new(crate::end_of(ui, &text, WIDTH)).selectable(false).extend());
    label.on_hover_text(&*text);
    ui.separator();
    if ui.add_enabled(path.is_some(), Button::new(COPY)).clicked() {
        copy(ui.ctx(), path);
        ui.close();
    }
    let open = if path.is_some_and(Path::is_dir) { OPEN } else { OPEN_PARENT };
    if ui.add_enabled(path.is_some(), Button::new(open)).clicked() {
        show(path);
        ui.close();
    }
}

/// The folder and the folders above it, as the title menu of macOS shows them.
pub fn chain(folder: &Path) -> Vec<String> {
    let name = |p: &Path| p.file_name().map_or_else(|| p.to_string_lossy().into(), |n| n.to_string_lossy().into());
    std::iter::once(folder.to_string_lossy().into_owned()).chain(folder.ancestors().skip(1).map(name)).collect()
}

/// A menu with a folder and the folders above it; a click opens one.
pub fn parents(ui: &mut Ui, folder: Option<&Path>, none: &str) {
    let Some(folder) = folder else {
        ui.add(Label::new(none).selectable(false).extend());
        return;
    };
    for (text, path) in chain(folder).iter().zip(folder.ancestors()) {
        let short = crate::end_of(ui, text, WIDTH);
        if ui.add(Button::new(short).wrap_mode(TextWrapMode::Extend)).on_hover_text(OPEN).clicked() {
            show(Some(path));
            ui.close();
        }
    }
    ui.separator();
    if ui.button(COPY).clicked() {
        copy(ui.ctx(), Some(folder));
        ui.close();
    }
}

pub fn copy(ctx: &Context, path: Option<&Path>) {
    if let Some(p) = path {
        ctx.copy_text(p.to_string_lossy().into_owned());
    }
}

/// Opens a folder, or the folder of a file, in the program of the system.
pub fn show(path: Option<&Path>) {
    let Some(path) = path else { return };
    let mut c = opener(path, path.is_dir(), cfg!(target_os = "macos"));
    match c.stdin(Stdio::null()).spawn() {
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("eigenkreide: {}: {e}", c.get_program().display()),
    }
}

fn opener(path: &Path, folder: bool, mac: bool) -> Command {
    let mut c = Command::new(if mac { "open" } else { "xdg-open" });
    match (folder, mac) {
        (true, _) => c.arg(path),
        // The Finder selects the file.
        (false, true) => c.arg("-R").arg(path),
        (false, false) => c.arg(path.parent().unwrap_or(path)),
    };
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_above() {
        assert_eq!(chain(Path::new("/a/b c/d")), ["/a/b c/d", "b c", "a", "/"]);
    }
    #[test]
    fn programs_of_the_systems() {
        let text = |folder, mac| {
            let c = opener(Path::new("/a b/c.m"), folder, mac);
            let all = std::iter::once(c.get_program()).chain(c.get_args());
            all.map(|t| t.to_str().unwrap().to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(text(false, true), ["open", "-R", "/a b/c.m"]);
        assert_eq!(text(true, true), ["open", "/a b/c.m"]);
        assert_eq!(text(false, false), ["xdg-open", "/a b"]);
        assert_eq!(text(true, false), ["xdg-open", "/a b/c.m"]);
    }
}
