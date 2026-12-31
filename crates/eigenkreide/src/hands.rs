// SPDX-License-Identifier: MPL-2.0
//! What the user does in a figure with the mouse, the keyboard and the menus.

use crate::{State, controls, plot, wheel::Wheel};
use eframe::egui::{self, CursorIcon, Event, EventFilter, Key, MouseWheelUnit, PointerButton, Pos2, Rect, Ui, vec2};
use kreide_engine::{Change, Figure, Input, KeyPress, Kind, Menu, Modifiers, Mouse, Touch};
use std::time::Duration;

pub const MENU_HEIGHT: f32 = 24.0;
/// The most seconds between the clicks of a double click.
const TWICE: f64 = 0.4;
/// A window can have temporary sizes for this time after the program gave it a size.
const SETTLE: Duration = Duration::from_millis(200);

/// What the user did in a figure during a frame.
#[derive(Default)]
pub struct Hands {
    pub changes: Vec<Change>,
    pub inputs: Vec<(u64, Input)>,
    /// The mouse belongs to the program, and does not move the axes.
    pub picking: bool,
    /// The place of the pointer, when it is in the figure.
    pub at: Option<Pos2>,
    pub wheel: Wheel,
    /// The axes under the pointer, and the point in their units.
    pub hit: Option<(usize, Option<[f64; 2]>)>,
}

/// The state of the mouse and of an open context menu.
#[derive(Default)]
pub struct Grip {
    /// The figure where the button went down.
    held: Option<usize>,
    /// The figure that was clicked last, and keeps the keyboard until a click at a different place.
    typing: Option<usize>,
    last: Option<(f64, Pos2)>,
    popup: Option<(usize, u64, Pos2)>,
}

impl Grip {
    /// The figure that takes the keyboard when it waits for keys.
    pub fn type_in(&mut self, figure: Option<usize>) {
        self.typing = figure;
    }
}

fn held(m: egui::Modifiers) -> Modifiers {
    [m.shift, m.ctrl, m.alt, m.mac_cmd]
}

impl State {
    pub fn figure(&mut self, ui: &mut Ui, f: &Figure) {
        let mut area = ui.max_rect();
        self.areas.insert(f.id, area);
        let mut hands = Hands { picking: f.cross || f.wants.buttons, ..Default::default() };
        if !f.menus.is_empty() {
            let bar = Rect::from_min_size(area.min, vec2(area.width(), MENU_HEIGHT));
            area.min.y = bar.max.y;
            ui.painter().rect_filled(bar, 0.0, ui.visuals().panel_fill);
            let place = egui::UiBuilder::new().max_rect(bar).id_salt(("menus", f.id));
            let chosen = ui.scope_builder(place, |ui| egui::MenuBar::new().ui(ui, |ui| items(ui, &f.menus)).inner);
            hands.inputs.extend(chosen.inner.map(|id| (id, Input::Press)));
        }
        let place = egui::UiBuilder::new().max_rect(area).id_salt(("figure", f.id));
        let ui = &mut ui.new_child(place);
        ui.set_clip_rect(ui.clip_rect().intersect(area));
        let keys = egui::Id::unique(("figure keys", f.id));
        ui.interact(area, keys, egui::Sense::click());
        let pointer = ui.input(|i| i.pointer.latest_pos());
        hands.at = pointer.filter(|p| area.contains(*p) && ui.rect_contains_pointer(area));

        plot::prepare(ui, f);
        let all = &f.controls;
        // Lists, tables and trees scroll their own content.
        let own = |p: &Pos2| {
            let at = |c: &&kreide_engine::Control| controls::part_of(area, all, c.area).contains(*p);
            let rolls = |c: &kreide_engine::Control| {
                matches!(
                    c.kind,
                    Kind::List { .. } | Kind::Table(_) | Kind::Tree { .. } | Kind::Edit { lines: true, .. }
                )
            };
            all.items.iter().filter(at).any(rolls)
        };
        let wheel = hands.at.filter(|p| !own(p));
        let free = !hands.picking && !f.wants.wheel;
        hands.wheel = Wheel::read(ui.ctx(), wheel.filter(|p| free && !controls::scrolls(area, all, *p)));
        controls::show(ui, area, all, true, &mut self.pending, &mut hands.inputs);
        plot::draw(ui, f, &mut self.views, self.gpu.as_ref(), &mut hands);
        controls::show(ui, area, all, false, &mut self.pending, &mut hands.inputs);
        controls::scroll_bars(ui, area, all, wheel, &self.pending, &mut hands.inputs);

        self.mouse(ui, f, area, &mut hands);
        self.keys(ui, f, keys, &mut hands);
        self.context_menu(ui, f, &mut hands);
        if f.cross {
            controls::pick_note(ui, area);
            if hands.at.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            }
        }
        let size = [area.width(), area.height()].map(f32::round);
        // Not for each step while the user moves a border.
        let differs = self.sizes.get(&f.id).is_none_or(|(s, _)| *s != size);
        let settles = self.placed.get(&f.id).filter(|_| f.window).and_then(|t| SETTLE.checked_sub(t.elapsed()));
        if let Some(rest) = settles.filter(|_| differs) {
            ui.ctx().request_repaint_after(rest);
        } else if f.wants.size && differs && !ui.input(|i| i.pointer.any_down()) {
            // The interpreter already knows the size that the program gave.
            let new = size != f.size.map(f32::round);
            let number = if new { self.engine.post(f.id as u64, Input::Size(size)) } else { 0 };
            self.sizes.insert(f.id, (size, number));
        }
        hands.changes.into_iter().for_each(|c| self.engine.adjust(c));
        for (target, input) in hands.inputs {
            self.post(ui.ctx(), target, input);
        }
    }

    pub fn post(&mut self, ctx: &egui::Context, target: u64, input: Input) {
        let number = self.engine.post(target, input.clone());
        self.pending.add(target, input, number);
        // To see a callback that needs a long time.
        ctx.request_repaint_after(crate::SLOW);
    }

    fn mouse(&mut self, ui: &Ui, f: &Figure, area: Rect, hands: &mut Hands) {
        let scale = [f.size[0] / area.width().max(1.0), f.size[1] / area.height().max(1.0)];
        let place = |p: Pos2| [(p.x - area.left()) * scale[0], (area.bottom() - p.y) * scale[1]].map(f64::from);
        let over = |p: Pos2, panels: bool| {
            let has = |c: &&kreide_engine::Control| {
                let [x, y, w, h] = c.area;
                let r = Rect::from_min_size(egui::pos2(x, y), vec2(w, h));
                let at = (p - area.min) * vec2(scale[0], scale[1]);
                let cut = c.clip.is_some_and(|clip| !controls::part_of(area, &f.controls, clip).contains(p));
                (panels || !matches!(c.kind, Kind::Panel(_) | Kind::Label)) && r.contains(at.to_pos2()) && !cut
            };
            f.controls.items.iter().rev().find(has).map(|c| c.id)
        };
        let figure = f.id as u64;
        let (axes, data) = hands.hit.map_or((figure, None), |(a, d)| (a as u64, d));
        let (events, now, modifiers) = ui.input(|i| (i.events.clone(), i.time, held(i.modifiers)));
        for e in events {
            match e {
                Event::PointerButton { pos, button, pressed, .. } => {
                    let code = match button {
                        PointerButton::Primary => 1,
                        PointerButton::Middle => 2,
                        PointerButton::Secondary => 3,
                        _ => continue,
                    };
                    let inside = hands.at.is_some() && area.contains(pos) && self.grip.popup.is_none();
                    let mut mouse =
                        Mouse { touch: Touch::Up, at: place(pos), button: code, twice: false, data, modifiers };
                    if !pressed {
                        if self.grip.held == Some(f.id) {
                            self.grip.held = None;
                            hands.inputs.push((axes, Input::Mouse(mouse)));
                        }
                        continue;
                    }
                    if code == 3 && inside && !f.cross {
                        let targets = [over(pos, true), Some(axes), Some(figure)];
                        let menu = |id: u64| f.contexts.iter().find(|c| c.0 == id).map(|c| c.1.id);
                        if let Some(menu) = targets.into_iter().flatten().find_map(menu) {
                            hands.inputs.push((menu, Input::Press));
                            self.grip.popup = Some((f.id, menu, pos));
                            continue;
                        }
                    }
                    if !inside || over(pos, false).is_some() {
                        self.grip.typing = self.grip.typing.filter(|id| *id != f.id);
                        continue;
                    }
                    let near = |(t, p): (f64, Pos2)| now - t < TWICE && p.distance(pos) < 6.0;
                    mouse.twice = self.grip.last.take().is_some_and(near);
                    if !mouse.twice {
                        self.grip.last = Some((now, pos));
                    }
                    mouse.touch = Touch::Down;
                    self.grip.held = Some(f.id);
                    self.grip.typing = Some(f.id);
                    hands.inputs.push((axes, Input::Mouse(mouse)));
                }
                Event::PointerMoved(pos) if f.wants.motion && hands.at.is_some() => {
                    let touch = Touch::Move;
                    let m = Mouse { touch, at: place(pos), button: 1, twice: false, data, modifiers };
                    hands.inputs.push((axes, Input::Mouse(m)));
                }
                Event::MouseWheel { unit, delta, .. } if f.wants.wheel && hands.at.is_some() => {
                    let lines = if unit == MouseWheelUnit::Point { 40.0 } else { 1.0 };
                    hands.inputs.push((figure, Input::Scroll(f64::from(-delta.y / lines))));
                }
                _ => {}
            }
        }
    }

    fn keys(&mut self, ui: &Ui, f: &Figure, id: egui::Id, hands: &mut Hands) {
        // While a program runs, it can wait for a key without a sign for it.
        let wanted = f.cross || f.wants.keys || self.running.is_some();
        let pressed = self.grip.held == Some(f.id) && ui.input(|i| i.pointer.any_pressed());
        // The release of the button takes the keyboard from the figure, because the axes are above it.
        let own = f.cross || self.grip.typing == Some(f.id);
        let free = own && ui.memory(|m| m.focused().is_none());
        if wanted && (pressed || free) {
            ui.memory_mut(|m| m.request_focus(id));
        }
        if !ui.memory(|m| m.has_focus(id)) {
            return;
        }
        if !wanted {
            return ui.memory_mut(|m| m.surrender_focus(id));
        }
        let all = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
        ui.memory_mut(|m| m.set_focus_lock_filter(id, all));
        let events = ui.input(|i| i.events.clone());
        let mut events = events.into_iter().peekable();
        while let Some(e) = events.next() {
            let key = match e {
                Event::Key { key, pressed, modifiers, .. } => {
                    let typed = events.next_if(|e| pressed && matches!(e, Event::Text(_)));
                    let character = match typed {
                        Some(Event::Text(t)) => t,
                        _ => control_character(key).to_owned(),
                    };
                    KeyPress { down: pressed, character, name: key_name(key), modifiers: held(modifiers) }
                }
                Event::Text(t) => {
                    KeyPress { down: true, name: t.to_lowercase(), character: t, modifiers: Default::default() }
                }
                _ => continue,
            };
            hands.inputs.push((f.id as u64, Input::Key(key)));
        }
    }

    fn context_menu(&mut self, ui: &Ui, f: &Figure, hands: &mut Hands) {
        let Some((_, id, at)) = self.grip.popup.filter(|p| p.0 == f.id) else { return };
        let Some((_, menu)) = f.contexts.iter().find(|c| c.1.id == id) else {
            self.grip.popup = None;
            return;
        };
        let area = egui::Area::new(egui::Id::unique(("context menu", f.id))).order(egui::Order::Foreground);
        let shown = area.fixed_pos(at).show(ui.ctx(), |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_max_width(260.0);
                items(ui, &menu.items)
            })
        });
        let chosen = shown.inner.inner;
        let elsewhere = ui.input(|i| i.pointer.primary_clicked()) && !shown.response.contains_pointer();
        if chosen.is_some() || elsewhere || ui.input(|i| i.key_pressed(Key::Escape)) {
            self.grip.popup = None;
        }
        hands.inputs.extend(chosen.map(|id| (id, Input::Press)));
    }
}

/// Shows the items of a menu, and gives the one that was used.
fn items(ui: &mut Ui, all: &[Menu]) -> Option<u64> {
    let mut chosen = None;
    for m in all {
        if m.separator {
            ui.separator();
        }
        ui.add_enabled_ui(m.enabled, |ui| {
            if m.items.is_empty() {
                let mut b = egui::Button::selectable(m.checked, &m.text);
                if !m.shortcut.is_empty() {
                    let key = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
                    b = b.shortcut_text(format!("{key}+{}", m.shortcut.to_uppercase()));
                }
                if ui.add(b).clicked() {
                    chosen = Some(m.id);
                    ui.close();
                }
            } else {
                chosen = chosen.or(ui.menu_button(&m.text, |ui| items(ui, &m.items)).inner.flatten());
            }
        });
    }
    chosen
}

pub fn control_character(key: Key) -> &'static str {
    match key {
        Key::Enter => "\r",
        Key::Escape => "\u{1b}",
        Key::Backspace => "\u{8}",
        Key::Tab => "\t",
        Key::Delete => "\u{7f}",
        _ => "",
    }
}

pub fn key_name(key: Key) -> String {
    match key {
        Key::ArrowLeft => "leftarrow".into(),
        Key::ArrowRight => "rightarrow".into(),
        Key::ArrowUp => "uparrow".into(),
        Key::ArrowDown => "downarrow".into(),
        Key::Enter => "return".into(),
        _ => key.name().to_lowercase(),
    }
}
