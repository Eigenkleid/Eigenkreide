// SPDX-License-Identifier: MPL-2.0
//! The folders of the program: `~/.eigenkleid`, which it shares with eigenkleid.

use crate::mcp;
use kreide_engine::State;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The names from before the project was renamed.
const OLD_ROOT: &str = ".eigenlab";
const OLD_PROGRAM: &str = "eigenrab";

fn benches(root: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(root.join("workbenches")).into_iter().flatten().flatten().map(|e| e.path())
}
/// True while an old program has a window or a workbench of the folder.
pub fn is_used(root: &Path) -> bool {
    !mcp::peers(&root.join(OLD_PROGRAM)).is_empty() || benches(root).any(|b| State::owner(&b).is_some())
}
/// Replaces the start of paths in a text file.
fn correct(file: &Path, old: &str, new: &str) -> io::Result<()> {
    let text = match fs::read_to_string(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        text => text?,
    };
    let better = text.replace(old, new);
    if better == text { Ok(()) } else { fs::write(file, better) }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Places {
    root: PathBuf,
    /// The folder of the default workbench.
    pub default: PathBuf,
}

impl Places {
    /// None without a home folder.
    pub fn of_user() -> Option<Self> {
        let root = kreide_engine::user_folder()?;
        let default = kreide_engine::default_workbench().unwrap_or_else(|| root.join("workbenches/default"));
        Some(Self { root, default })
    }
    pub fn under(root: &Path) -> Self {
        Self { root: root.into(), default: root.join("workbenches/default") }
    }
    /// The settings of the window, the list of the workbenches, and the sockets.
    pub fn program(&self) -> PathBuf {
        self.root.join("eigenkreide")
    }
    /// Takes the files of the program with the old name, after the folder has moved.
    pub fn adopt(&self) -> io::Result<()> {
        let old = self.root.join(OLD_PROGRAM);
        if !old.is_dir() || self.program().exists() {
            return Ok(());
        }
        let before = format!("{}/", self.root.with_file_name(OLD_ROOT).to_string_lossy());
        let now = format!("{}/", self.root.to_string_lossy());
        for b in benches(&self.root) {
            correct(&b.join("session"), &before, &now)?;
            correct(&b.join("window.json"), &before, &now)?;
        }
        correct(&old.join("workbenches.json"), &before, &now)?;
        fs::rename(old, self.program())
    }
    pub fn workbenches(&self) -> PathBuf {
        self.root.canonicalize().unwrap_or(self.root.clone()).join("workbenches")
    }
}
