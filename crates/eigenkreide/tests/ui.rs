// SPDX-License-Identifier: MPL-2.0
//! Controls, points and dialogs of programs that run in Eigenkleid.
mod common;

use eframe::egui::{Event, Key, Modifiers, Pos2, Rect, accesskit::Role, pos2, vec2};
use egui_kittest::{Harness, kittest::Queryable};
use eigenkreide::{App, Settings};
use kreide_engine::{Eigenkleid, Input};
use std::time::{Duration, Instant};

fn window() -> Harness<'static, App> {
    let gpu = common::gpu();
    let engine = Eigenkleid::start(&common::folder(), || {});
    let app =
        App::new(Box::new(engine), Default::default(), Some(gpu.clone()), Settings::load(&Default::default(), None));
    let mut h = Harness::builder()
        .with_size([1200.0, 800.0])
        .with_step_dt(1.0 / 60.0)
        .with_context_setup(|ctx| drop(Settings::load(ctx, None)))
        .with_accessibility_check(false)
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(gpu))
        .build_ui_state(
            |ui, app: &mut App| {
                app.work(ui.ctx());
                app.show(ui);
            },
            app,
        );
    h.run_steps(3);
    h
}
type Window = Harness<'static, App>;

fn until(h: &mut Window, what: &str, ready: impl Fn(&Window) -> bool) {
    let begin = Instant::now();
    while !ready(h) {
        if begin.elapsed() > Duration::from_secs(15) {
            save(h, "failed.png");
            panic!("{what}");
        }
        std::thread::sleep(Duration::from_millis(3));
        h.step();
    }
    h.run_steps(3);
}
fn shows(h: &Window, text: &str) -> bool {
    h.query_all_by_label_contains(text).count() > 0
}
fn exact(h: &Window, text: &str) -> bool {
    h.query_all_by_label(text).count() > 0
}
fn done(h: &mut Window) {
    until(h, "the command must end", |h| !h.state().is_running());
}
fn run(h: &mut Window, code: &str) {
    h.state_mut().submit(code);
    done(h);
    until(h, "the layout must be final", |h| h.state().is_settled());
    assert!(!shows(h, "rror"), "{code}");
}
fn click(h: &mut Window, name: &str) {
    until(h, name, |h| h.state().is_settled() && h.query_all_by_label(name).count() > 0);
    let at = h.query_all_by_label(name).last().unwrap().rect().center();
    click_at(h, at);
}
fn click_at(h: &mut Window, p: Pos2) {
    h.drag_at(p);
    h.step();
    h.drop_at(p);
    h.run_steps(3);
}
fn save(h: &mut Window, name: &str) {
    if let Some(dir) = std::env::var_os("EIGENKREIDE_IMAGES") {
        h.render().unwrap().save(std::path::Path::new(&dir).join(name)).unwrap();
    }
}
/// The value of an expression, as the command window shows it.
fn value(h: &mut Window, expression: &str, expected: &str) {
    let begin = Instant::now();
    loop {
        run(h, "clc");
        run(h, &format!("disp(['<' {expression} '>'])"));
        if shows(h, &format!("<{expected}>")) {
            return;
        }
        // The callbacks of the last inputs can still be on their way.
        let line = h.query_all_by_label_contains("<").map(|n| format!("{n:?}")).next_back();
        assert!(begin.elapsed() < Duration::from_secs(5), "{expression} must be {expected}, not {line:?}");
    }
}
fn field(h: &Window, text: &str) -> Rect {
    h.query_all_by_value(text).next().unwrap().rect()
}

const PLOT: &str = "function y = shape(x)
  k = 1; y = x; f = figure('Name', 'Shape'); ax = axes('Parent', f, 'Position', [0.1 0.4 0.7 0.5]); h = plot(ax, x);
  p = {'Parent', f, 'Units', 'normalized', 'Position'};
  uicontrol(p{:}, [0.84 0.8 0.12 0.08], 'Style', 'pushbutton', 'String', 'ten', 'Callback', {@factor, 10});
  uicontrol(p{:}, [0.84 0.6 0.12 0.08], 'Style', 'togglebutton', 'String', 'flip', 'Callback', @turn);
  uicontrol(p{:}, [0.1 0.2 0.2 0.06], 'Style', 'text', 'String', 'factor', 'HorizontalAlignment', 'left');
  field = uicontrol(p{:}, [0.1 0.1 0.14 0.08], 'Style', 'edit', 'String', '1', 'Callback', @typed);
  bar = uicontrol(p{:}, [0.3 0.1 0.5 0.08], 'Style', 'slider', 'Min', 0, 'Max', 20, 'Value', 1, 'Callback', @moved);
  uicontrol(p{:}, [0.84 0.1 0.12 0.08], 'Style', 'pushbutton', 'String', 'save', 'Callback', @(s, e) uiresume(f));
  uiwait(f); if ishandle(f), delete(f); end
  function factor(~, ~, v), k = v; update(); end
  function turn(s, ~), k = -k; update(); end
  function typed(s, ~), v = str2double(get(s, 'String')); if isfinite(v), k = v; end, update(); end
  function moved(s, ~), k = get(s, 'Value'); update(); end
  function update()
    y = k * x; set(h, 'YData', y); set(field, 'String', num2str(k)); set(bar, 'Value', k);
  end
end";

#[test]
fn figure_with_controls_waits_for_the_user() {
    let mut h = window();
    run(&mut h, PLOT);
    h.state_mut().submit("y = shape([1 2]);");
    click(&mut h, "ten");
    until(&mut h, "the field must follow the button", |h| h.query_all_by_value("10").count() > 0);
    save(&mut h, "controls-real.png");
    click(&mut h, "More");
    until(&mut h, "one small step is 0.2", |h| h.query_all_by_value("10.2").count() > 0);
    let at = field(&h, "10.2").center();
    click_at(&mut h, at);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("2.5".into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
    click(&mut h, "flip");
    until(&mut h, "the button must change the field", |h| h.query_all_by_value("-2.5").count() > 0);
    click(&mut h, "save");
    done(&mut h);
    value(&mut h, "mat2str(y)", "[-2.5 -5]");
    assert!(!shows(&h, "Shape"), "the figure is deleted");
}

#[test]
fn slices_of_spinach() {
    let Some(dir) = std::env::var_os("SPINACH") else { return };
    let mut h = window();
    run(&mut h, &format!("addpath(genpath('{0}/kernel')); addpath(genpath('{0}/interfaces'));", dir.display()));
    run(
        &mut h,
        "s.comp.isotopes = {'1H'}; s.sys.output = 'hush'; s.sys.disable = {}; s.inter.magnet = 14.1; \
         p.spins = {'1H'}; p.offset = 0; p.sweep = 4000; p.zerofill = 64; p.axis_units = 'ppm'; \
         [a, b] = meshgrid(linspace(-3, 3, 64)); z = exp(-(a - 1).^2 * 4 - b.^2 * 4);",
    );
    h.state_mut().submit("slice_2d(s, z, p, 10, [0.05 0.9 0.05 0.9], 2, 64, 6, 'positive')");
    until(&mut h, "slice_2d must wait for a point", |h| exact(h, "Click a point, or press Enter to end"));
    save(&mut h, "slice_2d-start.png");
    // The spectrum is in the left third of the figure.
    click_at(&mut h, pos2(180.0, 270.0));
    std::thread::sleep(Duration::from_millis(1500));
    h.run_steps(20);
    save(&mut h, "slice_2d.png");
    assert!(h.state().is_running() && !shows(&h, "rror"));
    click(&mut h, "Stop");
    done(&mut h);
}

#[test]
fn programs_set_the_size_of_windows() {
    let mut h = window();
    run(&mut h, "w = waitbar(0.4, 'Working', 'Position', [9 9 374 123]);");
    h.run_steps(20);
    save(&mut h, "waitbar.png");
    let picture = h.render().unwrap();
    let blue = picture.pixels().filter(|p| p[2] > 190 && p[0] < 60 && (90..140).contains(&p[1])).count();
    assert!(blue > 1000, "the bar must be visible, {blue}");
    // The windows of this test cannot follow the program, but their old size must not come back at once.
    let code = "close(w); f = uifigure('Position', [9 9 420 320]); uibutton(f); drawnow; pause(0.03); \
                f.Position(3:4) = [600 400]; pause(0.05); p = f.Position(3:4);";
    run(&mut h, code);
    value(&mut h, "num2str(p)", "600  400");
}

/// The program of Spinach itself, when SPINACH is its folder.
#[test]
fn pulse_demod_of_spinach() {
    let Some(dir) = std::env::var_os("SPINACH") else { return };
    let mut h = window();
    run(&mut h, &format!("addpath(genpath('{}/kernel'))", dir.display()));
    h.state_mut().submit("t = linspace(0, 1e-3, 500); p = pulse_demod(t, cos(2*pi*5000*t), sin(2*pi*5000*t));");
    click(&mut h, "kHz");
    h.run_steps(20);
    click(&mut h, "frequency");
    let at = field(&h, "0").center();
    click_at(&mut h, at);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("-5000".into()));
    h.step();
    h.key_press(Key::Enter);
    until(&mut h, "the title must follow", |h| h.query_all_by_value("-5000").count() > 0);
    std::thread::sleep(Duration::from_millis(500));
    h.run_steps(10);
    save(&mut h, "pulse_demod.png");
    click(&mut h, "save");
    done(&mut h);
    value(&mut h, "num2str(max(abs(p - 1)) < 1e-9)", "1");
}

#[test]
fn points_come_from_clicks_and_keys() {
    let mut h = window();
    run(&mut h, "semilogy([0 10], [1 100]); xlim([0 10]); ylim([1 100]);");
    h.state_mut().submit("[x, y, b] = ginput(3);");
    until(&mut h, "the note must be there", |h| shows(h, "Click a point, or pr"));
    save(&mut h, "ginput.png");
    let (a, b) = (pos2(200.0, 200.0), pos2(500.0, 120.0));
    click_at(&mut h, a);
    click_at(&mut h, b);
    h.event(Event::Text("q".into()));
    done(&mut h);
    value(&mut h, "mat2str(b)", "[1;1;113]");
    value(&mut h, "num2str(x(1) > 0 && x(2) < 10 && x(2) > x(1) && y(2) > y(1) && y(1) > 1 && y(2) < 100)", "1");
    run(&mut h, "u = x; v = y; clf; imagesc([0 10], [0 10], magic(11));");
    h.state_mut().submit("[x, y] = ginput;");
    until(&mut h, "the note must be there", |h| shows(h, "Click a point, or pr"));
    click_at(&mut h, a);
    h.key_press(Key::Enter);
    done(&mut h);
    // The axis of an image points down, so that a high place has a small y.
    value(&mut h, "num2str(numel(x) == 1 && x > 0 && x < 5 && y > 0 && y < 6)", "1");
}

#[test]
fn window_with_a_grid() {
    let mut h = window();
    run(
        &mut h,
        "n = 0; f = uifigure('Name', 'Grid', 'Position', [50 50 420 320]); \
         g = uigridlayout(f, [3 2]); g.RowHeight = {30, '1x', 40}; \
         b = uibutton(g, 'Text', 'push', 'ButtonPushedFcn', @(s, e) assignin('base', 'n', evalin('base', 'n') + 1)); \
         e = uieditfield(g, 'Value', 'abc'); \
         a = uiaxes(g); a.Layout.Column = [1 2]; plot(a, 1:5); \
         s = uislider(g, 'Limits', [0 10], 'Value', 5); d = uidropdown(g, 'Items', {'red', 'green'});",
    );
    h.run_steps(5);
    save(&mut h, "uifigure.png");
    click(&mut h, "push");
    click(&mut h, "push");
    let at = field(&h, "abc").center();
    click_at(&mut h, at);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("xyz".into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
    let combo = h.get_by_role(Role::ComboBox).rect().center();
    click_at(&mut h, combo);
    click(&mut h, "green");
    value(&mut h, "sprintf('%d %s %s', n, e.Value, d.Value)", "2 xyz green");
}

#[test]
fn dialogs_give_answers() {
    let mut h = window();
    h.state_mut().answer_files = Some(|a| {
        assert_eq!((a.filters[0].0.as_str(), a.title.as_str()), ("*.mat", "Data"));
        Input::Reply { texts: vec!["/tmp/x/data.mat".into()], indices: vec![0] }
    });
    h.state_mut().submit("q = questdlg('Continue?', 'Ask', 'Yes', 'No', 'No');");
    until(&mut h, "question", |h| exact(h, "Continue?"));
    save(&mut h, "question.png");
    click(&mut h, "Yes");
    done(&mut h);
    value(&mut h, "q", "Yes");
    h.state_mut().submit("c = inputdlg({'First', 'Second'}, 'Values', 1, {'1', '2'});");
    until(&mut h, "fields", |h| exact(h, "Second"));
    save(&mut h, "input.png");
    h.event(Event::Text("0".into()));
    h.step();
    click(&mut h, "OK");
    done(&mut h);
    value(&mut h, "[c{:}]", "102");
    h.state_mut().submit("k = listdlg('ListString', {'one', 'two', 'three'}, 'SelectionMode', 'single');");
    click(&mut h, "three");
    click(&mut h, "OK");
    done(&mut h);
    value(&mut h, "num2str(k)", "3");
    run(&mut h, "[n, p, i] = uigetfile({'*.mat', 'Files'}, 'Data');");
    value(&mut h, "sprintf('%s %s %d', n, p, i)", "data.mat /tmp/x/ 1");
    h.state_mut().submit("q = questdlg('Again?', 'Ask', 'Yes', 'No', 'No');");
    until(&mut h, "question", |h| exact(h, "Again?"));
    click(&mut h, "Stop");
    done(&mut h);
    until(&mut h, "Stop must close the dialog", |h| !exact(h, "Again?"));
    run(&mut h, "m = msgbox('Note this', 'Info');");
    until(&mut h, "message", |h| exact(h, "Note this"));
    click(&mut h, "OK");
    until(&mut h, "the message must go", |h| !exact(h, "Note this"));
    value(&mut h, "num2str(ishandle(m))", "0");
}

#[test]
fn menus_and_close_requests() {
    let mut h = window();
    run(
        &mut h,
        "f = figure('Name', 'M'); r = ''; m = uimenu(f, 'Text', '&Tools'); uimenu(m, 'Text', 'Fit', 'MenuSelectedFcn', 'r = [r ''f''];'); \
         c = uicontextmenu(f); uimenu(c, 'Text', 'Copy it', 'Callback', 'r = [r ''c''];'); set(f, 'UIContextMenu', c); \
         set(f, 'CloseRequestFcn', 'r = [r ''x'']; if numel(r) > 3, delete(f); end');",
    );
    click(&mut h, "Tools");
    save(&mut h, "menu.png");
    click(&mut h, "Fit");
    h.event(Event::PointerMoved(pos2(300.0, 300.0)));
    for pressed in [true, false] {
        let (button, modifiers) = (eframe::egui::PointerButton::Secondary, Modifiers::NONE);
        h.event(Event::PointerButton { pos: pos2(300.0, 300.0), button, pressed, modifiers });
        h.step();
    }
    h.run_steps(3);
    click(&mut h, "Copy it");
    // The first request does not close the figure.
    let tab = h.query_all_by_label("Figure 1: M").next().unwrap().rect();
    let close = tab.right_center() + vec2(-12.0, 0.0);
    click_at(&mut h, close);
    value(&mut h, "r", "fcx");
    assert!(shows(&h, "Figure 1: M"));
    click_at(&mut h, close);
    until(&mut h, "the second request deletes it", |h| !shows(h, "Figure 1: M"));
}

#[test]
fn stop_ends_a_callback() {
    let mut h = window();
    run(&mut h, "uicontrol('String', 'loop', 'Position', [20 20 80 30], 'Callback', 'while true, end');");
    click(&mut h, "loop");
    until(&mut h, "the callback must be shown", |h| shows(h, "Running"));
    click(&mut h, "Stop");
    until(&mut h, "Stop must end it", |h| shows(h, "Interrupted") && shows(h, "Ready"));
    value(&mut h, "num2str(6 * 7)", "42");
}

#[test]
fn second_stop_ends_a_cleanup_task() {
    let mut h = window();
    run(&mut h, "function tidy(), disp(['part' '1']); pause(30); disp(['part' '2']); end");
    run(&mut h, "function loops(), c = onCleanup(@() tidy()); while true, end, end");
    run(&mut h, "uicontrol('String', 'loop', 'Position', [20 20 80 30], 'Callback', 'loops()');");
    click(&mut h, "loop");
    until(&mut h, "the callback must be shown", |h| shows(h, "Running"));
    click(&mut h, "Stop");
    until(&mut h, "the task must run", |h| shows(h, "part1"));
    click(&mut h, "Stop");
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_millis(900) {
        h.run_steps(2);
    }
    assert!(shows(&h, "Running"), "a double-click is one request");
    click(&mut h, "Stop");
    until(&mut h, "Stop must end the task", |h| shows(h, "Interrupted") && shows(h, "Ready"));
    assert!(!shows(&h, "part2"));
}

#[test]
fn tables_tabs_and_trees() {
    let mut h = window();
    run(
        &mut h,
        "f = uifigure('Position', [50 50 520 420]); tg = uitabgroup(f, 'Position', [10 10 480 350]); \
         p = uitab(tg, 'Title', 'Data'); q = uitab(tg, 'Title', 'More parts'); \
         t = uitable(p, 'Data', {1.5, 'one', true; 2, 'two', false}, 'ColumnName', {'Size', 'Label', 'Use'}, \
             'ColumnEditable', true, 'Position', [10 150 440 160]); \
         r = uitree(p, 'Position', [10 10 200 130]); a = uitreenode(r, 'Text', 'root'); b = uitreenode(a, 'Text', 'leaf'); \
         s = uispinner(p, 'Position', [230 10 100 24], 'Value', 3, 'Step', 2, 'Limits', [0 10]); \
         l = uilistbox(q, 'Items', {'red', 'green', 'blue'}, 'Position', [10 200 120 100]); \
         bg = uibuttongroup(q, 'Position', [150 200 160 100]); r1 = uiradiobutton(bg, 'Text', 'first', 'Position', [10 60 90 20]); \
         r2 = uiradiobutton(bg, 'Text', 'second', 'Position', [10 30 90 20]);",
    );
    h.run_steps(5);
    save(&mut h, "table.png");
    let cell = h.get_by_label("two").rect().center();
    h.drag_at(cell);
    h.drop_at(cell);
    h.step();
    h.drag_at(cell);
    h.drop_at(cell);
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    h.event(Event::Text("deux".into()));
    h.step();
    h.key_press(Key::Enter);
    h.run_steps(3);
    until(&mut h, "the cell must change", |h| exact(h, "deux"));
    let boxes: Vec<_> = h.get_all_by_role(Role::CheckBox).map(|n| n.rect().center()).collect();
    click_at(&mut h, boxes[1]);
    click(&mut h, "Open root");
    click(&mut h, "leaf");
    let more = h.query_all_by_label("More").next().unwrap().rect().center();
    click_at(&mut h, more);
    until(&mut h, "the number must follow", |h| h.query_all_by_value("5").count() > 0);
    click(&mut h, "More parts");
    click(&mut h, "blue");
    click(&mut h, "second");
    save(&mut h, "tabs.png");
    value(
        &mut h,
        "sprintf('%s %d %g %s %d', t.Data{2, 2}, t.Data{2, 3}, s.Value, l.Value, r2.Value)",
        "deux 1 5 blue 1",
    );
    value(&mut h, "[r.SelectedNodes.Text '/' tg.SelectedTab.Title]", "leaf/More parts");
}

#[test]
fn a_panel_scrolls_its_content() {
    let mut h = window();
    run(
        &mut h,
        "f = uifigure('Position', [50 50 420 320]); p = uipanel(f, 'Position', [10 10 300 200], 'Scrollable', 'on'); \
         uibutton(p, 'Text', 'low', 'Position', [10 10 80 22]); uibutton(p, 'Text', 'high', 'Position', [10 500 80 22]);",
    );
    h.run_steps(5);
    save(&mut h, "scroll.png");
    let bar = h.get_by_label("Scroll down").rect();
    h.drag_at(bar.center_bottom() - vec2(0.0, 10.0));
    h.step();
    h.event(Event::PointerMoved(bar.center_top()));
    h.step();
    h.drop_at(bar.center_top());
    until(&mut h, "the button must be in the panel", |h| {
        bar.y_range().contains(h.get_by_label("high").rect().center().y)
    });
    save(&mut h, "scrolled.png");
}

#[test]
fn keys_lines_and_shortcuts() {
    let mut h = window();
    h.state_mut().submit("pause; disp(40 + 2); pause; k = 2;");
    until(&mut h, "the pause must be shown", |h| exact(h, "Press a key to continue"));
    h.event(Event::Text("x".into()));
    until(&mut h, "the second pause", |h| shows(h, "42") && exact(h, "Press a key to continue"));
    h.key_press(Key::Enter);
    done(&mut h);
    value(&mut h, "num2str(k)", "2");
    run(
        &mut h,
        "n = ''; f = figure; m = uimenu(f, 'Text', 'Do'); uimenu(m, 'Text', 'It', 'Accelerator', 'T', 'Callback', 'n = [n ''m''];'); \
         plot([0 1], [0.5 0.5], 'ButtonDownFcn', 'n = [n ''l''];'); axis([0 1 0 1]); axis off; set(gca, 'Position', [0 0 1 1]);",
    );
    h.run_steps(5);
    save(&mut h, "shortcut.png");
    let line = pos2(434.0, 292.0);
    click_at(&mut h, line);
    let ctrl = Modifiers { ctrl: true, ..Modifiers::NONE };
    h.key_press_modifiers(ctrl, Key::T);
    value(&mut h, "n", "lm");
}
