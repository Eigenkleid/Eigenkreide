// SPDX-License-Identifier: MPL-2.0
//! One test, because the current folder belongs to the process.
mod common;

use eframe::egui::{Event, Key, Modifiers, OutputCommand, PointerButton, Pos2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use eigenkreide::{App, Settings};
use kreide_engine::{Eigenkleid, Input};
use std::{
    fs,
    time::{Duration, Instant},
};

type Window = Harness<'static, App>;

fn window(folder: &std::path::Path) -> Window {
    let gpu = common::gpu();
    let engine = Box::new(Eigenkleid::start(folder, || {}));
    let app = App::new(engine, Default::default(), Some(gpu.clone()), Settings::load(&Default::default(), None));
    Harness::builder()
        .with_size([1200.0, 800.0])
        .with_step_dt(1.0 / 60.0)
        .with_accessibility_check(false)
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(gpu))
        .build_ui_state(
            |ui, app: &mut App| {
                app.work(ui.ctx());
                app.show(ui);
            },
            app,
        )
}
fn has(h: &Window, text: &str) -> bool {
    h.query_all_by_label_contains(text).count() > 0
}
fn exact(h: &Window, text: &str) -> bool {
    h.query_all_by_label(text).count() > 0
}
fn until(h: &mut Window, what: &str, good: impl Fn(&Window) -> bool) {
    let begin = Instant::now();
    loop {
        h.step();
        if good(h) && !h.state().is_running() {
            break;
        }
        if begin.elapsed() > Duration::from_secs(20) {
            save(h, "editor-failed.png");
            panic!("no {what}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run_steps(3);
}
fn click(h: &mut Window, label: &str) {
    h.get_all_by_label(label).next().unwrap().click();
    h.run_steps(3);
}
fn twice(h: &mut Window, label: &str) {
    // A pause, so that an earlier click does not count.
    h.run_steps(40);
    for _ in 0..2 {
        h.get_all_by_label(label).next().unwrap().click();
        h.step();
    }
    h.run_steps(3);
}
fn run(h: &mut Window, code: &str) {
    h.state_mut().submit(code);
    until(h, code, |_| true);
}
fn copied(h: &Window, path: &std::path::Path) -> bool {
    let good = |c: &OutputCommand| matches!(c, OutputCommand::CopyText(t) if *t == path.to_string_lossy());
    h.output().platform_output.commands.iter().any(good)
}
fn press(h: &mut Window, pos: Pos2, button: PointerButton) {
    h.run_steps(40);
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(3);
}
/// The place of the tab of a file, which is at the top on the left.
fn tab(h: &Window, name: &str) -> Option<Pos2> {
    let all = h.query_all_by_label(name).map(|n| n.rect().center());
    all.into_iter().find(|p| p.y < 70.0 && p.x < 850.0)
}
fn tab_menu(h: &mut Window, name: &str) {
    let pos = tab(h, name).expect(name);
    press(h, pos, PointerButton::Secondary);
}
fn save(h: &mut Window, name: &str) {
    if let Some(dir) = std::env::var_os("EIGENKREIDE_IMAGES") {
        h.render().unwrap().save(std::path::Path::new(&dir).join(name)).unwrap();
    }
}

#[test]
fn files_editor_and_run() {
    let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("kreide-editor-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("inner")).unwrap();
    let script = "% a script\nfor k = 1:3\n  total = k * 14;\nend\ns = 'text';\n";
    fs::write(dir.join("first.m"), script).unwrap();
    let mut h = window(&dir);
    until(&mut h, "files", |h| has(h, "first.m") && has(h, "inner"));
    assert!(h.query_all_by_label("Workbench").count() > 0);

    twice(&mut h, "first.m");
    save(&mut h, "editor-open.png");
    assert!(has(&h, "Run"));
    h.get_all_by_label("Run").last().unwrap().click();
    h.run_steps(3);
    until(&mut h, "value", |h| has(h, "42"));
    assert!(has(&h, "λ first"), "the command is in the command window");
    save(&mut h, "editor.png");

    // The keyboard goes to the editor after a click on it.
    h.get_by_label("Editor").focus();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("a = 1;\nb = nothing_here;\n".into()));
    h.run_steps(3);
    assert!(has(&h, "• first.m"), "a mark for changes");
    assert_eq!(fs::read_to_string(dir.join("first.m")).unwrap(), script);
    h.key_press(Key::F5);
    until(&mut h, "error", |h| has(h, "error: ") && !has(h, "• first.m"));
    assert!(fs::read_to_string(dir.join("first.m")).unwrap().starts_with("a = 1;"));
    let error = h.query_all_by_label_contains("error: ").next().unwrap();
    error.click();
    h.run_steps(3);
    h.event(Event::Text("% here ".into()));
    h.run_steps(3);
    save(&mut h, "editor-error.png");
    h.key_press_modifiers(Modifiers::COMMAND, Key::S);
    until(&mut h, "file", |h| !has(h, "• first.m"));
    assert_eq!(fs::read_to_string(dir.join("first.m")).unwrap(), "a = 1;\n% here b = nothing_here;\n");

    h.state_mut().submit("saved = 5; save('data.mat', 'saved'); clear saved");
    until(&mut h, "data file", |h| exact(h, "data.mat"));
    twice(&mut h, "data.mat");
    assert!(has(&h, "Load data.mat?"));
    save(&mut h, "editor-load.png");
    click(&mut h, "Load");
    until(&mut h, "variable", |h| h.query_all_by_label("saved").count() > 0);

    fs::create_dir_all(dir.join("inner/deep")).unwrap();
    fs::write(dir.join("inner/deep/below.m"), "below_value = 91;\n").unwrap();
    h.run_steps(40);
    click(&mut h, "inner/");
    h.run_steps(40);
    click(&mut h, "deep/");
    assert!(exact(&h, "below.m") && exact(&h, "data.mat"), "the tree is open in the same folder");
    twice(&mut h, "below.m");
    save(&mut h, "editor-tree.png");
    h.get_all_by_label("Run").last().unwrap().click();
    h.run_steps(3);
    until(&mut h, "value of the file below", |h| exact(h, "below_value"));
    assert_eq!(std::env::current_dir().unwrap(), dir, "no change of the folder");
    assert!(exact(&h, "deep/"), "the tree stays open after a command");
    twice(&mut h, "below.m");
    // Cmd alone keeps the keyboard in the editor.
    h.get_by_label("Editor").focus();
    h.run_steps(2);
    let focus = |h: &Window| h.ctx.memory(|m| m.focused());
    let editor = focus(&h);
    h.key_press(Key::SuperLeft);
    h.run_steps(3);
    assert!(editor.is_some() && focus(&h) == editor);
    assert_eq!(h.query_all_by_label("below.m").count(), 2, "the tab and the tree");
    h.key_press_modifiers(Modifiers::COMMAND, Key::W);
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("below.m").count(), 1, "Cmd+W closes the file");

    assert!(has(&h, &dir.to_string_lossy()) || has(&h, &format!("/{}", dir.file_name().unwrap().to_string_lossy())));
    save(&mut h, "editor-path.png");
    h.run_steps(40);
    h.get_by_label("deep/").click_secondary();
    h.run_steps(3);
    click(&mut h, "Set as current folder");
    until(&mut h, "deep folder", |h| !exact(h, "deep/"));
    assert_eq!(std::env::current_dir().unwrap(), dir.join("inner/deep"));
    for _ in 0..2 {
        h.run_steps(40);
        click(&mut h, "Up");
        until(&mut h, "parent folder", |_| true);
    }
    assert_eq!(std::env::current_dir().unwrap(), dir);
    until(&mut h, "tree", |h| exact(h, "deep/"));
    twice(&mut h, "inner/");
    until(&mut h, "inner folder", |h| !exact(h, "data.mat"));
    assert_eq!(std::env::current_dir().unwrap(), dir.join("inner"));

    h.state_mut().answer_files = Some(|a| {
        let path = std::path::Path::new(&a.path).with_file_name("fresh.m");
        Input::Reply { texts: vec![path.to_string_lossy().into_owned()], indices: vec![0] }
    });
    click(&mut h, "New");
    h.event(Event::Text("fresh_value = 77;".into()));
    h.run_steps(3);
    h.get_all_by_label("Run").last().unwrap().click();
    h.run_steps(3);
    until(&mut h, "new file", |h| has(h, "fresh_value") && has(h, "fresh.m"));
    assert_eq!(fs::read_to_string(dir.join("inner/fresh.m")).unwrap(), "fresh_value = 77;");
    click(&mut h, "Up");
    until(&mut h, "parent", |h| has(h, "inner/"));

    // The question for the first folder; the first answer is Cancel.
    let before = h.state_mut().answer_files.replace(|_| Input::Cancel);
    h.state_mut().ask_folder = true;
    h.run_steps(3);
    assert!(exact(&h, "inner/"));
    h.state_mut().answer_files = Some(|a| {
        let path = std::path::Path::new(&a.path).join("inner");
        Input::Reply { texts: vec![path.to_string_lossy().into_owned()], indices: vec![0] }
    });
    h.state_mut().ask_folder = true;
    h.run_steps(3);
    until(&mut h, "selected folder", |h| !exact(h, "inner/"));
    assert_eq!(std::env::current_dir().unwrap(), dir.join("inner"));
    h.state_mut().answer_files = before;
    click(&mut h, "Up");
    until(&mut h, "parent again", |h| has(h, "inner/"));

    // The menu of the tab of a file.
    let fresh = dir.join("inner/fresh.m");
    tab_menu(&mut h, "fresh.m");
    save(&mut h, "tab-menu.png");
    assert!(has(&h, "/inner/fresh.m"));
    h.get_by_label("Copy Full Path").click();
    h.step();
    assert!(copied(&h, &fresh));
    h.run_steps(3);
    assert!(!exact(&h, "Copy Full Path"), "the menu is closed");
    if exact(&h, "deep/") {
        h.run_steps(40);
        click(&mut h, "inner/");
    }
    assert_eq!(h.query_all_by_label("fresh.m").count(), 1);
    tab_menu(&mut h, "fresh.m");
    click(&mut h, "Reveal in Files");
    save(&mut h, "tab-reveal.png");
    assert_eq!(h.query_all_by_label("fresh.m").count(), 2, "the tab and the tree");

    // The same menu in the pane with the files.
    for (name, path, open, other) in [
        ("fresh.m", fresh.clone(), "Open Containing Folder", eigenkreide::paths::OPEN),
        ("deep/", dir.join("inner/deep"), eigenkreide::paths::OPEN, "Open Containing Folder"),
    ] {
        h.run_steps(40);
        h.query_all_by_label(name).find(|n| n.rect().left() > 850.0).unwrap().click_secondary();
        h.run_steps(3);
        save(&mut h, if name == "deep/" { "files-folder.png" } else { "files-file.png" });
        assert!(exact(&h, open) && !exact(&h, other), "{name}");
        assert_eq!(exact(&h, "Set as current folder"), name == "deep/");
        assert!(has(&h, if name == "deep/" { "/inner/deep" } else { "/inner/fresh.m" }));
        h.get_by_label("Copy Full Path").click();
        h.step();
        assert!(copied(&h, &path), "{name}");
        h.run_steps(3);
        assert!(!exact(&h, "Copy Full Path"));
    }

    // A file without a path, and a file outside of the current folder.
    let count = |h: &Window| h.query_all_by_label_contains("untitled.m").count();
    h.state_mut().answer_files = Some(|_| Input::Cancel);
    click(&mut h, "New");
    assert_eq!(count(&h), 1);
    tab_menu(&mut h, "untitled.m");
    assert!(exact(&h, "This file is not saved yet."));
    let off = |h: &Window, name: &str| h.get_by_label(name).accesskit_node().is_disabled();
    assert!(["Copy Full Path", "Open Containing Folder", "Reveal in Files"].iter().all(|n| off(&h, n)));
    assert!(!off(&h, "Close Others"));
    h.key_press(Key::Escape);
    h.run_steps(3);
    run(&mut h, "cd inner/deep");
    tab_menu(&mut h, "fresh.m");
    assert!(off(&h, "Reveal in Files") && !off(&h, "Copy Full Path"));
    h.key_press(Key::Escape);
    h.run_steps(3);
    run(&mut h, "cd ../..");

    // Close Others asks for the file with changes.
    let first = tab(&h, "first.m").expect("the first file is open");
    press(&mut h, first, PointerButton::Primary);
    h.get_by_label("Editor").focus();
    h.run_steps(2);
    h.event(Event::Text("y".into()));
    h.run_steps(3);
    tab_menu(&mut h, "fresh.m");
    click(&mut h, "Close Others");
    h.run_steps(3);
    assert!(count(&h) == 0 && has(&h, "Save the changes of first.m?"));
    save(&mut h, "tab-others.png");
    click(&mut h, "Discard");
    assert!(tab(&h, "first.m").is_none() && tab(&h, "• first.m").is_none() && tab(&h, "fresh.m").is_some());

    // The window asks before it closes with changes.
    h.get_by_label("Editor").focus();
    h.run_steps(2);
    h.event(Event::Text("x".into()));
    h.run_steps(3);
    assert!(has(&h, "• fresh.m"));
    let root = eframe::egui::ViewportId::ROOT;
    h.input_mut().viewports.get_mut(&root).unwrap().events.push(eframe::egui::ViewportEvent::Close);
    h.run_steps(3);
    assert!(has(&h, "1 file has changes that are not saved."));
    save(&mut h, "editor-close.png");
    click(&mut h, "Cancel");
    assert!(has(&h, "• fresh.m"));
    drop(h);
    std::env::set_current_dir(common::folder()).unwrap();
    fs::remove_dir_all(dir).unwrap();
}
