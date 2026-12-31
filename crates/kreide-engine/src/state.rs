// SPDX-License-Identifier: MPL-2.0
//! The working directory and the variables, which the next session gets again.

use std::{
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

/// The state in a folder. `session` has the working directory in its first line, and then one line for each variable
/// that `workspace.mat` cannot hold.
pub struct State {
    folder: PathBuf,
    /// The lock of the program that keeps the workspace; None when a session does not keep it.
    lock: Option<File>,
    /// The working directory of the last session.
    pub directory: Option<PathBuf>,
    pub missing: Vec<String>,
    /// Why the workspace is not kept.
    pub note: Option<String>,
}

impl State {
    /// Without `keep`, the session starts without variables and changes nothing in the folder.
    pub fn open(folder: &Path, keep: bool) -> io::Result<Self> {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
        let text = fs::read_to_string(folder.join("session")).unwrap_or_default();
        let mut lines = text.lines().map(str::to_owned);
        let directory = lines.next().filter(|d| !d.is_empty()).map(PathBuf::from);
        let mut state = Self { folder: folder.into(), lock: None, directory, missing: lines.collect(), note: None };
        if keep {
            let mut lock = options().open(folder.join("lock"))?;
            // A look of a different program at the lock is short.
            let mut result = lock.try_lock();
            for _ in 0..5 {
                if !matches!(result, Err(fs::TryLockError::WouldBlock)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
                result = lock.try_lock();
            }
            match result {
                Ok(()) => {
                    lock.set_len(0)?;
                    write!(lock, "{}", std::process::id())?;
                    state.lock = Some(lock);
                    // The file shows that the folder belongs to this program.
                    if !folder.join("session").exists() {
                        state.write()?;
                    }
                }
                Err(fs::TryLockError::WouldBlock) => {
                    let text = "Another window has the default workbench. This one is temporary: \
                        its variables are not kept until \"Keep as...\" gives it a name.\n";
                    state.note = Some(text.into());
                }
                Err(fs::TryLockError::Error(e)) => return Err(e),
            }
        }
        Ok(state)
    }
    /// The number of the process that keeps the workspace in the folder; 0 when it is not known.
    pub fn owner(folder: &Path) -> Option<u32> {
        let lock = File::open(folder.join("lock")).ok()?;
        matches!(lock.try_lock_shared(), Err(fs::TryLockError::WouldBlock))
            .then(|| fs::read_to_string(folder.join("lock")).ok().and_then(|t| t.parse().ok()).unwrap_or(0))
    }
    pub fn keeps(&self) -> bool {
        self.lock.is_some()
    }
    pub fn workspace(&self) -> PathBuf {
        self.folder.join("workspace.mat")
    }
    /// Puts a workspace that cannot be read aside, so that the next one does not replace it.
    pub fn put_aside(&self) -> io::Result<PathBuf> {
        let to = self.folder.join("workspace-unreadable.mat");
        fs::rename(self.workspace(), &to)?;
        Ok(to)
    }
    pub fn write(&self) -> io::Result<()> {
        if !self.keeps() {
            return Ok(());
        }
        let directory = self.directory.as_ref().and_then(|d| d.to_str()).unwrap_or_default();
        let part = self.folder.join("session.part");
        let mut f = options().truncate(true).open(&part)?;
        writeln!(f, "{directory}")?;
        self.missing.iter().try_for_each(|m| writeln!(f, "{m}"))?;
        fs::rename(part, self.folder.join("session"))
    }
}

fn options() -> fs::OpenOptions {
    let mut o = fs::OpenOptions::new();
    o.create(true).write(true).mode(0o600);
    o
}
