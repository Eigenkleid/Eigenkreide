// SPDX-License-Identifier: MPL-2.0
use crate::{
    hands::Hands,
    label::{self, Entry, UPRIGHT},
    plot::Settle,
    ticks,
    wheel::{self, Wheel},
};
use eframe::{
    egui::{self, Align2, Color32, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, TextureId, Ui, pos2, vec2},
    egui_wgpu::{RenderState, wgpu},
};
use kreide_engine::{Axes, Change, Label, LineStyle, Markup, Space, Ticks};
use kreide_plot::{Canvas, Renderer, View};
use std::sync::Arc;

const GRID: Color32 = Color32::from_gray(215);
const INK: Color32 = Color32::from_gray(38);
const BAR_ROOM: f32 = 62.0;
/// Degrees for one point of a drag.
const TURN: f64 = 0.4;

/// The device of the window and the pipelines for 3-D axes.
pub struct Gpu {
    state: RenderState,
    renderer: Renderer,
}

impl Gpu {
    pub fn new(state: RenderState) -> Self {
        Self { renderer: Renderer::new(&state.device, &state.queue), state }
    }
    pub fn state(&self) -> &RenderState {
        &self.state
    }
    pub fn read(&self, canvas: &Canvas) -> Vec<u8> {
        self.renderer.read(canvas)
    }
}

/// A picture that egui can paint; the texture is freed with it.
struct Picture {
    canvas: Canvas,
    id: TextureId,
    state: RenderState,
}

impl Picture {
    fn new(gpu: &Gpu, size: [u32; 2]) -> Self {
        let canvas = gpu.renderer.canvas(size);
        let mut r = gpu.state.renderer.write();
        let id = r.register_native_texture(&gpu.state.device, &canvas.view, wgpu::FilterMode::Linear);
        Self { canvas, id, state: gpu.state.clone() }
    }
    fn resize(&mut self, gpu: &Gpu, size: [u32; 2]) {
        self.canvas = gpu.renderer.canvas(size);
        let mut r = gpu.state.renderer.write();
        let filter = wgpu::FilterMode::Linear;
        r.update_egui_texture_from_wgpu_texture(&gpu.state.device, &self.canvas.view, filter, self.id);
    }
}
impl Drop for Picture {
    fn drop(&mut self) {
        self.state.renderer.write().free_texture(&self.id);
    }
}

type Limits = [[f64; 2]; 3];

/// What the user changed with the mouse; it stays until the program sets a new view or new limits.
#[derive(Default)]
pub struct SpaceView {
    program: Option<([f64; 2], Limits)>,
    /// The view and the limits that the program set, and whether the limits were set by hand.
    home: ([f64; 2], Limits, [bool; 2]),
    /// The limits do not follow the data.
    manual: [bool; 2],
    settle: Settle,
    angles: [f64; 2],
    limits: Limits,
    zoom: f64,
    picture: Option<Picture>,
}

impl SpaceView {
    /// Takes new values of the program, but not the ones that came from this view.
    fn follow(&mut self, a: &Axes, s: &Space) {
        let new = (s.view, s.limits);
        if self.program == Some(new) {
            return;
        }
        if self.program.is_none() || new != (self.angles, self.limits) {
            self.home = (s.view, s.limits, a.manual);
            self.reset();
            self.settle = Settle::default();
        }
        self.program = Some(new);
    }
    fn reset(&mut self) {
        (self.angles, self.limits, self.manual) = self.home;
        self.zoom = 1.0;
    }
    pub fn picture(&self, id: TextureId) -> Option<&Canvas> {
        self.picture.as_ref().filter(|p| p.id == id).map(|p| &p.canvas)
    }
    /// The new view, when the user has stopped to change it.
    fn change(&mut self, ui: &Ui, id: usize) -> Option<Change> {
        let limits = [0, 1].map(|k| self.manual[k].then_some(self.limits[k]));
        self.settle.ready(ui).then_some(Change { axes: id, view: self.angles, limits })
    }
    fn mouse(&mut self, ui: &Ui, r: &egui::Response, [rect, outer]: [Rect; 2], a: &Axes, s: &Space, w: &Wheel) {
        let flat = self.angles == [0.0, 90.0];
        let size = [f64::from(rect.width()), f64::from(rect.height())];
        let fingers = if flat && r.contains_pointer() { w.pan() } else { egui::Vec2::ZERO };
        let d = if r.dragged() { r.drag_delta() } else { fingers };
        if d != egui::Vec2::ZERO {
            self.settle.touch(ui);
            let d = [f64::from(d.x), f64::from(d.y)];
            if flat {
                self.manual = [true; 2];
                for k in 0..2 {
                    let part = if (k == 0) == s.reverse[k] { d[k] } else { -d[k] } / size[k];
                    self.limits[k] = part_of(self.limits[k], s.log[k], [part, 1.0 + part]);
                }
            } else {
                self.angles[0] = (self.angles[0] - TURN * d[0] + 180.0).rem_euclid(360.0) - 180.0;
                // The view from exactly above is the 2-D mode.
                self.angles[1] = (self.angles[1] + TURN * d[1]).clamp(-89.9, 89.9);
            }
        }
        let pinch = if r.contains_pointer() { ui.input(|i| f64::from(i.zoom_delta())) } else { 1.0 };
        if !flat {
            let turn = if r.contains_pointer() { w.space() } else { 1.0 };
            self.zoom = (self.zoom * pinch * turn).clamp(0.1, 100.0);
        } else if let Some(at) = w.at.or(r.hover_pos()) {
            let zoom = w.zoom(rect, outer, a.equal).map(|z| z * pinch);
            let at = (at - rect.min) / rect.size();
            let at = [f64::from(at.x), 1.0 - f64::from(at.y)];
            let new = [0, 1].map(|k| {
                let at = if s.reverse[k] { 1.0 - at[k] } else { at[k] };
                part_of(self.limits[k], s.log[k], [at - at / zoom[k], at + (1.0 - at) / zoom[k]])
            });
            if zoom != [1.0; 2] && new.iter().all(|l| wheel::possible(*l)) {
                self.settle.touch(ui);
                self.manual = [true; 2];
                self.limits[..2].copy_from_slice(&new);
            }
        }
        if r.double_clicked() {
            self.settle.touch(ui);
            self.reset();
        }
    }
}

/// New limits at two parts of the old ones; 0 and 1 give the old limits.
fn part_of([a, b]: [f64; 2], log: bool, parts: [f64; 2]) -> [f64; 2] {
    if log {
        let (a, b) = (a.log10(), b.log10());
        parts.map(|p| 10f64.powf(a + p * (b - a)))
    } else {
        parts.map(|p| a + p * (b - a))
    }
}

pub fn show(
    ui: &mut Ui,
    a: &Axes,
    s: &Arc<Space>,
    [mut rect, outer]: [Rect; 2],
    v: &mut SpaceView,
    gpu: Option<&Gpu>,
    hands: &mut Hands,
) -> Option<Change> {
    if let Some((colors, limits)) = &s.color_bar {
        rect.max.x -= BAR_ROOM;
        let bar = Rect::from_min_max(pos2(rect.right() + 14.0, rect.top()), pos2(rect.right() + 28.0, rect.bottom()));
        color_bar(ui.painter(), bar, colors, *limits);
    }
    if rect.width() < 4.0 || rect.height() < 4.0 {
        return None;
    }
    v.follow(a, s);
    let r = ui.interact(rect, ui.scope_id().with(("space", a.id)), Sense::click_and_drag());
    if !hands.picking {
        v.mouse(ui, &r, [rect, if a.visible { outer } else { rect }], a, s, &hands.wheel);
    }

    let density = ui.ctx().pixels_per_point();
    let size = [rect.width(), rect.height()].map(|x| (x * density).round().max(1.0));
    let mut view = View::fit(s, v.limits, v.angles, size.map(f64::from));
    view.scale *= v.zoom;
    if let Some(p) = hands.at.filter(|p| rect.contains(*p)) {
        let p = (p - rect.min) * density;
        hands.hit = Some((a.id, view.data_at([p.x, p.y].map(f64::from))));
    }
    let frame =
        Drawing { painter: ui.painter().with_clip_rect(rect.expand(60.0)), rect, density, view, axes: a, space: s };
    if a.visible {
        frame.back();
    }
    match gpu {
        Some(gpu) => {
            let size = size.map(|x| x as u32);
            let p = v.picture.get_or_insert_with(|| Picture::new(gpu, size));
            if p.canvas.size() != size {
                p.resize(gpu, size);
            }
            gpu.renderer.draw(&mut p.canvas, s, &view, density);
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            ui.painter().image(p.id, rect, whole, Color32::WHITE);
        }
        None => {
            let font = crate::settings::figure_font(14.0);
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "3-D figures need wgpu", font, INK);
        }
    }
    if a.visible {
        frame.front();
    }
    frame.texts();
    if let Some(markup) = a.legend {
        frame.legend(markup);
    }
    v.change(ui, a.id)
}

struct Drawing<'a> {
    painter: Painter,
    rect: Rect,
    density: f32,
    view: View,
    axes: &'a Axes,
    space: &'a Space,
}

impl Drawing<'_> {
    fn at(&self, n: [f64; 3]) -> Pos2 {
        let [x, y, _] = self.view.project(n);
        self.rect.min + vec2(x as f32, y as f32) / self.density
    }
    fn line(&self, a: [f64; 3], b: [f64; 3], color: Color32) {
        self.painter.line_segment([self.at(a), self.at(b)], Stroke::new(1.0, color));
    }
    /// The side of the box that is away from the camera in each direction.
    fn far(&self) -> [f64; 3] {
        self.view.directions()[2].map(|t| if t >= 0.0 { -1.0 } else { 1.0 })
    }
    /// The ends of the edge with the labels of each axis.
    fn edge(&self, k: usize) -> [[f64; 3]; 2] {
        let near = self.far().map(|f| -f);
        let mut ends = [[-1.0; 3]; 2];
        ends[1][k] = 1.0;
        if self.view.is_flat() {
            return ends;
        }
        let corner = match k {
            0 => [0.0, near[1], -1.0],
            1 => [near[0], 0.0, -1.0],
            _ => {
                let corners = [[-1.0, -1.0, 0.0], [-1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0]];
                corners.into_iter().min_by(|a, b| self.at(*a).x.total_cmp(&self.at(*b).x)).unwrap()
            }
        };
        for i in (0..3).filter(|i| *i != k) {
            ends.iter_mut().for_each(|e| e[i] = corner[i]);
        }
        ends
    }
    /// The ticks of an axis, as positions in the box and texts, without those that are too near to each other.
    fn ticks(&self, k: usize) -> Vec<(f64, String)> {
        let [a, b] = self.edge(k).map(|e| self.at(e));
        let (length, along) = ((b - a).length(), (b - a).normalized());
        let most = (length / if along.x.abs() > 0.5 { 34.0 } else { 20.0 }).floor() as usize;
        if most == 0 {
            return vec![];
        }
        let all = ticks::values(&self.space.ticks[k], self.view.limits[k], self.view.log[k], most);
        let place = |(t, text): (f64, String)| (self.view.normalize([t; 3])[k], text);
        all.into_iter().map(place).filter(|(n, _)| n.abs() <= 1.0 + 1e-9).collect()
    }
    /// The three far sides with the grid.
    fn back(&self) {
        let far = self.far();
        for side in 0..3 {
            let others = [(side + 1) % 3, (side + 2) % 3];
            let point = |u: f64, w: f64| {
                let mut p = [0.0; 3];
                (p[side], p[others[0]], p[others[1]]) = (far[side], u, w);
                p
            };
            let corners = [point(-1.0, -1.0), point(1.0, -1.0), point(1.0, 1.0), point(-1.0, 1.0)];
            if self.view.is_flat() && side != 2 {
                continue;
            }
            for (k, first) in others.into_iter().zip([true, false]) {
                if self.space.grid[k] {
                    for (n, _) in self.ticks(k) {
                        let [a, b] = [-1.0, 1.0].map(|e| if first { point(n, e) } else { point(e, n) });
                        self.line(a, b, GRID);
                    }
                }
            }
            for k in 0..4 {
                self.line(corners[k], corners[(k + 1) % 4], GRID);
            }
        }
    }
    /// The axis lines with ticks and labels.
    fn front(&self) {
        let middle = self.at([0.0; 3]);
        let names = [&self.axes.labels[0], &self.axes.labels[1], &self.space.z_label];
        for (k, name) in names.into_iter().enumerate().take(if self.view.is_flat() { 2 } else { 3 }) {
            let ends = self.edge(k);
            let [a, b] = ends.map(|e| self.at(e));
            if (b - a).length() < 8.0 {
                continue;
            }
            self.painter.line_segment([a, b], Stroke::new(1.0, INK));
            let normal = (b - a).normalized().rot90();
            let out = if normal.dot(a + (b - a) / 2.0 - middle) >= 0.0 { normal } else { -normal };
            let (anchor, gap) = if out.x < -0.6 {
                (Align2::RIGHT_CENTER, 5.0)
            } else if out.x > 0.6 {
                (Align2::LEFT_CENTER, 5.0)
            } else {
                (Align2::CENTER_CENTER, 11.0)
            };
            let mut widest = 0.0f32;
            for (n, text) in self.ticks(k) {
                let mut p = ends[0];
                p[k] = n;
                let p = self.at(p);
                self.painter.line_segment([p, p - out * 4.0], Stroke::new(1.0, INK));
                let r = self.painter.text(p + out * gap, anchor, text, crate::settings::figure_font(11.0), INK);
                widest = widest.max(if gap > 6.0 { 14.0 } else { r.width() });
            }
            if !name.text.is_empty() {
                let text = label::lay(&self.painter, name, 13.0, INK);
                let p = a + (b - a) / 2.0 + out * (gap + widest + 1.0 + text.size().y / 2.0);
                let angle = if out.x.abs() > 0.9 { UPRIGHT } else { 0.0 };
                text.paint(&self.painter, p, Align2::CENTER_CENTER, angle);
            }
        }
    }
    fn texts(&self) {
        let inside = |p: &[f64; 3]| self.view.normalize(*p).iter().all(|x| x.abs() <= 1.0 + 1e-9);
        let mut taken: Vec<Rect> = Vec::new();
        for t in &self.space.texts {
            let color = Color32::from_rgb(t.color[0], t.color[1], t.color[2]);
            if t.places.is_empty() {
                if inside(&t.at) {
                    let at = self.at(self.view.normalize(t.at));
                    label::paint(&self.painter, at, Align2::LEFT_CENTER, &t.text, 13.0, color);
                }
                continue;
            }
            let text = label::lay(&self.painter, &t.text, 11.0, color);
            let area = |p: &[f64; 3]| Rect::from_center_size(self.at(self.view.normalize(*p)), text.size());
            let free = |r: &Rect| self.rect.contains_rect(*r) && taken.iter().all(|t| !t.intersects(*r));
            // A label without a free place is left out.
            if let Some(r) = t.places.iter().filter(|p| inside(p)).map(area).find(free) {
                self.painter.rect_filled(r, 2.0, Color32::from_white_alpha(180));
                text.paint(&self.painter, r.center(), Align2::CENTER_CENTER, 0.0);
                taken.push(r.expand(2.0));
            }
        }
    }
    fn legend(&self, markup: Markup) {
        let meshes = self.space.meshes.iter();
        let meshes = meshes.map(|m| (&m.name, m.mesh.colors.get(m.mesh.colors.len() / 2), LineStyle::Solid, false));
        let paths = self.space.paths.iter().map(|p| (&p.name, p.colors.first(), p.style, p.mark.is_some()));
        let entry = |(name, color, style, mark): (&String, Option<&[u8; 4]>, _, _)| {
            let [r, g, b, _] = color.copied().unwrap_or([128, 128, 128, 255]);
            let name = Label { text: name.clone(), markup };
            Entry { name, color: Color32::from_rgb(r, g, b), style, mark }
        };
        let entries: Vec<_> = meshes.chain(paths).filter(|e| !e.0.is_empty()).map(entry).collect();
        label::legend(&self.painter, self.rect, &entries);
    }
}

fn color_bar(painter: &Painter, r: Rect, colors: &[[u8; 4]], limits: [f64; 2]) {
    let at = |part: f64| r.bottom() - part as f32 * r.height();
    let n = colors.len() as f64;
    for (k, [red, green, blue, _]) in colors.iter().enumerate() {
        let (low, high) = (at(k as f64 / n), at((k + 1) as f64 / n));
        let cell = Rect::from_min_max(pos2(r.left(), high - 1.5), pos2(r.right(), low));
        painter.rect_filled(cell.intersect(r), 0.0, Color32::from_rgb(*red, *green, *blue));
    }
    painter.rect_stroke(r, 0.0, Stroke::new(1.0, INK), StrokeKind::Middle);
    for (t, text) in ticks::values(&Ticks::default(), limits, false, (r.height() / 25.0) as usize) {
        let y = at((t - limits[0]) / (limits[1] - limits[0]));
        painter.text(pos2(r.right() + 4.0, y), Align2::LEFT_CENTER, text, crate::settings::figure_font(11.0), INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_of_limits() {
        assert_eq!(part_of([0.0, 10.0], false, [0.25, 0.75]), [2.5, 7.5]);
        let [a, b] = part_of([1.0, 100.0], true, [0.5, 1.5]);
        assert!((a - 10.0).abs() < 1e-9 && (b - 1000.0).abs() < 1e-6);
    }
}
