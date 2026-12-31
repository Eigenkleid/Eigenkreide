// SPDX-License-Identifier: MPL-2.0
//! One test, because the working directory belongs to the process.
mod common;

use eframe::{
    App as _,
    egui::{Event, Key, PointerButton, ViewportCommand, ViewportId, accesskit::Role, pos2},
};
use egui_kittest::{Harness, kittest::Queryable};
use eigenkreide::{App, Remote, Settings, bench::Bench, places::Places};
use kreide_engine::{EigenKleid, Input, State};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

type Window = Harness<'static, App>;

static STARTED: Mutex<Vec<Vec<String>>> = Mutex::new(Vec::new());

fn started() -> Vec<Vec<String>> {
    std::mem::take(&mut STARTED.lock().unwrap())
}

fn window(bench: Bench, folder: &Path) -> Window {
    let gpu = common::gpu();
    let state = bench.folder().map(|f| State::open(f, true).unwrap());
    assert!(state.as_ref().is_none_or(State::keeps));
    let last = state.as_ref().and_then(|s| s.directory.clone()).unwrap_or(folder.into());
    let engine = Box::new(EigenKleid::start_with(&last, state, None, || {}));
    let settings = Settings::load(&Default::default(), None);
    let mut app = App::new(engine, Default::default(), Some(gpu.clone()), settings);
    app.launcher = |a| {
        STARTED.lock().unwrap().push(a.to_vec());
        Ok(())
    };
    app.enter(bench);
    let mut h = Harness::builder()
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
        );
    until(&mut h, "start", |h| exact(h, "Ready"));
    h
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
        if begin.elapsed() > Duration::from_secs(8) {
            save(h, "bench-failed.png");
            panic!("no {what}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    h.run_steps(3);
}
fn right_click_bar(h: &mut Window) {
    let pos = pos2(700.0, 12.0);
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        let button = PointerButton::Secondary;
        h.event(Event::PointerButton { pos, button, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(3);
}
fn run(h: &mut Window, code: &str) {
    h.state_mut().submit(code);
    until(h, code, |_| true);
}
/// The text of an item can have its keys behind it.
fn menu(h: &mut Window, title: &str, items: &[&str]) {
    click(h, title);
    for i in items {
        h.get_all_by_label_contains(i).last().unwrap().click();
        h.run_steps(4);
    }
}
fn click(h: &mut Window, label: &str) {
    h.get_all_by_label(label).next().unwrap().click();
    h.run_steps(4);
}
fn twice(h: &mut Window, label: &str) {
    // A pause, so that an earlier click does not count.
    h.run_steps(40);
    for _ in 0..2 {
        h.get_by_label(label).click();
        h.step();
    }
    h.run_steps(3);
}
fn save(h: &mut Window, name: &str) {
    if let Some(dir) = std::env::var_os("EIGENKREIDE_IMAGES") {
        fs::create_dir_all(&dir).unwrap();
        h.render().unwrap().save(Path::new(&dir).join(name)).unwrap();
    }
}
/// The end of the process.
fn end(mut h: Window) {
    h.state_mut().on_exit();
}
fn keep_as(h: &mut Window, name: &str) {
    click(h, "Keep as...");
    h.get_all_by_role(Role::TextInput).last().unwrap().focus();
    h.run_steps(2);
    h.event(Event::Text(name.into()));
    h.run_steps(2);
    click(h, "OK");
}
fn eigenkreide(base: &Path, arguments: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_eigenkreide"));
    c.args(arguments)
        .env("EIGENKLEID_PREFDIR", base)
        .env("DISPLAY", ":none")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    c
}

#[test]
fn workbenches() {
    let root = std::env::temp_dir().canonicalize().unwrap().join(format!("benches-{}", std::process::id()));
    let (base, work) = (root.join("base"), root.join("work"));
    fs::create_dir_all(&work).unwrap();
    for (f, text) in [("one.m", "first = 1;"), ("two.m", "second = 2;"), ("three.m", "third = 3;")] {
        fs::write(work.join(f), text).unwrap();
    }
    let places = Places::under(&base);
    fs::create_dir_all(&places.default).unwrap();
    fs::write(base.join("config"), "").unwrap();
    let parse = |n: &str| Bench::parse(&places, n).unwrap();

    // A temporary workbench gets a name, and then its variables and its window stay.
    let mut h = window(Bench::temporary(&places), &work);
    run(&mut h, "kept = magic(3); gone = 1; f = figure;");
    keep_as(&mut h, "default");
    assert!(exact(&h, "There is already a workbench default."));
    click(&mut h, "OK");
    keep_as(&mut h, "../beta");
    assert!(h.query_all_by_label_contains("the full path of a folder: /").count() > 0);
    click(&mut h, "OK");
    save(&mut h, "temporary.png");
    right_click_bar(&mut h);
    assert!(exact(&h, "This workbench is temporary and has no folder."));
    h.key_press(Key::Escape);
    h.run_steps(3);
    keep_as(&mut h, "alpha");
    assert!(!exact(&h, "Keep as..."));
    until(&mut h, "saved state", |_| base.join("workbenches/alpha/workspace.mat").exists());
    assert_eq!(parse("alpha").owner(), Some(std::process::id()));
    let folder = parse("alpha").folder().unwrap().to_string_lossy().into_owned();
    right_click_bar(&mut h);
    save(&mut h, "bar-menu.png");
    assert!(h.query_all_by_label_contains("/alpha").count() == 1 && exact(&h, "workbenches"));
    assert!(exact(&h, "/"), "all the folders above");
    h.get_by_label("Copy Full Path").click();
    h.step();
    let copied =
        |c: &eframe::egui::OutputCommand| matches!(c, eframe::egui::OutputCommand::CopyText(t) if *t == folder);
    assert!(h.output().platform_output.commands.iter().any(copied));
    h.run_steps(3);
    assert!(!exact(&h, "workbenches"), "the menu is closed");
    for name in ["one.m", "two.m", "three.m"] {
        twice(&mut h, name);
        until(&mut h, name, |h| h.query_all_by_label(name).count() > 1);
    }
    twice(&mut h, "kept");
    until(&mut h, "table", |h| h.query_all_by_label("kept").count() > 1);
    h.get_all_by_label("two.m").next().unwrap().click();
    h.run_steps(4);
    save(&mut h, "bench-before.png");
    run(&mut h, "clear gone");
    end(h);
    fs::remove_file(work.join("three.m")).unwrap();
    let text = fs::read_to_string(base.join("workbenches/alpha/window.json")).unwrap();
    assert!(text.contains("two.m") && text.contains("kept") && !text.contains("igure"), "{text}");

    // The next start has the same files and tabs, without the file that does not exist.
    let mut h = window(parse("alpha"), &root);
    h.run_steps(5);
    save(&mut h, "bench-after.png");
    assert!(h.query_all_by_label("two.m").count() > 1 && h.query_all_by_label("one.m").count() > 1);
    assert!(!exact(&h, "three.m") && !exact(&h, "gone"));
    assert!(h.query_all_by_label("kept").count() > 1);
    assert_eq!(h.get_all_by_role(Role::MultilineTextInput).count(), 2, "the prompt and one visible file");

    // Quit of the system asks nothing, and the changes come back one time.
    h.get_by_label("Editor").focus();
    h.run_steps(2);
    h.event(Event::Text("% new\n".into()));
    h.run_steps(3);
    end(h);
    let mut h = window(parse("alpha"), &root);
    h.run_steps(3);
    assert!(exact(&h, "• two.m"), "the changed text");
    assert_eq!(h.query_all_by_label("• two.m").count(), 1);

    // The bar starts other processes.
    started();
    menu(&mut h, "File", &["New Workbench"]);
    assert_eq!(started(), [["--new", work.to_str().unwrap()]]);
    let other = State::open(parse("beta").folder().unwrap(), true).unwrap();
    drop(other);
    h.state_mut().announce();
    menu(&mut h, "File", &["Open Recent Workbench"]);
    save(&mut h, "bench-menu.png");
    click(&mut h, "beta");
    assert_eq!(started(), [["--workbench", "beta"]]);
    let held = State::open(parse("beta").folder().unwrap(), true).unwrap();
    menu(&mut h, "File", &["Open Recent Workbench", "beta"]);
    assert!(exact(&h, "The workbench beta is open, but its window does not answer."));
    click(&mut h, "OK");
    drop(held);
    h.state_mut().answer_files = Some(|a| {
        let texts = vec![Path::new(&a.path).with_file_name("elsewhere").to_string_lossy().into_owned()];
        Input::Reply { texts, indices: vec![0] }
    });
    menu(&mut h, "File", &["Open Workbench..."]);
    h.run_steps(3);
    assert_eq!(started(), [["--workbench".to_owned(), root.join("elsewhere").to_string_lossy().into_owned()]]);

    // A second start brings this window to the front and ends; without tools the socket takes only signals.
    for tools in [false, true] {
        h.state_mut().listen(Remote::start(&places.program(), tools, || {}).unwrap());
        for flag in ["--workbench", "--workspace"] {
            let mut second = eigenkreide(&base, &[flag, "alpha"]).spawn().unwrap();
            let (begin, mut front) = (Instant::now(), false);
            let status = loop {
                h.step();
                let commands = &h.output().viewport_output[&ViewportId::ROOT].commands;
                front |= commands.contains(&ViewportCommand::Focus);
                if let Some(s) = second.try_wait().unwrap() {
                    break s;
                }
                assert!(begin.elapsed() < Duration::from_secs(20), "the second start does not end");
                std::thread::sleep(Duration::from_millis(5));
            };
            assert!(status.success() && front);
        }
        for (name, good) in [("alpha", tools), ("beta", false)] {
            use std::io::Write;
            let mut server = eigenkreide(&base, &["mcp", name]).spawn().unwrap();
            let call = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"status","arguments":{}}}"#;
            writeln!(server.stdin.take().unwrap(), "{call}").unwrap();
            let begin = Instant::now();
            while server.try_wait().unwrap().is_none() {
                h.step();
                assert!(begin.elapsed() < Duration::from_secs(20), "no answer");
                std::thread::sleep(Duration::from_millis(5));
            }
            let text = String::from_utf8(server.wait_with_output().unwrap().stdout).unwrap();
            assert_eq!(text.contains("Variables"), good, "{name} {text}");
        }
    }
    end(h);
    std::env::set_current_dir(common::folder()).unwrap();
    fs::remove_dir_all(root).unwrap();
}
