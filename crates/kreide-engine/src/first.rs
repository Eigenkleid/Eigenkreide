// SPDX-License-Identifier: MPL-2.0
//! What the first start of the programs needs, and the folders that they share.

use crate::value::texts;
use eigenkleid_sys::*;
use std::{ffi::CString, path::PathBuf};

fn folder(f: unsafe extern "C" fn(kreide_text_fn, *mut std::ffi::c_void)) -> Option<PathBuf> {
    texts(|g, u| unsafe { f(g, u) }).pop().filter(|t| !t.is_empty()).map(PathBuf::from)
}
/// A warning for each variable of the environment that is set under its old name.
pub fn old_variables() -> Vec<String> {
    texts(|f, u| unsafe { kreide_old_variables(f, u) })
}
/// The folder with the settings, the history and the workbenches.
pub fn user_folder() -> Option<PathBuf> {
    folder(kreide_user_folder)
}
/// The folder of the default workbench in the settings, or the usual one.
pub fn default_workbench() -> Option<PathBuf> {
    folder(kreide_default_workbench)
}

/// The files that do not exist yet. Only `create` writes.
pub struct FirstStart(*mut kreide_first);

impl FirstStart {
    /// None when everything exists.
    pub fn look() -> Option<Self> {
        let f = unsafe { kreide_first_look() };
        if f.is_null() {
            return None;
        }
        let f = Self(f);
        (f.makes_config() || f.makes_workbench() || f.old_folder().is_some()).then_some(f)
    }
    pub fn texts(&self, key: &str) -> Vec<String> {
        let Ok(key) = CString::new(key) else { return vec![] };
        texts(|f, u| unsafe { kreide_first_get(self.0, key.as_ptr(), f, u) })
    }
    pub fn text(&self, key: &str) -> String {
        self.texts(key).pop().unwrap_or_default()
    }
    pub fn is_on(&self, key: &str) -> bool {
        self.text(key) == "1"
    }
    pub fn makes_config(&self) -> bool {
        self.is_on("makes_config")
    }
    pub fn makes_workbench(&self) -> bool {
        self.is_on("makes_workbench")
    }
    /// The folder with the old name of the program, which `create` moves.
    pub fn old_folder(&self) -> Option<PathBuf> {
        self.texts("old_folder").pop().map(PathBuf::from)
    }
    /// Changes one of the boxes copy_history, use_folders and run_start.
    pub fn turn(&mut self, key: &str, on: bool) {
        if let Ok(key) = CString::new(key) {
            unsafe { kreide_first_turn(self.0, key.as_ptr(), on.into()) }
        }
    }
    /// Takes another folder for the default workbench.
    pub fn select(&mut self, folder: &str) -> Result<(), String> {
        let folder = CString::new(folder).map_err(|_| "The name of the folder is not valid")?;
        let error = texts(|f, u| unsafe { kreide_first_select(self.0, folder.as_ptr(), f, u) });
        error.into_iter().next().map_or(Ok(()), Err)
    }
    pub fn create(&mut self) -> Result<(), String> {
        let error = texts(|f, u| unsafe { kreide_first_create(self.0, f, u) });
        error.into_iter().next().map_or(Ok(()), Err)
    }
}
impl Drop for FirstStart {
    fn drop(&mut self) {
        unsafe { kreide_first_free(self.0) }
    }
}
