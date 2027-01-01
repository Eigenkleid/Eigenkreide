// SPDX-License-Identifier: MPL-2.0
//! The menus in the window, which have the same model as the menu bar of macOS. One test, because the working directory
//! belongs to the process.
mod common;

use eframe::egui::{Event, Key, Modifiers, ViewportCommand, ViewportId, os::OperatingSystem};
use egui_kittest::{Harness, kittest::Queryable};
use eigenkreide::{App, Settings, bench::Bench};
use kreide_engine::{Eigenkleid, Input};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    path::Path,
    time::{Duration, Instant},
};

type Window = Harness<'static, App>;

fn count(h: &Window, text: &str) -> usize {
    h.query_all_by_label(text).count()
}
fn until(h: &mut Window, what: &str, good: impl Fn(&Window) -> bool) {
    let begin = Instant::now();
    loop {
        h.step();
        if good(h) && !h.state().is_running() {
            break;
        }
        if begin.elapsed() > Duration::from_secs(10) {
            save(h, "menu-failed.png");
            panic!("no {what}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run_steps(3);
}
fn click(h: &mut Window, label: &str) {
    h.get_all_by_label(label).next().unwrap().click();
    h.run_steps(4);
}
/// The text of an item can have its keys behind it.
fn menu(h: &mut Window, title: &str, item: &str) {
    click(h, title);
    h.get_all_by_label_contains(item).last().unwrap().click();
    h.run_steps(4);
}
fn text(h: &mut Window, text: &str) {
    h.event(Event::Text(text.into()));
    h.run_steps(3);
}
fn key(h: &mut Window, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(4);
}
fn editor(h: &Window) -> String {
    h.get_by_label("Editor").value().unwrap()
}
fn prompt(h: &Window) -> String {
    h.get_by_label("Command").value().unwrap_or_default()
}
fn save(h: &mut Window, name: &str) {
    if let Some(dir) = std::env::var_os("EIGENKREIDE_IMAGES") {
        fs::create_dir_all(&dir).unwrap();
        h.render().unwrap().save(Path::new(&dir).join(name)).unwrap();
    }
}

/// The prompt keeps its Ctrl keys on Linux; the text of the prompt is "x = 5" before and after.
fn keys_of_linux(h: &mut Window) {
    let ctrl = Modifiers::CTRL | Modifiers::COMMAND;
    let system = h.ctx.os();
    h.ctx.set_os(OperatingSystem::Nix);
    let shown = |h: &mut Window, title: &str, item: &str| {
        click(h, title);
        let all = count(h, item);
        save(h, &format!("linux-{title}.png"));
        key(h, Modifiers::NONE, Key::Escape);
        all
    };
    // These items show no keys at the prompt, and the others do.
    assert_eq!((shown(h, "Edit", "Select All"), shown(h, "Edit", "Find...")), (1, 1));
    assert_eq!((shown(h, "File", "New File"), shown(h, "File", "Close Tab")), (1, 1));
    assert_eq!((shown(h, "Edit", "Undo Ctrl+Z"), shown(h, "Edit", "Paste Ctrl+V")), (1, 1));

    // The real keys, also directly after a menu was open.
    key(h, ctrl, Key::A);
    text(h, "a");
    assert_eq!(prompt(h), "ax = 5");
    key(h, ctrl, Key::E);
    key(h, ctrl, Key::B);
    key(h, ctrl, Key::F);
    text(h, "0");
    assert_eq!(prompt(h), "ax = 50");
    key(h, ctrl, Key::W);
    assert_eq!(prompt(h), "ax = ");
    key(h, ctrl, Key::Y);
    assert_eq!(prompt(h), "ax = 50");
    key(h, ctrl, Key::U);
    assert_eq!(prompt(h), "");
    key(h, ctrl, Key::Z);
    key(h, ctrl | Modifiers::SHIFT, Key::Z);
    assert_eq!(prompt(h), "");
    assert_eq!(count(h, "Editor"), 0, "Ctrl+N makes no file");

    // The items of the menu.
    menu(h, "Edit", "Undo");
    assert_eq!(prompt(h), "ax = 50");
    menu(h, "Edit", "Select All");
    text(h, "x = 5");
    assert_eq!(prompt(h), "x = 5");
    menu(h, "Help", "Keyboard Shortcuts");
    assert_eq!(count(h, "Ctrl+A (not at the prompt)"), 1);
    save(h, "linux-keys.png");
    click(h, "Close window");
    h.ctx.set_os(system);
}

#[test]
fn menus_do_their_work() {
    const CMD: Modifiers = Modifiers::COMMAND;
    let shift = CMD | Modifiers::SHIFT;
    let root = std::env::temp_dir().canonicalize().unwrap().join(format!("kreide-menu-{}", std::process::id()));
    let (base, work) = (root.join("base"), root.join("work"));
    fs::create_dir_all(&base).unwrap();
    fs::create_dir_all(&work).unwrap();
    let file = work.join("steps.m");
    let lines: Vec<String> = (1..=60).map(|k| format!("v{k} = {k};\n")).collect();
    fs::write(&file, lines.concat() + "last = v7;\n").unwrap();

    // The socket of another process.
    fs::create_dir_all(base.join("eigenkreide")).unwrap();
    let peer = UnixListener::bind(base.join("eigenkreide/1.window")).unwrap();
    fs::write(base.join("eigenkreide/1.name"), r#"{"name": "other bench", "folder": "/x", "temporary": false}"#)
        .unwrap();
    fs::write(base.join("eigenkreide/2.name"), r#"{"name": "ended", "folder": "/x", "temporary": false}"#).unwrap();
    fs::write(base.join("eigenkreide/2.window"), "").unwrap();
    let asked = std::thread::spawn(move || {
        for s in peer.incoming().flatten() {
            let mut line = String::new();
            BufReader::new(&s).read_line(&mut line).unwrap();
            if !line.is_empty() {
                (&s).write_all(b"{}\n").unwrap();
                return line;
            }
        }
        String::new()
    });

    let gpu = common::gpu();
    let engine = Box::new(Eigenkleid::start(&work, || {}));
    let mut app = App::new(engine, Default::default(), Some(gpu.clone()), Settings::load(&Default::default(), None));
    app.answer_files = Some(|a| {
        let texts = vec![Path::new(&a.path).join("steps.m").to_string_lossy().into_owned()];
        Input::Reply { texts, indices: vec![0] }
    });
    app.enter(Bench::temporary(&eigenkreide::places::Places::under(&base)));
    let mut h = Harness::builder()
        .with_size([1200.0, 800.0])
        .with_step_dt(1.0 / 60.0)
        .with_accessibility_check(false)
        .with_os(OperatingSystem::from_target_os())
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(gpu))
        .build_ui_state(
            |ui, app: &mut App| {
                app.work(ui.ctx());
                app.show(ui);
            },
            app,
        );
    until(&mut h, "start", |h| count(h, "Ready") > 0);

    // Edit acts on the prompt, also after the click on the menu.
    text(&mut h, "abc");
    menu(&mut h, "Edit", "Undo");
    assert_ne!(prompt(&h), "abc");
    menu(&mut h, "Edit", "Redo");
    assert_eq!(prompt(&h), "abc");
    key(&mut h, Modifiers::CTRL, Key::Z);
    assert_ne!(prompt(&h), "abc");
    key(&mut h, Modifiers::CTRL | Modifiers::SHIFT, Key::Z);
    assert_eq!(prompt(&h), "abc");
    menu(&mut h, "Edit", "Select All");
    text(&mut h, "x = 5");
    assert_eq!(prompt(&h), "x = 5");
    keys_of_linux(&mut h);
    assert_eq!(prompt(&h), "x = 5");
    key(&mut h, Modifiers::NONE, Key::Enter);
    until(&mut h, "x", |h| count(h, "λ x = 5") == 1);

    // The editor: open, undo, save, run.
    menu(&mut h, "File", "Open File...");
    until(&mut h, "file", |h| count(h, "steps.m") > 1);
    h.get_by_label("Editor").focus();
    h.run_steps(2);
    text(&mut h, "% ");
    let changed = editor(&h);
    assert!(changed.starts_with("% v1") || changed.contains("% "));
    menu(&mut h, "Edit", "Undo");
    assert_ne!(editor(&h), changed);
    menu(&mut h, "Edit", "Redo");
    assert_eq!(editor(&h), changed);
    assert_eq!(count(&h, "• steps.m"), 1);
    menu(&mut h, "Edit", "Undo");
    key(&mut h, CMD, Key::S);
    assert_eq!(count(&h, "• steps.m"), 0);

    // The search shows the last line, and then the line can run alone.
    menu(&mut h, "Edit", "Find...");
    text(&mut h, "V7");
    assert_eq!(count(&h, "1 of 2"), 1);
    key(&mut h, CMD, Key::G);
    assert_eq!(count(&h, "2 of 2"), 1);
    save(&mut h, "find.png");
    key(&mut h, Modifiers::NONE, Key::Enter);
    assert_eq!(count(&h, "1 of 2"), 1);
    key(&mut h, shift, Key::G);
    assert_eq!(count(&h, "2 of 2"), 1);
    key(&mut h, Modifiers::NONE, Key::Escape);
    assert_eq!(count(&h, "Find in the file"), 0);
    assert!(h.get_by_label("Editor").is_focused());
    key(&mut h, Modifiers::NONE, Key::F5);
    until(&mut h, "last", |h| count(h, "last") > 0);
    h.state_mut().submit("clear last; v7 = 1;");
    until(&mut h, "clear", |h| count(h, "last") == 0);
    menu(&mut h, "Run", "Run Selection");
    until(&mut h, "selection", |h| count(h, "λ v7") == 1);

    // The output.
    h.get_by_label("Command").focus();
    h.run_steps(2);
    key(&mut h, if cfg!(target_os = "macos") { CMD } else { Modifiers::NONE }, Key::F);
    if cfg!(target_os = "macos") {
        text(&mut h, "x = 5");
        assert_eq!(count(&h, "Find in the output"), 1);
        assert!(h.query_all_by_label_contains(" of ").count() > 0);
        save(&mut h, "find-output.png");
        click(&mut h, "Done");
    }

    // View.
    let workbench = |h: &Window| h.query_all_by_label("Size").count();
    assert_eq!(workbench(&h), 1);
    key(&mut h, CMD, Key::Num2);
    assert_eq!(workbench(&h), 0);
    menu(&mut h, "View", "Workbench");
    assert_eq!(workbench(&h), 1);
    let size = |h: &Window| h.ctx.global_style().text_styles[&eframe::egui::TextStyle::Monospace].size;
    let usual = size(&h);
    menu(&mut h, "View", "Larger Text");
    key(&mut h, CMD, Key::Equals);
    assert_eq!(size(&h), usual + 2.0);
    menu(&mut h, "View", "Usual Text Size");
    assert_eq!(size(&h), usual);

    // Window: the other process comes to the front, and one that ended is not in the list.
    click(&mut h, "Window");
    save(&mut h, "window-menu.png");
    assert_eq!((count(&h, "Temporary workbench"), count(&h, "ended")), (1, 0));
    click(&mut h, "other bench");
    assert!(asked.join().unwrap().contains("show"));

    menu(&mut h, "Help", "About Eigenkreide");
    assert_eq!((count(&h, "Licenses and third-party notices"), count(&h, "THIRD-PARTY NOTICES")), (1, 1));
    let library = format!("With Eigenkleid {}", kreide_engine::EIGENKLEID_VERSION);
    assert_eq!(h.query_all_by_label_contains(&library).count(), 1);
    save(&mut h, "about.png");
    click(&mut h, "Close window");
    menu(&mut h, "Help", "Keyboard Shortcuts");
    save(&mut h, "keys.png");
    click(&mut h, "Close window");
    h.get_by_label("Editor").focus();
    h.run_steps(2);
    menu(&mut h, "File", "Close Tab");
    assert_eq!(count(&h, "Editor"), 0);
    // Only the press, because the output is the one of the last event.
    h.event(Event::Key { key: Key::Q, physical_key: None, pressed: true, repeat: false, modifiers: CMD });
    h.step();
    assert!(h.output().viewport_output[&ViewportId::ROOT].commands.contains(&ViewportCommand::Close));
    std::env::set_current_dir(common::folder()).unwrap();
    fs::remove_dir_all(root).unwrap();
}
