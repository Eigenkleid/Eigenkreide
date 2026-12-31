// SPDX-License-Identifier: MPL-2.0
//! Controls in a figure, with an interpreter that only keeps the events.
mod common;

use eframe::egui::{Event as Input_, Key, Pos2, pos2};
use egui_kittest::{Harness, kittest::Queryable};
use eigenkreide::{App, Settings};
use kreide_engine::*;
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    rc::Rc,
    sync::Arc,
};

#[derive(Clone, Default)]
struct Fake {
    events: Rc<RefCell<VecDeque<Event>>>,
    posts: Rc<RefCell<Vec<(u64, Input)>>>,
    number: Rc<Cell<u64>>,
}
impl Engine for Fake {
    fn eval(&self, _: &str) {}
    fn complete(&self, _: &str) {}
    fn interrupt(&self) {}
    fn interrupt_cleanup(&self) {}
    fn adjust(&self, _: Change) {}
    fn post(&self, target: u64, input: Input) -> u64 {
        self.posts.borrow_mut().push((target, input));
        self.number.set(self.number.get() + 1);
        self.number.get()
    }
    fn is_busy(&self) -> bool {
        false
    }
    fn poll(&self) -> Option<Event> {
        self.events.borrow_mut().pop_front()
    }
    fn close(&mut self) {}
}
impl Fake {
    fn show(&self, items: Vec<Control>, done: u64) {
        let controls = Arc::new(Controls { size: [560.0, 420.0], items, done, ..Default::default() });
        let axes = Axes {
            id: 5,
            labels_inside: false,
            clip: None,
            position: [0.1, 0.5, 0.65, 0.42],
            limits: [Some([0.0, 10.0]), Some([1.0, 100.0])],
            log: [false, true],
            visible: true,
            ..Default::default()
        };
        let figure = Figure {
            id: 1,
            number: 1,
            name: "Controls".into(),
            title: Default::default(),
            size: [560.0, 420.0],
            axes: vec![axes],
            controls,
            menus: vec![],
            contexts: vec![],
            window: false,
            numbered: true,
            background: None,
            cross: false,
            wants: Wants { size: true, ..Default::default() },
        };
        self.events.borrow_mut().push_back(Event::Figures(Arc::new(vec![figure])));
    }
    fn take(&self) -> Vec<(u64, Input)> {
        self.posts.borrow_mut().drain(..).filter(|p| !matches!(p.1, Input::Size(_) | Input::Mouse(_))).collect()
    }
}

fn control(id: u64, kind: Kind, area: [f32; 4], text: &str) -> Control {
    let (text, tip) = (text.to_owned(), String::new());
    let align = if matches!(kind, Kind::Label | Kind::Edit { .. }) { Side::Left } else { Side::Center };
    Control {
        id,
        kind,
        area,
        clip: None,
        text,
        tip,
        enabled: true,
        color: None,
        background: None,
        font_size: 12.0,
        align,
    }
}
fn items() -> Vec<Control> {
    let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let mut off = control(20, Kind::Button, [470.0, 100.0, 70.0, 24.0], "disabled");
    off.enabled = false;
    vec![
        control(10, Kind::Button, [470.0, 40.0, 70.0, 24.0], "save"),
        control(11, Kind::Toggle(false), [470.0, 70.0, 70.0, 24.0], "wrap"),
        off,
        control(12, Kind::Label, [30.0, 235.0, 100.0, 16.0], "frequency, Hz"),
        control(13, Kind::Edit { lines: false, editable: true, follow: false }, [30.0, 255.0, 100.0, 24.0], "0"),
        control(
            14,
            Kind::Slider { value: 0.0, range: [-50.0, 50.0], step: [0.01, 0.1] },
            [150.0, 255.0, 380.0, 24.0],
            "",
        ),
        control(15, Kind::Panel(true), [30.0, 290.0, 220.0, 110.0], "Options"),
        control(16, Kind::Check(true), [40.0, 310.0, 90.0, 22.0], "check"),
        control(17, Kind::Radio(false), [40.0, 340.0, 90.0, 22.0], "radio"),
        control(
            18,
            Kind::Popup { items: names(&["red", "green"]), selected: Some(0) },
            [140.0, 310.0, 100.0, 22.0],
            "",
        ),
        control(
            19,
            Kind::List { items: names(&["one", "two", "three"]), selected: vec![0], many: true },
            [270.0, 295.0, 120.0, 100.0],
            "",
        ),
        control(
            21,
            Kind::Edit { lines: true, editable: true, follow: false },
            [410.0, 295.0, 130.0, 100.0],
            "line 1\nline 2",
        ),
    ]
}

fn window(fake: &Fake) -> Harness<'static, App> {
    let gpu = common::gpu();
    let app = App::new(
        Box::new(fake.clone()),
        Default::default(),
        Some(gpu.clone()),
        Settings::load(&Default::default(), None),
    );
    Harness::builder()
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
        )
}
fn click(h: &mut Harness<'_, App>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}
fn click_at(h: &mut Harness<'_, App>, p: Pos2) {
    h.drag_at(p);
    h.step();
    h.drop_at(p);
    h.run_steps(3);
}

#[test]
fn controls_send_events_and_keep_values() {
    let fake = Fake::default();
    let mut h = window(&fake);
    fake.show(items(), 0);
    h.run_steps(5);
    if let Some(dir) = std::env::var_os("EIGENKREIDE_IMAGES") {
        h.render().unwrap().save(std::path::Path::new(&dir).join("controls.png")).unwrap();
    }
    assert!(fake.posts.borrow().iter().any(|p| matches!(p, (1, Input::Size([w, h])) if *w > 500.0 && *h > 300.0)));
    fake.take();

    click(&mut h, "save");
    click(&mut h, "disabled");
    click(&mut h, "wrap");
    click(&mut h, "wrap");
    let switched = [(10, Input::Press), (11, Input::Switch(true)), (11, Input::Switch(false))];
    assert_eq!(fake.take(), switched, "the second click must know the first one before the interpreter does it");
    click(&mut h, "check");
    click(&mut h, "radio");
    assert_eq!(fake.take(), [(16, Input::Switch(false)), (17, Input::Switch(true))]);

    click(&mut h, "two");
    assert_eq!(fake.take(), [(19, Input::Select(vec![1]))]);
    h.get_by_role(eframe::egui::accesskit::Role::ComboBox).click();
    h.run_steps(3);
    click(&mut h, "green");
    assert_eq!(fake.take(), [(18, Input::Select(vec![1]))]);

    click(&mut h, "More");
    click(&mut h, "More");
    let values: Vec<_> = fake.take().into_iter().map(|p| p.1).collect();
    assert_eq!(values, [Input::Slide { value: 1.0, end: true }, Input::Slide { value: 2.0, end: true }]);
    let track = h.get_by_role(eframe::egui::accesskit::Role::Slider).rect();
    h.drag_at(track.center() + eframe::egui::vec2(6.0, 0.0));
    h.step();
    h.hover_at(track.center() + eframe::egui::vec2(60.0, 0.0));
    h.run_steps(2);
    h.hover_at(track.center() + eframe::egui::vec2(120.0, 0.0));
    h.run_steps(2);
    h.drop_at(track.center() + eframe::egui::vec2(120.0, 0.0));
    h.run_steps(3);
    let slides = fake.take();
    let ends = slides.iter().filter(|p| matches!(p.1, Input::Slide { end: true, .. })).count();
    let Some((14, Input::Slide { value, end: true })) = slides.last() else { panic!("{slides:?}") };
    assert!(ends == 1 && slides.len() >= 2 && (10.0..50.0).contains(value), "{slides:?}");
}

#[test]
fn a_field_takes_the_keyboard_from_the_prompt() {
    let fake = Fake::default();
    let mut h = window(&fake);
    fake.show(items(), 0);
    h.run_steps(5);
    fake.take();
    let figure = h.get_by_label("save").rect();
    // The field is left of the slider arrow.
    let less = h.get_by_label("Less").rect().center();
    click_at(&mut h, pos2(less.x - (figure.width() + 20.0), less.y));
    h.key_press_modifiers(eframe::egui::Modifiers::COMMAND, Key::A);
    h.event(Input_::Text("42".into()));
    h.run_steps(2);
    assert!(fake.take().is_empty(), "no event while the user types");
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert_eq!(fake.take(), [(13, Input::Text("42".into()))]);
    // The program changes the text; the field must show it after the event is done.
    let mut new = items();
    new[4].text = "43.5".into();
    fake.show(new, fake.number.get());
    h.run_steps(3);
    assert!(h.query_all_by_value("43.5").count() > 0);
}
