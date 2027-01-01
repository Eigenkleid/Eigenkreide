// SPDX-License-Identifier: MPL-2.0
mod common;

use egui_kittest::{Harness, kittest::Queryable};
use eigenkreide::{App, Settings};
use kreide_engine::{ConfigFile, Eigenkleid};
use std::time::{Duration, Instant};

fn window() -> Harness<'static, App> {
    window_with(None)
}
fn window_with(file: Option<std::path::PathBuf>) -> Harness<'static, App> {
    let engine = Eigenkleid::start(&common::folder(), || {});
    let gpu = common::gpu();
    let app = App::new(
        Box::new(engine),
        Default::default(),
        Some(gpu.clone()),
        Settings::load(&Default::default(), file.clone()),
    );
    harness(app, gpu, file)
}
fn harness(app: App, gpu: eframe::egui_wgpu::RenderState, file: Option<std::path::PathBuf>) -> Harness<'static, App> {
    Harness::builder()
        .with_size([1200.0, 800.0])
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(move |ctx| drop(Settings::load(ctx, file.clone())))
        .with_accessibility_check(false) // the splitters of egui_dock have no names
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(gpu))
        .build_ui_state(
            |ui, app: &mut App| {
                app.work(ui.ctx());
                app.show(ui);
            },
            app,
        )
}
fn wait(h: &mut Harness<'_, App>) {
    let begin = Instant::now();
    h.run_steps(2);
    while h.state().is_running() {
        assert!(begin.elapsed() < Duration::from_secs(20), "no answer");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    h.run_steps(4);
}
fn enter(h: &mut Harness<'_, App>, code: &str) {
    h.event(eframe::egui::Event::Text(code.to_owned()));
    h.step();
    h.key_press(eframe::egui::Key::Enter);
    wait(h);
}
fn save(h: &mut Harness<'_, App>, name: &str) {
    if let Some(dir) = std::env::var_os("EIGENKREIDE_IMAGES") {
        h.render().unwrap().save(std::path::Path::new(&dir).join(name)).unwrap();
    }
}

#[test]
fn typed_command_shows_output_and_workspace() {
    let mut h = window();
    h.run_steps(3);
    enter(&mut h, "answer = 6 * 7");
    assert!(h.query_all_by_label("λ answer = 6 * 7").count() > 0);
    assert_eq!(h.query_all_by_label_contains("42").count(), 2, "output and workspace");
    assert!(h.query_all_by_label("answer").count() > 0, "the workspace must show the variable");
    enter(&mut h, "undefined_name");
    assert!(h.query_all_by_label_contains("error: ").count() > 0);
    save(&mut h, "command.png");
}

#[test]
fn keys_of_the_prompt() {
    use eframe::egui::{Event, Key, Modifiers};
    let mut h = window();
    h.run_steps(3);
    enter(&mut h, "first = 1;");
    enter(&mut h, "second = 2;");
    let text = |h: &mut Harness<'_, App>, t: &str| h.event(Event::Text(t.to_owned()));
    let ctrl = |h: &mut Harness<'_, App>, k: Key| h.key_press_modifiers(Modifiers::CTRL, k);
    // All in one frame, so that the order of text and commands matters.
    text(&mut h, "= 5 + 6");
    ctrl(&mut h, Key::A);
    text(&mut h, "sum ");
    ctrl(&mut h, Key::E);
    text(&mut h, " junk");
    ctrl(&mut h, Key::W);
    h.key_press(Key::Enter);
    wait(&mut h);
    assert!(h.query_all_by_label("λ sum = 5 + 6").count() > 0);
    ctrl(&mut h, Key::R);
    text(&mut h, "FIRST".to_lowercase().as_str());
    h.run_steps(2);
    assert!(h.query_all_by_label("search 'first' λ").count() > 0);
    save(&mut h, "search.png");
    h.key_press(Key::Escape);
    h.run_steps(2);
    ctrl(&mut h, Key::E);
    h.key_press_modifiers(Modifiers::ALT, Key::B);
    text(&mut h, "4");
    h.key_press(Key::Enter);
    wait(&mut h);
    assert!(h.query_all_by_label("λ first = 41;").count() > 0, "Escape keeps the found command and the focus");
    ctrl(&mut h, Key::P);
    ctrl(&mut h, Key::P);
    ctrl(&mut h, Key::N);
    ctrl(&mut h, Key::L);
    h.key_press(Key::Enter);
    wait(&mut h);
    assert_eq!(h.query_all_by_label("λ first = 41;").count(), 1, "Ctrl+L removes the earlier output");
}

/// Waits until the label is there.
fn shows(h: &mut Harness<'_, App>, label: &str) {
    let begin = Instant::now();
    while h.query_all_by_label_contains(label).count() == 0 {
        assert!(begin.elapsed() < Duration::from_secs(20), "no {label}");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
}

#[test]
fn tab_completes() {
    use eframe::egui::{Event, Key, Modifiers};
    let mut h = window();
    h.run_steps(3);
    enter(&mut h, "zebra.stripes = 11; zebra.strong = 22; zebra.weight = 33;");
    let text = |h: &mut Harness<'_, App>, t: &str| h.event(Event::Text(t.to_owned()));
    text(&mut h, "zebra.st");
    h.key_press(Key::Tab);
    shows(&mut h, "1 stripes");
    save(&mut h, "completion.png");
    h.key_press(Key::Tab);
    h.key_press(Key::Tab);
    h.key_press_modifiers(Modifiers::SHIFT, Key::Tab);
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(h.query_all_by_label_contains("1 stripes").count(), 0, "the menu is closed");
    text(&mut h, " + 1");
    h.key_press(Key::Enter);
    wait(&mut h);
    assert!(h.query_all_by_label("λ zebra.stripes + 1").count() > 0);
    text(&mut h, "zebra.str");
    h.key_press(Key::Tab);
    shows(&mut h, "2 strong");
    h.key_press(Key::Num2);
    text(&mut h, "2");
    h.key_press(Key::Enter);
    wait(&mut h);
    assert!(h.query_all_by_label("λ zebra.strong").count() > 0);
}

#[test]
fn prompt_gets_the_keyboard_again() {
    use eframe::egui::{Event, Key, pos2};
    let mut h = window();
    h.run_steps(3);
    enter(&mut h, "a = 1;");
    let click = |h: &mut Harness<'_, App>, x: f32, y: f32| {
        h.drag_at(pos2(x, y));
        h.step();
        h.drop_at(pos2(x, y));
        h.run_steps(3);
    };
    let focused = |h: &Harness<'_, App>| h.ctx.memory(|m| m.focused().is_some());
    // The prompt, its sign, the empty output, a line of the output.
    for (k, (x, y)) in [(300.0, 770.0), (15.0, 770.0), (300.0, 400.0), (30.0, 70.0)].into_iter().enumerate() {
        click(&mut h, 1000.0, 400.0);
        assert!(!focused(&h));
        click(&mut h, x, y);
        assert!(focused(&h), "a click at {x}, {y} must give the keyboard to the prompt");
        enter(&mut h, &format!("b{k} = 1;"));
        assert_eq!(h.query_all_by_label(&format!("λ b{k} = 1;")).count(), 1);
    }
    click(&mut h, 1000.0, 400.0);
    enter(&mut h, "without = 'a click';");
    assert_eq!(h.query_all_by_label("λ without = 'a click';").count(), 1);
    // A key that only changes others does not move the keyboard.
    click(&mut h, 1000.0, 400.0);
    for key in [Key::SuperLeft, Key::SuperRight, Key::ShiftLeft, Key::AltLeft, Key::ControlLeft] {
        h.key_press(key);
        h.run_steps(2);
        assert!(!focused(&h), "{key:?}");
    }
    h.key_press(Key::ArrowLeft);
    h.run_steps(2);
    assert!(focused(&h));
    // The text stays when the keyboard goes away and comes back.
    h.event(Event::Text("par".into()));
    h.run_steps(2);
    click(&mut h, 1000.0, 400.0);
    enter(&mut h, "t = 2;");
    assert_eq!(h.query_all_by_label("λ part = 2;").count(), 1);
}

#[test]
fn settings_change_and_stay() {
    use eframe::egui::{Event, Key, Theme};
    let folder = std::env::temp_dir().join(format!("kreide-settings-{}", std::process::id()));
    let file = folder.join("settings.json");
    let click = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by_label(name).click();
        h.run_steps(4);
    };
    let mut h = window_with(Some(file.clone()));
    h.run_steps(3);
    h.state_mut().submit("a = magic(4), plot(a); title('Lines'); undefined_name");
    wait(&mut h);
    click(&mut h, "View");
    save(&mut h, "view-menu.png");
    assert_eq!(h.query_all_by_label_contains("Commands").count(), 2, "the tab and the menu");
    h.get_by_label_contains("Theme").click();
    h.run_steps(4);
    click(&mut h, "Light");
    assert_eq!(h.ctx.theme(), Theme::Light);
    h.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::Comma);
    h.run_steps(4);
    let begin = Instant::now();
    while h.query_all_by_label("Default").count() < 2 {
        assert!(begin.elapsed() < Duration::from_secs(20), "no list of fonts");
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    }
    if cfg!(target_os = "macos") {
        h.get_all_by_role(eframe::egui::accesskit::Role::TextInput).last().unwrap().focus();
        h.run_steps(2);
        h.event(Event::Text("courier new".into()));
        h.run_steps(3);
        click(&mut h, "Courier New");
        assert!(std::fs::read_to_string(&file).unwrap().contains("Courier New"));
    }
    save(&mut h, "fonts.png");
    drop(h);
    let mut h = window_with(Some(file.clone()));
    // The test program sets its own theme at the start.
    drop(Settings::load(&h.ctx, Some(file)));
    h.run_steps(3);
    assert_eq!(h.ctx.theme(), Theme::Light, "the next start has the same theme");
    enter(&mut h, "x = linspace(0, 1, 5)");
    save(&mut h, "light.png");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn settings_shared_with_eigenkleid() {
    use eframe::egui::{Event, Key, accesskit::Role};
    let folder = std::env::temp_dir().join(format!("kreide-shared-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let script = folder.join("begin.m");
    std::fs::write(&script, "started = 42;\nundefined_name\n").unwrap();
    let file = folder.join("config");
    let text = format!("% mine\nprompt = \" >> \"\nstartup = {}\nformat = big\n", script.display());
    std::fs::write(&file, text).unwrap();
    let config = Some(ConfigFile::new(file.clone()));
    let gpu = common::gpu();
    let engine = Eigenkleid::start_with(&common::folder(), None, config.clone(), || {});
    let settings = Settings::load(&Default::default(), None).share(config);
    let app = App::new(Box::new(engine), Default::default(), Some(gpu.clone()), settings);
    let mut h = harness(app, gpu, None);
    h.run_steps(3);
    enter(&mut h, "x = pi");
    assert_eq!(h.query_all_by_label(" >>  x = pi").count(), 1);
    assert_eq!(h.query_all_by_label_contains("format must be short or long").count(), 1);
    assert_eq!(h.query_all_by_label_contains("undefined_name").count(), 1);
    assert_eq!(h.query_all_by_label("started").count(), 1, "the startup script ran");
    let click = |h: &mut Harness<'_, App>, name: &str| {
        h.get_by_label(name).click();
        h.run_steps(4);
    };
    click(&mut h, "Edit");
    h.get_by_label_contains("Settings...").click();
    h.run_steps(4);
    click(&mut h, "Shared with eigenkleid");
    let change = |h: &mut Harness<'_, App>, name: &str, text: &str| {
        h.get_by_role_and_label(Role::TextInput, name).focus();
        h.run_steps(2);
        h.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::A);
        h.event(Event::Text(text.into()));
        h.run_steps(2);
        h.key_press(Key::Enter);
        h.run_steps(4);
    };
    change(&mut h, "Workers", "0");
    assert_eq!(h.query_all_by_label_contains("workers must be a whole number").count(), 1);
    save(&mut h, "shared.png");
    change(&mut h, "Workers", "3");
    assert_eq!(h.query_all_by_label_contains("workers must be a whole number").count(), 0);
    change(&mut h, "Prompt", "::");
    click(&mut h, "long");
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text, format!("% mine\nprompt = ::\nstartup = {}\nformat = long\nworkers = 3\n", script.display()));
    click(&mut h, "Close window");
    enter(&mut h, "x = pi");
    assert_eq!(h.query_all_by_label(":: x = pi").count(), 1);
    assert_eq!(h.query_all_by_label_contains("3.141592653589793").count(), 1);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn exit_gives_the_code() {
    let mut h = window();
    h.run_steps(3);
    enter(&mut h, "exit(4)");
    assert_eq!(h.state().exit_code.load(std::sync::atomic::Ordering::Relaxed), 4);
}

#[test]
fn stop_button_ends_a_loop() {
    let mut h = window();
    h.run_steps(3);
    h.state_mut().submit("while true, end");
    std::thread::sleep(Duration::from_millis(100));
    h.run_steps(2);
    assert!(h.state().is_running());
    h.get_by_label("Stop").click();
    wait(&mut h);
    assert!(h.query_all_by_label("Interrupted").count() > 0);
}

#[test]
fn figure_and_variable_tabs() {
    let mut h = window();
    h.run_steps(3);
    h.state_mut().submit(
        "x = linspace(0, 10, 200); y = exp(-x/4).*cos(3*x); A = magic(6); c = {1, 'two'}; \
         subplot(2, 2, 1); plot(x, y, 'r--', x, exp(-x/4), 'k'); title('Decay e^{-t/\\tau}'); xlabel('t'); \
         legend('signal', 'envelope'); grid on; \
         subplot(2, 2, 2); bar([1 2; 3 4; 2 5]); title('Bars'); \
         subplot(2, 2, 3); semilogy(1:20, 2.^(1:20), 'o-'); grid on; title('2^n'); \
         subplot(2, 2, 4); scatter(x, y.^2, 20, 'b'); ylim([0 1.5]); xline(5); ylabel('\\alpha^2');",
    );
    wait(&mut h);
    assert!(h.query_all_by_label_contains("error").count() == 0);
    assert!(h.query_all_by_label("Figure 1").count() > 0);
    save(&mut h, "figure.png");
    assert_eq!(h.query_all_by_label("35").count(), 0);
    let a = h.get_by_label("A").rect().center();
    for _ in 0..2 {
        h.drag_at(a);
        h.step();
        h.drop_at(a);
        h.step();
    }
    h.run_steps(4);
    assert_eq!(h.query_all_by_label("35").count(), 1, "the table must show the cells");
    save(&mut h, "table.png");
    h.state_mut().submit("x = linspace(0, 100, 1e6); figure; plot(x, sin(x) + 0.1*randn(size(x)))");
    wait(&mut h);
    let begin = Instant::now();
    h.run_steps(20);
    println!("step with 10^6 points: {:?}", begin.elapsed() / 20);
    save(&mut h, "million.png");
    h.state_mut()
        .submit("figure; subplot(1, 2, 1); barh([1 2; 5 3]); subplot(1, 2, 2); bar(1:3); set(gca, 'YScale', 'log')");
    wait(&mut h);
    save(&mut h, "bars.png");
    h.state_mut().submit("close all");
    wait(&mut h);
    assert!(h.query_all_by_label("Figure 1").count() == 0);
}

#[test]
fn figure_moves_to_a_window_and_closes() {
    let mut h = window();
    h.run_steps(3);
    h.state_mut().submit("figure('Name', 'Test'); plot(1:3)");
    wait(&mut h);
    h.get_by_label("Figure 1: Test").click_secondary();
    h.run_steps(3);
    h.get_by_label("Open in a window").click();
    h.run_steps(5);
    save(&mut h, "pulled.png");
    assert!(h.query_all_by_label("Figure 1: Test").count() > 0, "the figure must have a window");
    h.state_mut().submit("close all");
    wait(&mut h);
    assert_eq!(h.query_all_by_label("Figure 1: Test").count(), 0);
}

#[test]
fn space_figures() {
    let mut h = window();
    h.run_steps(3);
    h.state_mut().submit(
        "[X, Y] = meshgrid(-3:0.25:3); Z = 3*(1-X).^2.*exp(-X.^2-(Y+1).^2) - 10*(X/5-X.^3-Y.^5).*exp(-X.^2-Y.^2); \
         subplot(2, 2, 1); surf(X, Y, Z); colorbar; title('Surface'); xlabel('x'); ylabel('y'); zlabel('height'); \
         subplot(2, 2, 2); t = 0:0.1:20; plot3(sin(t), cos(t), t, 'r--'); hold on; \
         scatter3(sin(t(1:10:end)), cos(t(1:10:end)), t(1:10:end), 40, t(1:10:end), 'filled'); grid on; \
         legend('path', 'points'); \
         subplot(2, 2, 3); imagesc(Z); title('Image'); \
         subplot(2, 2, 4); [x, y, z] = sphere(40); surf(x, y, z, 'EdgeColor', 'none'); axis equal; camlight; view(40, 20);",
    );
    wait(&mut h);
    assert!(h.query_all_by_label_contains("error").count() == 0);
    save(&mut h, "space.png");
    h.state_mut().submit("figure; surf(X, Y, Z, 'FaceAlpha', 0.6); shading interp; hold on; mesh(X, Y, 0*Z - 10);");
    wait(&mut h);
    let from = eframe::egui::pos2(300.0, 250.0);
    h.drag_at(from);
    h.step();
    h.hover_at(from + eframe::egui::vec2(120.0, 40.0));
    h.step();
    h.drop_at(from + eframe::egui::vec2(120.0, 40.0));
    h.run_steps(3);
    save(&mut h, "turned.png");
    h.state_mut().submit("close all");
    wait(&mut h);
}

#[test]
fn mouse_changes_reach_the_program() {
    let mut h = window();
    h.run_steps(3);
    h.state_mut().submit("surf([1 2; 3 5])");
    wait(&mut h);
    let from = eframe::egui::pos2(300.0, 250.0);
    let drag = |h: &mut Harness<'_, App>| {
        h.drag_at(from);
        h.step();
        h.hover_at(from + eframe::egui::vec2(50.0, 0.0));
        h.step();
        h.drop_at(from + eframe::egui::vec2(50.0, 0.0));
        h.run_steps(30);
    };
    let ask = |h: &mut Harness<'_, App>, code: &str, answer: &str| {
        h.state_mut().submit(code);
        wait(h);
        assert!(h.query_all_by_label_contains(answer).count() > 0, "{code}");
    };
    drag(&mut h);
    ask(&mut h, "v = get(gca, 'View'); turned = sprintf('T%g/%g', v)", "T-57.5/30");
    ask(&mut h, "clf; plot(1:10); xlim([2 6]); a = sprintf('A%g', xlim)", "A2A6");
    drag(&mut h);
    ask(&mut h, "l = xlim; moved = sprintf('M%d%d', l(1) < 1.9, abs(diff(l) - 4) < 1e-9)", "M11");
}

#[test]
fn wheel_zooms_and_fingers_move() {
    use eframe::egui::{Event, Modifiers, MouseWheelSource as Source, MouseWheelUnit, Pos2, TouchPhase, pos2, vec2};
    type Window = Harness<'static, App>;
    let mut h = window();
    h.run_steps(3);
    let turn = |h: &mut Window, at: Pos2, unit, source, phase, step: f32, modifiers: Modifiers| {
        h.hover_at(at);
        h.event(Event::ModifiersChanged(modifiers));
        h.step();
        h.event(Event::MouseWheel { unit, delta: vec2(0.0, step), phase, source, modifiers });
        h.run_steps(40);
        h.event(Event::ModifiersChanged(Modifiers::NONE));
        h.run_steps(2);
    };
    let wheel =
        |h: &mut Window, at, step, m| turn(h, at, MouseWheelUnit::Line, Source::Wheel, TouchPhase::Move, step, m);
    let ask = |h: &mut Window, code: &str, answer: &str| {
        h.state_mut().submit(code);
        wait(h);
        assert!(h.query_all_by_label_contains(answer).count() > 0, "{code}");
    };
    // The texts show the change of the widths: - smaller, + larger, = same.
    let widths = "l = {xlim, ylim}; w = cellfun(@diff, l) ./ [4 8]; c = '-=+'; r = c(2 + (w > 1.001) - (w < 0.999));";
    let start = "xlim([2 6]); ylim([1 9]);";
    let at = pos2(300.0, 250.0);
    let picture = "clf; imagesc(magic(9));";
    for (k, plot) in ["clf; plot(1:10);", picture].into_iter().enumerate() {
        let mut test = |name: &str, at, step, m, answer: &str| {
            ask(&mut h, &format!("{plot} {start} s = ['set{k}' '{name}']"), &format!("set{k}{name}"));
            wheel(&mut h, at, step, m);
            ask(&mut h, &format!("{widths} s = ['got{k}' '{name}' r]"), &format!("got{k}{name}{answer}"));
        };
        test("in", at, 2.0, Modifiers::NONE, "--");
        test("out", at, -2.0, Modifiers::NONE, "++");
        test("x", at, 2.0, Modifiers::SHIFT, "-=");
        test("y", at, 2.0, Modifiers::ALT, "=-");
        test("equal", at, 2.0, Modifiers::NONE, "--");
        ask(&mut h, "ok = sprintf('I%d', l{1}(1) > 2 && l{1}(2) < 6 && l{2}(1) > 1 && l{2}(2) < 9)", "I1");
        // Two fingers move the content without a change of the size.
        ask(&mut h, &format!("{plot} {start} s = ['fingers' '{k}']"), &format!("fingers{k}"));
        turn(&mut h, at, MouseWheelUnit::Point, Source::Trackpad, TouchPhase::Start, 0.0, Modifiers::NONE);
        turn(&mut h, at, MouseWheelUnit::Point, Source::Trackpad, TouchPhase::Move, 30.0, Modifiers::NONE);
        ask(&mut h, &format!("{widths} s = ['two{k}' r sprintf('%d', l{{2}}(1) ~= 1)]"), &format!("two{k}==1"));
    }

    // The numbers of the axes, which are left of and below the box.
    let mut test = |name: &str, x: f64, y: f64, answer: &str| {
        let code = format!("clf; axes('Position', [0.2 0.2 0.6 0.6]); plot(1:10); {start} s = ['set' '{name}']");
        ask(&mut h, &code, &format!("set{name}"));
        let area = h.state().figure_areas()[0];
        let at = area.min + vec2(area.width() * x as f32, area.height() * y as f32);
        wheel(&mut h, at, 2.0, Modifiers::NONE);
        ask(&mut h, &format!("{widths} s = ['got' '{name}' r]"), &format!("got{name}{answer}"));
    };
    test("below", 0.5, 0.86, "-=");
    test("left", 0.15, 0.5, "=-");
    test("far", 0.05, 0.05, "==");

    // A double-click gives the limits of the program back.
    ask(&mut h, &format!("clf; plot(1:10); {start} s = ['set' 'home']"), "sethome");
    wheel(&mut h, at, 3.0, Modifiers::NONE);
    for _ in 0..2 {
        h.drag_at(at);
        h.step();
        h.drop_at(at);
        h.step();
    }
    h.run_steps(30);
    ask(&mut h, &format!("{widths} s = ['home' r sprintf('%g', xlim)]"), "home==26");

    // A wheel callback takes the wheel.
    ask(&mut h, &format!("clf; plot(1:10); {start} n = 0; s = ['set' 'call']"), "setcall");
    ask(&mut h, "set(gcf, 'WindowScrollWheelFcn', @(varargin) assignin('base', 'n', 1)); s = ['is' 'set']", "isset");
    wheel(&mut h, at, 2.0, Modifiers::NONE);
    ask(&mut h, &format!("{widths} s = ['call' r sprintf('%d', n)]"), "call==1");

    // 3-D: the content gets larger, and the limits and the angles stay.
    ask(&mut h, "close all; surf(magic(20)); v = get(gca, 'View'); l = {xlim, ylim}; s = ['set' '3']", "set3");
    let before = h.render().unwrap();
    wheel(&mut h, at, 3.0, Modifiers::NONE);
    save(&mut h, "wheel-3d.png");
    let after = h.render().unwrap();
    let changed = before.pixels().zip(after.pixels()).filter(|(a, b)| a != b).count();
    assert!(changed > 20_000, "{changed}");
    ask(&mut h, "s = sprintf('Z%d', isequal(v, get(gca, 'View')) && isequal(l, {xlim, ylim}))", "Z1");
}

#[test]
fn contours_formulas_and_files() {
    let folder = std::env::temp_dir().join(format!("kreide-export-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut h = window();
    h.run_steps(3);
    let mut run = |code: &str| {
        h.state_mut().submit(code);
        wait(&mut h);
        assert!(h.query_all_by_label_contains("error").count() == 0, "{code}");
        save(&mut h, "contour.png");
    };
    run("[X, Y] = meshgrid(-3:0.1:3); Z = 3*(1-X).^2.*exp(-X.^2-(Y+1).^2) - 10*(X/5-X.^3-Y.^5).*exp(-X.^2-Y.^2); \
         subplot(2, 2, 1); contour(X, Y, Z, 'ShowText', 'on'); title('Lines'); \
         subplot(2, 2, 2); contourf(X, Y, Z); colorbar; title('$\\frac{\\partial \\rho}{\\partial t}$ in bands', 'Interpreter', 'latex'); \
         subplot(2, 2, 3); contour3(X, Y, Z, 12); grid on; zlabel('$z^2$', 'Interpreter', 'latex'); \
         subplot(2, 2, 4); t = 0:0.05:5; plot(t, exp(-t), 'b', t, exp(-t).*cos(9*t), 'r--'); grid on; \
         title('Decay e^{-t/\\tau} of \\it x_{max}'); xlabel('time (\\mu s)'); \
         ylabel('$\\sqrt{\\langle S^2 \\rangle}$', 'Interpreter', 'latex'); text(2, 0.7, '\\color{red}note'); \
         legend({'$e^{-t}$', '$e^{-t}\\cos 9t$'}, 'Interpreter', 'latex'); sgtitle('All \\Delta E');");
    let f = folder.display();
    run(&format!(
        "print('-dpng', '-r192', '{f}/a'); saveas(gcf, '{f}/a.pdf'); exportgraphics(gcf, '{f}/a.svg'); \
         exportgraphics(gca, '{f}/b.jpg', 'Resolution', 96); exportgraphics(gca, '{f}/b.pdf');"
    ));
    let read = |n: &str| std::fs::read(folder.join(n)).unwrap();
    let png = image::load_from_memory(&read("a.png")).unwrap();
    assert_eq!((png.width(), png.height()), (1120, 840));
    let part = image::load_from_memory(&read("b.jpg")).unwrap();
    assert!((150..400).contains(&part.width()), "{}", part.width());
    assert!(read("a.pdf").starts_with(b"%PDF") && read("b.pdf").starts_with(b"%PDF"));
    let svg = String::from_utf8(read("a.svg")).unwrap();
    assert!(svg.matches("data:image/png").count() == 3 && !svg.contains("<text"), "three axes are pictures");
    if let Some(dir) = std::env::var_os("EIGENKREIDE_IMAGES") {
        for n in ["a.png", "a.pdf", "a.svg", "b.jpg", "b.pdf"] {
            std::fs::copy(folder.join(n), std::path::Path::new(&dir).join(n)).unwrap();
        }
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn mcp_controls_the_program() {
    use std::io::{BufRead, BufReader, Write};
    let folder = std::env::temp_dir().join(format!("kreide-mcp-{}", std::process::id()));
    let mut h = window();
    h.state_mut().listen(eigenkreide::Remote::start(&folder.join("eigenkreide"), true, || {}).unwrap());
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_eigenkreide"))
        .arg("mcp")
        .env("EIGENKLEID_PREFDIR", &folder)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = server.stdin.take().unwrap();
    let (sender, answers) = std::sync::mpsc::channel();
    let from = BufReader::new(server.stdout.take().unwrap());
    std::thread::spawn(move || from.lines().map_while(Result::ok).try_for_each(|l| sender.send(l)));
    let mut ask = |tool: &str, arguments: &str| {
        let params = format!(r#"{{"name":"{tool}","arguments":{arguments}}}"#);
        writeln!(to, r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{params}}}"#).unwrap();
        let begin = Instant::now();
        loop {
            h.step();
            if let Ok(a) = answers.recv_timeout(Duration::from_millis(5)) {
                return a;
            }
            assert!(begin.elapsed() < Duration::from_secs(20), "no answer");
        }
    };
    assert!(ask("evaluate", r#"{"code":"x = 6 * 7"}"#).contains("42"));
    assert!(ask("evaluate", r#"{"code":"undefined_name"}"#).contains(r#""isError":true"#));
    assert!(ask("read_variable", r#"{"name":"x"}"#).contains("1×1 double\\n42"));
    assert!(ask("evaluate", r#"{"code":"while true, end","timeout":0.1}"#).contains("still runs"));
    assert!(ask("evaluate", r#"{"code":"1"}"#).contains("Another command runs"));
    ask("interrupt", "{}");
    assert!(ask("wait", "{}").contains("Interrupted") || ask("status", "{}").contains("Ready"));
    assert!(ask("answer", r#"{"line":"1"}"#).contains("No program waits"));
    assert!(ask("evaluate", r#"{"code":"disp('first'), v = input('v? ') + 1"}"#).contains("Its prompt: 'v? '"));
    assert!(ask("status", "{}").contains("Its prompt: 'v? '"));
    assert!(ask("wait", "{}").contains("Its prompt: 'v? '"));
    assert!(ask("answer", r#"{"line":"10"}"#).contains("11"));
    assert!(ask("read_output", "{}").contains("% MCP"));
    drop(to);
    assert!(server.wait().unwrap().success());
    drop(h);
    assert_eq!(std::fs::read_dir(folder.join("eigenkreide")).unwrap().count(), 0, "the socket must be removed");
    std::fs::remove_dir_all(folder).unwrap();
}

fn until(h: &mut Harness<'_, App>, what: &str, good: impl Fn(&Harness<'_, App>) -> bool) {
    let begin = Instant::now();
    while !good(h) {
        assert!(begin.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    h.run_steps(3);
}

#[test]
fn programs_ask_at_the_prompt() {
    use eframe::egui::{Event, Key, Modifiers};
    const WAITS: &str = "Waiting for input in Commands";
    let mut h = window();
    h.run_steps(3);
    let waits = |h: &Harness<'_, App>| h.query_by_label(WAITS).is_some();
    let input = |h: &Harness<'_, App>| h.get_by_label("Command").value().unwrap();
    let count = |h: &Harness<'_, App>, text: &str| h.query_all_by_label(text).count();
    h.state_mut().submit("pause(0.2); a = input('How many? '); b = input('Name: ', 's');");
    h.run_steps(2);
    // This text is for the next command, not for the program.
    h.event(Event::Text("later".into()));
    until(&mut h, "the first question", waits);
    assert_eq!(input(&h), "");
    assert_eq!(count(&h, "How many?"), 1);
    save(&mut h, "input.png");
    h.event(Event::Text("6*7".into()));
    h.step();
    h.key_press(Key::Enter);
    until(&mut h, "the second question", |h| count(h, "Name:") == 1);
    assert_eq!(count(&h, "How many? 6*7"), 1);
    h.event(Event::Text("Ada".into()));
    h.step();
    h.key_press(Key::Enter);
    wait(&mut h);
    assert_eq!(input(&h), "later");
    assert!(!waits(&h));
    // The end of the input, and Stop.
    h.state_mut().submit("input('x')");
    until(&mut h, "the third question", waits);
    h.key_press_modifiers(Modifiers::CTRL, Key::D);
    wait(&mut h);
    assert!(h.query_all_by_label_contains("the input has ended").count() > 0);
    h.state_mut().submit("fprintf('%d %s;', a, b); input('x')");
    until(&mut h, "the last question", waits);
    assert_eq!(count(&h, "42 Ada;"), 1);
    h.event(Event::Text("part".into()));
    h.step();
    h.get_by_label("Stop").click();
    wait(&mut h);
    assert_eq!(input(&h), "later");
    // A hidden pane comes to the front.
    enter(&mut h, "");
    h.state_mut().submit("figure; plot(1:3); input('Seen? ');");
    until(&mut h, "the question after a figure", waits);
    assert_eq!(count(&h, "Seen?"), 1);
    h.key_press(Key::Enter);
    wait(&mut h);
}

#[test]
fn programs_use_the_clipboard() {
    let mut h = window();
    h.run_steps(3);
    let mut clipboard = "from outside".to_owned();
    for (code, result) in [
        ("s = clipboard('paste'), clipboard('copy', 'from inside')", "from outside"),
        ("clipboard('copy', ''); isempty(clipboard('paste'))", "1"),
    ] {
        h.state_mut().submit(code);
        let begin = Instant::now();
        while h.state().is_running() {
            assert!(begin.elapsed() < Duration::from_secs(20), "no answer");
            std::thread::sleep(Duration::from_millis(5));
            frames(&mut h, &mut clipboard, 1);
            // The window system does this before each frame.
            let (ctx, mut input) = (h.ctx.clone(), std::mem::take(h.input_mut()));
            eframe::App::raw_input_hook(h.state_mut(), &ctx, &mut input);
            *h.input_mut() = input;
        }
        h.run_steps(3);
        assert!(h.query_all_by_label_contains(result).count() > 0, "{code}");
        assert_eq!(clipboard, if result == "1" { "" } else { "from inside" });
    }
    assert_eq!(h.get_by_label("Command").value().unwrap(), "", "the text is only for the program");
}

#[test]
fn groups_and_transforms_are_drawn() {
    let mut h = window();
    h.run_steps(3);
    h.state_mut().submit(
        "c = cos(0.5); s = sin(0.5); M = [c -s 0 0; s c 0 0; 0 0 1 0; 0 0 0 1]; figure; \
         subplot(1, 2, 1); hold on; plot([0 4], [0 0], 'k'); g = hggroup('DisplayName', 'group'); \
         t = hgtransform('Parent', g, 'Matrix', M); b = bar([1 2 3]); e = errorbar(1:3, [1 2 3], [0.5 0.5 0.5]); \
         a = area([-1 1 -1]); set([b e a], 'Parent', t); legend show; \
         subplot(1, 2, 2); t = hgtransform; surf(peaks(20), 'Parent', t); \
         line([0 20], [0 20], [9 9], 'Parent', t, 'Color', 'r', 'LineWidth', 3); view(3); set(t, 'Matrix', M);",
    );
    wait(&mut h);
    assert_eq!(h.query_all_by_label_contains("error: ").count(), 0);
    assert_eq!(h.query_all_by_label_contains("not drawn").count(), 0);
    save(&mut h, "groups.png");
}

/// Filled shapes have their exact area in the window, and in each kind of file.
#[test]
fn filled_shapes_have_their_area() {
    let folder = std::env::temp_dir().join(format!("kreide-fill-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut h = window();
    h.run_steps(3);
    let red = |p: &image::RgbaImage| {
        p.pixels().filter(|q| i32::from(q[0]) - i32::from(q[1]) > 100 && q[2] < 120).count() as f64
    };
    let x = "x = linspace(0, 4, 300); y = 1.5 + sin(4*x); ";
    let wave = 6.0 + (1.0 - 16f64.cos()) / 4.0;
    for (name, code, part) in [
        ("fill", "fill([0 4 4 2 0], [0 0 3 1 3], 'r', 'EdgeColor', 'none')".to_owned(), 8.0),
        ("hole", "fill([0 4 4 0 NaN 1 1 3 3], [0 0 3 3 NaN 1 2 2 1], 'r', 'EdgeColor', 'none')".to_owned(), 10.0),
        ("wave", format!("{x}fill([x 4 0], [y 0 0], 'r', 'EdgeColor', 'none')"), wave),
        ("fill3", format!("{x}fill3([x 4 0], [y 0 0], [y 0 0], 'r', 'EdgeColor', 'none'); view(2)"), wave),
        (
            "contourf",
            "[X, Y] = meshgrid(linspace(0, 4, 90), linspace(0, 3, 70)); \
 contourf(X, Y, Y - 1.5 - sin(4*X), [-9 0], 'LineStyle', 'none'); colormap([1 0 0; 1 1 1])"
                .to_owned(),
            wave,
        ),
    ] {
        h.state_mut().submit(&format!(
            "clf; {code}; axis([0 4 0 3]); axis off; \
             set(gca, 'Position', [0.1 0.1 0.8 0.8]);"
        ));
        wait(&mut h);
        save(&mut h, &format!("fill-{name}.png"));
        let pixels = h.render().unwrap();
        let whole = h.state().figure_areas()[0];
        let f = folder.display();
        h.state_mut()
            .submit(&format!("print('-dpng', '-r96', '{f}/a'); saveas(gcf, '{f}/a.svg'); saveas(gcf, '{f}/a.pdf');"));
        wait(&mut h);
        assert_eq!(h.query_all_by_label_contains("error: ").count(), 0, "{name}");
        let file = image::open(folder.join("a.png")).unwrap().to_rgba8();
        let (w, v) = (f64::from(file.width()), f64::from(file.height()));
        let shares = [red(&pixels) / f64::from(whole.area()), red(&file) / (w * v)];
        for s in shares {
            let exact = 0.64 * part / 12.0;
            assert!((s / exact - 1.0).abs() < 0.03, "{name}: {shares:?} and not {exact}");
        }
        if let Some(dir) = std::env::var_os("EIGENKREIDE_IMAGES") {
            for n in ["png", "svg", "pdf"] {
                let to = std::path::Path::new(&dir).join(format!("fill-file-{name}.{n}"));
                std::fs::copy(folder.join(format!("a.{n}")), to).unwrap();
            }
        }
    }
    std::fs::remove_dir_all(folder).unwrap();
}

/// The second area starts at the first one, and the colors are those of the program.
#[test]
fn areas_are_stacked_and_colored() {
    let mut h = window();
    h.run_steps(3);
    let mut shares = |code: &str, name: &str| {
        h.state_mut().submit(&format!("clf; {code}"));
        wait(&mut h);
        assert_eq!(h.query_all_by_label_contains("error: ").count(), 0, "{code}");
        save(&mut h, name);
        let p = h.render().unwrap();
        let count = |c: [u8; 3]| p.pixels().filter(|q| (0..3).all(|k| q[k].abs_diff(c[k]) < 8)).count() as f64;
        [count([255, 0, 0]), count([0, 255, 0]), count([255, 128, 128])]
    };
    let [red, green, _] = shares(
        "a = area(0:2, [1 2 1; 2 1 2]', 'EdgeColor', 'none'); set(a(1), 'FaceColor', 'r'); set(a(2), 'FaceColor', 'g');",
        "area-stacked.png",
    );
    assert!(red > 10000.0 && (red / green - 1.0).abs() < 0.03, "both have the area 3: {red} {green}");
    let [_, _, half] =
        shares("area(0:2, [1 2 1], 'FaceColor', 'r', 'FaceAlpha', 0.5, 'EdgeColor', 'none')", "area-alpha.png");
    assert!(half > 10000.0, "{half}");
    let [red, ..] = shares("b = bar([1 2 3]); set(b, 'FaceColor', 'r')", "bar-color.png");
    assert!(red > 10000.0, "{red}");
    shares(
        "subplot(2, 2, 1); area(0:0.1:6, sin(0:0.1:6)); subplot(2, 2, 2); t = linspace(0, 2*pi, 100)'; \
         area(t, [sin(t).^2, cos(t).^2]); legend('sin^2', 'cos^2'); subplot(2, 2, 3); area(1:4, [1 10 100 50]); \
         set(gca, 'YScale', 'log'); subplot(2, 2, 4); g = hgtransform; area([1 3 2; 1 1 2]', 'Parent', g);",
        "area-four.png",
    );
    let file = std::env::temp_dir().join(format!("kreide-area-{}.svg", std::process::id()));
    shares(&format!("area(0:9, [1:10; 2:11]'); saveas(gcf, '{}')", file.display()), "area-file.png");
    let svg = std::fs::read_to_string(&file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!((svg.matches("evenodd").count(), svg.matches("<polygon").count()), (2, 0), "one outline for each area");
}

/// Moves the mouse with the button down.
fn mouse(h: &mut Harness<'_, App>, from: eframe::egui::Pos2, to: eframe::egui::Pos2, shift: bool) {
    use eframe::egui::{Event, Modifiers, PointerButton};
    let modifiers = if shift { Modifiers::SHIFT } else { Modifiers::NONE };
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers };
    h.event(Event::PointerMoved(from));
    h.step();
    h.event_modifiers(button(from, true), modifiers);
    h.step();
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.step();
    }
    h.event_modifiers(button(to, false), modifiers);
    h.run_steps(2);
}
/// The text that Cmd+C copies.
fn copy(h: &mut Harness<'_, App>) -> String {
    use eframe::egui::{Event, OutputCommand};
    h.event(Event::Copy);
    h.step();
    let found = h.output().platform_output.commands.iter().find_map(|c| match c {
        OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    });
    h.run_steps(40); // the next click is not a double-click
    found.unwrap_or_default()
}

#[test]
fn output_is_selected_with_the_mouse() {
    use eframe::egui::{Event, Key, Rect, Vec2, pos2, vec2};
    std::fs::write(common::folder().join("bad_part.m"), "x = 1;\nerror(sprintf('first part\\nsecond part'));\n")
        .unwrap();
    let mut h = window();
    h.run_steps(3);
    enter(&mut h, "disp('alpha beta'), disp('gamma')");
    enter(&mut h, "bad_part");
    let place = |h: &Harness<'_, App>, text: &str| -> Rect { h.get_all_by_label_contains(text).last().unwrap().rect() };
    let (alpha, gamma) = (place(&h, "alpha beta"), place(&h, "gamma"));
    let gamma_end = h.query_all_by_label("gamma").next().unwrap().rect();
    assert_eq!(gamma, gamma_end);
    let (first, second) = (place(&h, "first part"), place(&h, "second part"));
    let mut faults = Vec::new();
    let mut check = |name: &str, got: String, want: &str| {
        if got != want {
            faults.push(format!("{name}: {got:?}, not {want:?}"));
        }
    };

    let beyond = vec2(300.0, 0.0);
    mouse(&mut h, alpha.right_center() + beyond, gamma.right_center() + beyond, false);
    check("from beyond a line", copy(&mut h), "\ngamma");
    mouse(&mut h, gamma.right_center() + beyond, alpha.left_center(), false);
    check("back from beyond a line", copy(&mut h), "alpha beta\ngamma");
    let below = pos2(alpha.right() + 200.0, h.get_by_label("Command").rect().top() - 12.0);
    assert!(below.y > second.bottom() + 4.0, "there is free space below the last line");
    mouse(&mut h, below, second.left_center(), false);
    let last = "second part (line 2, column 6)";
    check("from below the last line", copy(&mut h), last);

    let start = first.left_center() + Vec2::X;
    mouse(&mut h, start, second.right_center() + beyond, false);
    check("in an error", copy(&mut h), &format!("error: first part\n{last}"));
    mouse(&mut h, second.left_center() + Vec2::X, second.right_center() - vec2(1.0, 0.0), false);
    check("in the line with the place", copy(&mut h), last);
    assert_eq!(h.query_all_by_label("bad_part.m").count(), 1, "a drag opens no file");

    let word = alpha.left_center() + vec2(alpha.width() * 0.8, 0.0);
    mouse(&mut h, word, word, false);
    mouse(&mut h, word, word, false);
    check("double-click", copy(&mut h), "beta");
    for _ in 0..3 {
        mouse(&mut h, word, word, false);
    }
    check("triple-click", copy(&mut h).trim_end().to_owned(), "alpha beta");
    mouse(&mut h, alpha.left_center() + Vec2::X, alpha.left_center() + Vec2::X, false);
    mouse(&mut h, gamma.right_center() + beyond, gamma.right_center() + beyond, true);
    check("Shift+click", copy(&mut h), "alpha beta\ngamma");
    save(&mut h, "selection.png");

    // Lines that are not visible stay selected.
    enter(&mut h, "for k = 1:200, disp(k + 1000), end");
    assert_eq!(h.query_all_by_label("gamma").count(), 0, "the line is not visible");
    let end = place(&h, "1200").right_center();
    mouse(&mut h, end, pos2(end.x - 60.0, 420.0), false);
    let far = copy(&mut h);
    check("above the output", (far.lines().count() > 15 && far.ends_with(" 1199\n   1200")).to_string(), "true");
    enter(&mut h, "clc");
    enter(&mut h, "disp('alpha beta'), disp('gamma'), bad_part");
    let second = place(&h, "second part");

    // Typed text goes to the prompt, and its own selection is copied then.
    h.event(Event::Text("typed".into()));
    h.step();
    h.key_press_modifiers(eframe::egui::Modifiers::SHIFT, Key::ArrowLeft);
    h.run_steps(2);
    check("the prompt after that", copy(&mut h), "d");

    mouse(&mut h, second.center(), second.center(), false);
    h.run_steps(4);
    if h.query_all_by_label("bad_part.m").count() < 2 {
        faults.push("a click does not open the file".into());
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn control_tab_goes_through_the_tabs() {
    use eframe::egui::{Event, Key, Modifiers};
    std::fs::write(common::folder().join("turn_part.m"), "error('here');\n").unwrap();
    let mut h = window();
    h.run_steps(3);
    enter(&mut h, "figure; plot(1:3)");
    enter(&mut h, "turn_part");
    let link = h.get_all_by_label_contains("error: here").last().unwrap().rect().center();
    mouse(&mut h, link, link, false);
    h.run_steps(4);
    assert_eq!(h.state().current_name(), "Editor");
    let ctrl = if h.ctx.os().is_mac() { Modifiers::CTRL } else { Modifiers::CTRL | Modifiers::COMMAND };
    let turn = |h: &mut Harness<'_, App>, m: Modifiers| {
        h.key_press_modifiers(m, Key::Tab);
        h.run_steps(3);
        h.state().current_name()
    };
    let text = h.get_by_label("Editor").value();
    let names: Vec<String> = (0..5).map(|_| turn(&mut h, ctrl)).collect();
    assert_eq!(names, ["Commands", "Workbench", "Files", "Figure", "Editor"]);
    assert_eq!(h.get_by_label("Editor").value(), text, "no Tab in the file");
    assert!(h.get_by_label("Editor").is_focused());
    let names: Vec<String> = (0..5).map(|_| turn(&mut h, ctrl | Modifiers::SHIFT)).collect();
    assert_eq!(names, ["Figure", "Files", "Workbench", "Commands", "Editor"]);
    assert_eq!(turn(&mut h, ctrl), "Commands");
    assert!(h.get_by_label("Command").is_focused());
    h.event(Event::Text("abc".into()));
    h.step();
    assert_eq!((turn(&mut h, ctrl), turn(&mut h, ctrl)), ("Workbench".into(), "Files".into()));
    save(&mut h, "turn-files.png");
    assert!(!h.get_by_label("Command").is_focused());
    turn(&mut h, ctrl | Modifiers::SHIFT);
    assert_eq!(turn(&mut h, ctrl | Modifiers::SHIFT), "Commands");
    assert_eq!(h.get_by_label("Command").value().as_deref(), Some("abc"), "no Tab at the prompt");
    save(&mut h, "turn-commands.png");
}

#[test]
fn ctrl_c_first_copies_and_then_stops() {
    use eframe::egui::{Event, Key, os::OperatingSystem};
    let mut h = window();
    h.ctx.set_os(OperatingSystem::Nix);
    h.run_steps(3);
    enter(&mut h, "disp('alpha beta')");
    h.event(Event::Text("while true, end".into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(5);
    assert!(h.state().is_running());
    let line = h.query_all_by_label("alpha beta").next().unwrap().rect();
    mouse(&mut h, line.right_center(), line.left_center(), false);
    assert_eq!(copy(&mut h), "alpha beta");
    assert!(h.state().is_running(), "the copy does not stop the command");
    h.event(Event::Copy);
    wait(&mut h);
}

#[test]
fn long_lines_wrap() {
    use eframe::egui::{Rect, vec2};
    let mut h = window();
    h.run_steps(3);
    let place =
        |h: &Harness<'_, App>, text: &str| -> Rect { h.query_all_by_label_contains(text).next().unwrap().rect() };
    enter(&mut h, "disp('short'), disp([repmat('word ', 1, 60) 'end']), disp('after')");
    let find = |h: &Harness<'_, App>| {
        let all = h.query_all_by_label_contains("word word");
        all.map(|n| n.rect()).find(|r| r.top() > place(h, "short").bottom()).unwrap()
    };
    let (short, long) = (place(&h, "short"), find(&h));
    let after = h.query_all_by_label("after").next().unwrap().rect();
    assert!(long.width() < 860.0 && long.height() > 2.5 * after.height(), "{long}");
    assert!(after.top() >= long.bottom() && after.top() < long.bottom() + 8.0, "{long} {after}");
    save(&mut h, "wrap.png");

    // From the second row to the last one, without line breaks in the copy.
    let row = after.height();
    let from = long.left_top() + vec2(0.0, row * 1.5);
    mouse(&mut h, from, long.right_bottom() + vec2(-1.0, -row * 0.5), false);
    let part = copy(&mut h);
    assert!(part.starts_with("word word") && part.ends_with("word end") && !part.contains('\n'), "{part}");
    assert!(part.len() < 250 && part.len() > 100, "{}", part.len());
    save(&mut h, "wrap-selection.png");
    assert!(short.top() < long.top());

    // Without wrapping, the line has one row again.
    h.get_by_label("View").click();
    h.run_steps(3);
    h.get_by_label("Wrap Long Lines").click();
    h.run_steps(4);
    let flat = find(&h);
    assert!(flat.width() > 1000.0 && flat.height() < 1.5 * row, "{flat}");
    h.get_by_label("View").click();
    h.run_steps(3);
    h.get_by_label("Wrap Long Lines").click();
    h.run_steps(4);
    assert_eq!(find(&h).height(), long.height());

    // The search and the end of the output count the rows.
    enter(&mut h, "for k = 1:300, fprintf('%d %s\\n', k + 5000, repmat('abcde ', 1, 50)); end, disp('the last one')");
    assert!(h.query_all_by_label("the last one").count() == 1, "the end is visible");
    h.get_by_label("Edit").click();
    h.run_steps(3);
    h.query_all_by_label_contains("Find...").next().unwrap().click();
    h.run_steps(3);
    h.event(eframe::egui::Event::Text("5042 ".into()));
    h.run_steps(5);
    save(&mut h, "wrap-search.png");
    let found = h.query_all_by_label_contains("5042 abcde").next().expect("the match is visible").rect();
    assert!(found.top() > 40.0 && found.bottom() < 780.0, "{found}");
}

/// Not a check: the time to measure all lines again.
#[test]
#[ignore]
fn time_of_wrapping() {
    let mut h = window();
    h.run_steps(3);
    enter(&mut h, "for k = 1:9990, fprintf('%d %s\\n', k, repmat(sprintf('%d ', k), 1, 40)); end");
    h.run_steps(10);
    for width in [1200.0, 1190.0, 1180.0, 1180.0, 1180.0, 1180.0] {
        h.set_size(eframe::egui::vec2(width, 800.0));
        let begin = Instant::now();
        h.step();
        println!("width {width}: {:?}", begin.elapsed());
    }
}

/// Frames of the program with a clipboard, as the window system runs them.
fn frames(h: &mut Harness<'_, App>, clipboard: &mut String, count: usize) {
    use eframe::egui::{Event, OutputCommand, ViewportCommand, ViewportId};
    for _ in 0..count {
        h.step();
        for c in &h.output().platform_output.commands {
            if let OutputCommand::CopyText(t) = c {
                *clipboard = t.clone();
            }
        }
        let asked = h.output().viewport_output.get(&ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default();
        for c in asked {
            match c {
                ViewportCommand::RequestCut => h.input_mut().events.push(Event::Cut),
                ViewportCommand::RequestCopy => h.input_mut().events.push(Event::Copy),
                ViewportCommand::RequestPaste if !clipboard.is_empty() => {
                    h.input_mut().events.push(Event::Paste(clipboard.clone()))
                }
                _ => {}
            }
        }
    }
}
/// The events of a real keyboard: first the key Cmd or Ctrl itself, then the command, then both keys go up.
fn command_key(h: &mut Harness<'_, App>, clipboard: &mut String, command: eframe::egui::Event) {
    use eframe::egui::{Event, Key, Modifiers};
    let mac = h.ctx.os().is_mac();
    let (own, held) = if mac {
        (Key::SuperLeft, Modifiers::MAC_CMD | Modifiers::COMMAND)
    } else {
        (Key::ControlLeft, Modifiers::CTRL | Modifiers::COMMAND)
    };
    let letter = match command {
        Event::Copy => Key::C,
        Event::Cut => Key::X,
        _ => Key::V,
    };
    let key = |key, pressed, modifiers| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers };
    // The key arrives before the change of the modifiers. Each step has one frame, so that no copy is lost.
    let steps = [
        vec![key(own, true, Modifiers::NONE), Event::ModifiersChanged(held)],
        vec![command],
        vec![key(letter, false, held)],
        vec![key(own, false, held), Event::ModifiersChanged(Modifiers::NONE)],
    ];
    for events in steps {
        h.input_mut().events.extend(events);
        frames(h, clipboard, 2);
    }
}

#[test]
fn copy_and_paste_with_real_keys_and_the_menu() {
    use eframe::egui::{Event, Key, Modifiers, os::OperatingSystem};
    let mut faults = Vec::new();
    for (system, wrap) in [(OperatingSystem::Mac, true), (OperatingSystem::Mac, false), (OperatingSystem::Nix, true)] {
        let mut h = window();
        h.ctx.set_os(system);
        h.run_steps(3);
        let clip = &mut String::new();
        let click = |h: &mut Harness<'_, App>, clip: &mut String, item: &str| {
            h.query_all_by_label_contains(item).next().unwrap().click();
            frames(h, clip, 4);
        };
        if !wrap {
            click(&mut h, clip, "View");
            click(&mut h, clip, "Wrap Long Lines");
        }
        enter(&mut h, "disp('alpha beta')");
        let line = h.query_all_by_label("alpha beta").next().unwrap().rect();
        let prompt = |h: &Harness<'_, App>| h.get_by_label("Command").value().unwrap_or_default();
        let mut check = |what: &str, got: &str, want: &str| {
            if got != want {
                faults.push(format!("{system:?}, wrap {wrap}, {what}: {got:?}, not {want:?}"));
            }
        };
        for menu in [false, true] {
            let name = if menu { "menu" } else { "keys" };
            let give = |h: &mut Harness<'_, App>, clip: &mut String, command: Event| {
                let item = match command {
                    Event::Copy => "Copy",
                    Event::Cut => "Cut",
                    _ => "Paste",
                };
                if menu {
                    click(h, clip, "Edit");
                    click(h, clip, item);
                } else {
                    let command = if item == "Paste" { Event::Paste(clip.clone()) } else { command };
                    command_key(h, clip, command);
                }
            };
            clip.clear();
            mouse(&mut h, line.left_center(), line.right_center(), false);
            give(&mut h, clip, Event::Copy);
            check(&format!("{name}: copy of the output"), clip, "alpha beta");
            *clip = "x = 7".into();
            give(&mut h, clip, Event::Paste(String::new()));
            check(&format!("{name}: paste"), &prompt(&h), "x = 7");
            // Shift+click, with the key Shift before it.
            if !menu {
                frames(&mut h, clip, 40);
                mouse(&mut h, line.left_center(), line.left_center(), false);
                h.key_press(Key::ShiftLeft);
                mouse(&mut h, line.right_center(), line.right_center(), true);
                give(&mut h, clip, Event::Copy);
                check("Shift+click", clip, "alpha beta");
            }
            // The prompt has its own selection now.
            h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
            frames(&mut h, clip, 3);
            give(&mut h, clip, Event::Copy);
            check(&format!("{name}: copy of the prompt"), clip, "7");
            give(&mut h, clip, Event::Cut);
            check(&format!("{name}: cut"), &prompt(&h), "x = ");
            give(&mut h, clip, Event::Paste(String::new()));
            check(&format!("{name}: paste after cut"), &prompt(&h), "x = 7");
            // Select a part of the output while the prompt has text.
            mouse(&mut h, line.left_center(), line.center(), false);
            give(&mut h, clip, Event::Copy);
            check(&format!("{name}: a part of the output"), clip, "alpha");
            give(&mut h, clip, Event::Paste(String::new()));
            check(&format!("{name}: paste of it"), &prompt(&h), "x = 7alpha");
            for _ in 0..10 {
                h.key_press(Key::Backspace);
                frames(&mut h, clip, 1);
            }
            check(&format!("{name}: the empty prompt"), &prompt(&h), "");
            frames(&mut h, clip, 40);
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn cursor_shows_who_waits() {
    use eframe::egui::{Color32, Key, Shape, Theme};
    // The colors of the cursor in the prompt during more than one period of the blinking; None is an invisible cursor.
    let look = |h: &mut Harness<'_, App>| {
        let mut seen = Vec::new();
        for _ in 0..90 {
            h.step();
            let prompt = h.get_by_label("Command").rect();
            let line = h.output().shapes.iter().find_map(|s| match &s.shape {
                Shape::LineSegment { points: [a, b], stroke } if a.x == b.x && prompt.expand(2.0).contains(*a) => {
                    Some(stroke.color)
                }
                _ => None,
            });
            if !seen.contains(&line) {
                seen.push(line);
            }
        }
        seen
    };
    for (theme, blue) in
        [(Theme::Dark, Color32::from_rgb(90, 170, 255)), (Theme::Light, Color32::from_rgb(0, 110, 255))]
    {
        let mut h = window();
        h.ctx.set_theme(theme);
        // The harness turns this off.
        h.ctx.all_styles_mut(|s| s.visuals.text_cursor.blink = true);
        h.run_steps(3);
        let usual = Some(theme.default_visuals().text_cursor.stroke.color);
        let blinks = |seen: Vec<Option<Color32>>| seen.len() == 2 && seen.contains(&usual) && seen.contains(&None);
        assert!(blinks(look(&mut h)), "idle, {theme:?}");
        h.state_mut().submit("while true, end");
        h.run_steps(5);
        assert_eq!(look(&mut h), [Some(blue)]);
        assert!(h.query_by_label_contains("Running").is_some());
        // Typed text stays in the prompt, and Enter does nothing now.
        h.get_by_label("Command").type_text("y = 2");
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert_eq!(h.get_by_label("Command").value().unwrap(), "y = 2");
        assert_eq!(look(&mut h), [Some(blue)]);
        save(&mut h, &format!("running-{theme:?}.png"));
        h.get_by_label("Stop").click();
        wait(&mut h);
        assert_eq!(h.get_by_label("Command").value().unwrap(), "y = 2");
        assert!(blinks(look(&mut h)), "after the run, {theme:?}");
        // The program waits for a key.
        h.state_mut().submit("pause");
        for _ in 0..200 {
            h.step();
            if h.query_by_label("Press a key to continue").is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(blinks(look(&mut h)), "pause, {theme:?}");
        h.event(eframe::egui::Event::Text(" ".into()));
        wait(&mut h);
        assert!(h.query_by_label("Ready").is_some());
        assert!(blinks(look(&mut h)), "at the end, {theme:?}");
    }
}

#[test]
fn icon_is_our_own() {
    let icon = eigenkreide::icon();
    assert_eq!((icon.width, icon.rgba.len()), (icon.height, (icon.width * icon.height * 4) as usize));
    // The corners are transparent, and the middle is not.
    let alpha = |x: u32, y: u32| icon.rgba[((y * icon.width + x) * 4 + 3) as usize];
    assert_eq!((alpha(0, 0), alpha(icon.width / 2, icon.height / 2)), (0, 255));
}

#[test]
fn a_built_in_function_opens_no_file() {
    let mut h = window();
    h.run_steps(3);
    enter(&mut h, "knnsearch({}, 'a', 'b')");
    let place = h.get_all_by_label_contains("(line").last().unwrap().rect().left_center();
    save(&mut h, "built-in.png");
    mouse(&mut h, place, place, false);
    h.run_steps(3);
    assert_eq!(h.query_all_by_label_contains("The function knnsearch is built in").count(), 1);
    assert_eq!(h.query_all_by_label("knnsearch.m").count(), 0);
}

#[test]
fn limits_and_ticks_are_drawn() {
    let mut h = window();
    h.run_steps(3);
    h.state_mut().submit(
        "figure; subplot(2, 3, 1); plot([0.13 0.87], [1.2 9.7]); grid on; subplot(2, 3, 2); bar([2.1 3.3 5.2]); \
         xticklabels({'one', 'two', 'three'}); subplot(2, 3, 3); loglog([1 30], [2 700]); grid on; \
         subplot(2, 3, 4); stem([0.3 1.7], [2.1 5.2]); subplot(2, 3, 5); surf(magic(4)); colorbar; \
         subplot(2, 3, 6); yyaxis left; plot([0 1.7], [0 5.61]); yyaxis right; bar([1 2], [30 47]); yticks([0 47]);",
    );
    wait(&mut h);
    assert_eq!(h.query_all_by_label_contains("error: ").count(), 0);
    save(&mut h, "limits.png");
}

#[test]
fn two_sides_and_bars_are_drawn() {
    let mut h = window();
    h.run_steps(3);
    h.state_mut().submit(
        "figure; subplot(2, 2, 1); x = 1:20; yyaxis left; plot(x, x.^2); ylabel('left'); yyaxis right; \
         semilogy(x, exp(x / 3), '--'); ylabel('right'); title('two sides'); \
         subplot(2, 2, 2); bar([1 2 3; 4 -2 1; 2 2 2], 'stacked'); title('stacked'); \
         subplot(2, 2, 3); errorbar(1:4, [2 3 1 4], 0.3 * ones(1, 4), 'both', 'Marker', 'diamond'); title('both'); \
         subplot(2, 2, 4); yyaxis left; bar(1:4, [3 1 2 4], 'hist'); yyaxis right; \
         plot(1:4, [10 30 20 40], 'Marker', 'pentagram'); title('bar and line');",
    );
    wait(&mut h);
    assert_eq!(h.query_all_by_label_contains("error: ").count(), 0);
    save(&mut h, "two-sides.png");
}
