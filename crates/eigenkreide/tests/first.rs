// SPDX-License-Identifier: MPL-2.0
//! One test, because the variables of the environment belong to the process.
mod common;

use egui_kittest::{Harness, kittest::Queryable};
use eigenkreide::{bench::Bench, first::Question, places::Places};
use kreide_engine::{ConfigFile, FirstStart, HistoryFile};
use std::{
    fs,
    path::{Path, PathBuf},
};

type Window = Harness<'static, Question>;

fn window() -> Window {
    let gpu = common::gpu();
    let mut h = Harness::builder()
        .with_size([660.0, 480.0])
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(gpu))
        .build_ui_state(|ui, q: &mut Question| q.show(ui), Question::new(FirstStart::look().expect("a first start")));
    h.run_steps(3);
    h
}
fn has(h: &Window, text: &str) -> bool {
    h.query_all_by_label_contains(text).count() > 0
}
fn click(h: &mut Window, text: &str) {
    h.get_by_label_contains(text).click();
    h.run_steps(3);
}
fn save(h: &mut Window, name: &str) {
    if let Some(dir) = std::env::var_os("EIGENKREIDE_IMAGES") {
        h.render().unwrap().save(Path::new(&dir).join(name)).unwrap();
    }
}
/// All files with their times and texts.
fn all(folder: &Path) -> Vec<(PathBuf, std::time::SystemTime, Vec<u8>)> {
    let mut found = vec![];
    for e in fs::read_dir(folder).unwrap().flatten() {
        let time = e.metadata().unwrap().modified().unwrap();
        found.push((e.path(), time, fs::read(e.path()).unwrap_or_default()));
        if e.path().is_dir() {
            found.extend(all(&e.path()));
        }
    }
    found.sort();
    found
}

#[test]
fn first_start() {
    let base = std::env::temp_dir().canonicalize().unwrap().join(format!("kreide-first-{}", std::process::id()));
    let home = base.join("home");
    fs::create_dir_all(&home).unwrap();
    // Safe, because the test has no other threads yet.
    unsafe {
        std::env::set_var("HOME", &home);
        // Graphics drivers of Linux write files there.
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
        for v in ["EIGENKLEID_PREFDIR", "EIGENKLEID_CONFIG", "EIGENKLEID_HISTORY", "OCTAVE_HISTFILE", "XDG_DATA_HOME"] {
            std::env::remove_var(v);
        }
    }
    let root = home.join(".eigenkleid");

    // "No, quit" changes nothing.
    let mut h = window();
    save(&mut h, "first-plain.png");
    assert!(has(&h, &root.join("config").to_string_lossy()));
    assert!(has(&h, &root.join("workbenches/default").to_string_lossy()));
    assert!(!has(&h, "Octave"));
    click(&mut h, "No, quit");
    assert_eq!(h.state().answer, Some(false));
    assert!(all(&home).is_empty());

    // A file in the place of the folder gives an error, and the question stays.
    fs::write(&root, "").unwrap();
    let mut h = window();
    click(&mut h, "OK");
    assert!(h.state().answer.is_none() && has(&h, "cannot be created"));
    save(&mut h, "first-error.png");
    fs::remove_file(&root).unwrap();
    click(&mut h, "OK");
    assert_eq!(h.state().answer, Some(true));
    assert!(root.join("workbenches/default").is_dir() && root.join("config").is_file());
    assert!(FirstStart::look().is_none(), "the second start asks nothing");
    assert_eq!(Places::of_user(), Some(Places::under(&root)));
    fs::remove_dir_all(&root).unwrap();

    // Another folder, and the files of Octave.
    let (history, tools) = (home.join(".local/share/octave/history"), home.join("tools of mine"));
    fs::create_dir_all(history.parent().unwrap()).unwrap();
    fs::create_dir_all(&tools).unwrap();
    fs::write(&history, "# Octave 11.3.0\nabc = 1\ndef = 2\n").unwrap();
    let part = format!("  addpath ('{}', '-begin');\n", tools.display());
    let part =
        format!("## Begin savepath auto-created section, do not edit\n{part}## End savepath auto-created section\n");
    fs::write(home.join(".octaverc"), &part).unwrap();
    let before = all(&home);
    let mut h = window();
    assert!(has(&h, "savepath") && has(&h, "cannot run here"));
    save(&mut h, "first-octave.png");
    click(&mut h, "Copy the history");
    click(&mut h, "No, quit");
    assert!(all(&home) == before);
    let mut h = window();
    h.state_mut().select = Some(|| "/dev/null".into());
    click(&mut h, "Select another folder");
    assert!(has(&h, "is not a folder"));
    h.state_mut().select = Some(|| "~/my bench".into());
    click(&mut h, "Select another folder");
    assert!(!has(&h, "is not a folder") && has(&h, "/my bench"));
    click(&mut h, "OK");
    assert_eq!(h.state().answer, Some(true));
    let config = ConfigFile::of_user().unwrap();
    assert_eq!(config.get("path").last().unwrap(), &tools.to_string_lossy());
    assert_eq!(HistoryFile::open(None, 100).unwrap().read(), ["abc = 1", "def = 2"]);
    let places = Places::of_user().unwrap();
    assert_eq!(places.default, home.join("my bench"));
    assert_eq!(Bench::parse(&places, "~/my bench"), Ok(Bench::usual(&places)));
    assert!(!root.join("workbenches").exists() && FirstStart::look().is_none());

    // A start file without syntax of Octave can run.
    fs::remove_dir_all(&root).unwrap();
    fs::write(home.join(".octaverc"), "format long\n").unwrap();
    let mut h = window();
    click(&mut h, "Run ");
    save(&mut h, "first-run.png");
    click(&mut h, "OK");
    assert_eq!(config.get("startup"), [home.join(".octaverc").to_string_lossy()]);
    fs::remove_dir_all(&root).unwrap();

    // The folder of the program with its old name.
    let old = home.join(".eigenlab");
    let (bench, text) = (old.join("workbenches/default"), old.to_string_lossy().into_owned());
    fs::create_dir_all(&bench).unwrap();
    fs::create_dir_all(old.join("eigenrab")).unwrap();
    fs::write(old.join("config"), format!("workbench = {text}/workbenches/default\n")).unwrap();
    fs::write(old.join("history"), "abc = 1\n").unwrap();
    fs::write(old.join("eigenrab/settings.json"), "{}").unwrap();
    fs::write(old.join("eigenrab/workbenches.json"), format!(r#"{{"open":[],"recent":["{text}/mine"]}}"#)).unwrap();
    fs::write(bench.join("session"), format!("{text}/work\nabc\n")).unwrap();
    fs::write(bench.join("window.json"), format!(r#"{{"file":"{text}/work/a.m"}}"#)).unwrap();
    let lock = fs::File::create(bench.join("lock")).unwrap();
    lock.lock().unwrap();
    let before = all(&home);
    let mut h = window();
    assert!(has(&h, &text) && has(&h, "new name") && !has(&h, "settings file"));
    click(&mut h, "OK");
    assert!(h.state().answer.is_none() && has(&h, "Close all its windows"));
    save(&mut h, "first-move.png");
    click(&mut h, "No, quit");
    assert!(all(&home) == before);
    drop(lock);
    let mut other = window();
    let mut h = window();
    click(&mut h, "OK");
    assert_eq!(h.state().answer, Some(true));
    click(&mut other, "OK");
    assert_eq!(other.state().answer, Some(true), "another program moved the folder");
    assert!(!old.exists() && FirstStart::look().is_none());
    let places = Places::of_user().unwrap();
    assert_eq!(places, Places::under(&root));
    places.adopt().unwrap();
    places.adopt().unwrap();
    assert!(places.program().join("settings.json").is_file() && !root.join("eigenrab").exists());
    assert_eq!(HistoryFile::open(None, 100).unwrap().read(), ["abc = 1"]);
    let has_old = |f: &(PathBuf, _, Vec<u8>)| String::from_utf8_lossy(&f.2).contains(".eigenlab");
    assert!(!all(&root).iter().any(has_old));
    assert!(fs::read_to_string(root.join("workbenches/default/session")).unwrap().ends_with("/work\nabc\n"));
    fs::remove_dir_all(base).unwrap();
}
