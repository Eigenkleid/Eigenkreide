// SPDX-License-Identifier: MPL-2.0
use crate::{
    hands::Hands,
    label::{self, Entry, UPRIGHT},
    space::{self, Gpu, SpaceView},
    ticks::{self, scale, unscale},
    wheel,
};
use eframe::egui::{self, Align2, Color32, Rect, TextureId, Ui, Visuals, pos2, vec2};
use egui_plot::{
    AxisHints, Bar, BarChart, FilledArea, GridInput, GridMark, HLine, Line, MarkerShape, Plot, PlotPoint, PlotPoints,
    PlotUi, Points, Polygon, VLine,
};
use kreide_engine::{Axes, Change, Figure, Item, Label, LineStyle, Ruler, Shape};
use std::{collections::HashMap, ops::RangeInclusive};

/// Lines with more points are reduced to the extremes in each column of pixels.
const MAX_POINTS: usize = 5000;
const TITLE: f32 = 22.0;
/// The room for the label of an axis.
const LABEL: f32 = 18.0;
/// The time in seconds without a change, before the program gets a new view.
const QUIET: f64 = 0.2;
const INK: Color32 = Color32::from_gray(38);

type Limits = [Option<[f64; 2]>; 2];

/// Finds the end of a change with the mouse.
#[derive(Default)]
pub struct Settle(Option<f64>);

impl Settle {
    pub fn touch(&mut self, ui: &Ui) {
        self.0 = Some(ui.input(|i| i.time));
    }
    /// True once after each change.
    pub fn ready(&mut self, ui: &Ui) -> bool {
        let Some(last) = self.0 else { return false };
        let (now, down) = ui.input(|i| (i.time, i.pointer.any_down()));
        if down || now - last < QUIET {
            ui.request_repaint_after(std::time::Duration::from_secs_f64(QUIET));
            return false;
        }
        self.0 = None;
        true
    }
}

/// What the user changed with the mouse; it stays until the program sets new limits.
#[derive(Default)]
pub struct View {
    /// The limits of the program that were applied last.
    limits: Option<Limits>,
    /// The limits that the program set, and whether they were set by hand.
    home: (Limits, [bool; 2]),
    /// Limits for the next frame.
    next: Option<Limits>,
    sent: Option<Limits>,
    reset: bool,
    settle: Settle,
    space: SpaceView,
}

impl View {
    pub fn picture(&self, id: TextureId) -> Option<&kreide_plot::Canvas> {
        self.space.picture(id)
    }
    fn follow(&mut self, a: &Axes) {
        if self.limits == Some(a.limits) {
            return;
        }
        if self.limits.is_none() || self.sent.take() != Some(a.limits) {
            (self.home, self.next) = ((a.limits, a.manual), Some(a.limits));
            self.settle = Settle::default();
        }
        self.limits = Some(a.limits);
    }
}

/// Paints a figure without its controls.
pub fn figure(ui: &mut Ui, f: &Figure, views: &mut HashMap<usize, View>, gpu: Option<&Gpu>) {
    prepare(ui, f);
    draw(ui, f, views, gpu, &mut Hands::default());
}

/// Paints the background, and sets the colors and fonts of figures.
pub fn prepare(ui: &mut Ui, f: &Figure) {
    let color = f.background.map_or(Color32::WHITE, |[r, g, b]| Color32::from_rgb(r, g, b));
    ui.painter().rect_filled(ui.max_rect(), 0.0, color);
    *ui.visuals_mut() = Visuals::light();
    crate::settings::set_figure_style(ui);
}

/// Paints the axes, and adds the views that the user changed.
pub fn draw(ui: &mut Ui, f: &Figure, views: &mut HashMap<usize, View>, gpu: Option<&Gpu>, hands: &mut Hands) {
    let area = ui.max_rect();
    hands.wheel.inside = hands.wheel.at.is_some_and(|p| f.axes.iter().any(|a| place(area, a).0.contains(p)));
    for a in &f.axes {
        let (mut inner, mut outer) = place(area, a);
        // A high title moves the upper edge of the axes, so that the figure does not cut it.
        let title = label::lay(ui.painter(), &a.title, 14.0, Color32::BLACK).size().y;
        let least = area.top() + title + 5.0;
        if !a.title.text.is_empty() && inner.top() < least && least < inner.bottom() {
            inner.min.y = least;
            outer.min.y = (least - TITLE).max(area.top());
        }
        let clip = ui.clip_rect();
        if let Some(c) = a.clip {
            ui.set_clip_rect(clip.intersect(crate::controls::part_of(area, &f.controls, c)));
        }
        let change = axes(ui, a, inner, outer, views.entry(a.id).or_default(), gpu, hands);
        hands.changes.extend(change);
        ui.set_clip_rect(clip);
    }
    let top = pos2(area.center().x, area.top() + 3.0);
    label::paint(ui.painter(), top, Align2::CENTER_TOP, &f.title, 16.0, Color32::BLACK);
}

/// The inner box, which is the position of the axes, and the rectangle with labels.
fn place(area: Rect, a: &Axes) -> (Rect, Rect) {
    let [x, y, w, h] = a.position;
    let min = pos2(area.left() + x * area.width(), area.bottom() - (y + h) * area.height());
    let mut inner = Rect::from_min_size(min, vec2(w * area.width(), h * area.height()));
    if a.labels_inside {
        let room = |k: usize| if a.labels[k].text.is_empty() { 0.0 } else { LABEL };
        let top = if a.title.text.is_empty() { 6.0 } else { TITLE };
        inner = Rect::from_min_max(inner.min + vec2(32.0 + room(1), top), inner.max - vec2(8.0, 28.0 + room(0)));
    }
    let outer = Rect::from_min_max(inner.min - vec2(50.0, TITLE), inner.max + vec2(8.0, 36.0));
    (inner, outer.intersect(area.shrink(4.0)))
}

fn axes(
    ui: &mut Ui,
    a: &Axes,
    inner: Rect,
    rect: Rect,
    view: &mut View,
    gpu: Option<&Gpu>,
    hands: &mut Hands,
) -> Option<Change> {
    // The bar of a waitbar is lower than a plot with labels can be.
    let (body, least) = if a.space.is_some() { (inner, 4.0) } else { (rect, 40.0) };
    if body.width() < least || body.height() < least {
        return None;
    }
    let at = pos2(inner.center().x, inner.top() - 3.0);
    let size = label::paint(ui.painter(), at, Align2::CENTER_BOTTOM, &a.title, 14.0, Color32::BLACK);
    if !a.missing.is_empty() {
        let text = format!("[cannot be drawn yet: {}]", a.missing.join(", "));
        let text = Label { text, markup: kreide_engine::Markup::None };
        label::paint(ui.painter(), at - vec2(0.0, size.y), Align2::CENTER_BOTTOM, &text, 12.0, Color32::DARK_RED);
    }

    if let Some(s) = &a.space {
        return space::show(ui, a, s, [inner, rect], &mut view.space, gpu, hands);
    }
    let named = |k: usize| a.visible && !a.labels[k].text.is_empty();
    let room = |k: usize| if named(k) { LABEL } else { 0.0 };
    let body = Rect::from_min_max(rect.min + vec2(room(1), TITLE), rect.max - vec2(0.0, room(0)));
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt(("axes", a.id)));
    let log = a.log;
    let most = [body.width() / 60.0, body.height() / 32.0].map(|n| n as usize);
    let mut plot = Plot::new(("plot", a.id))
        .width(body.width())
        .height(body.height())
        .show_axes(a.visible)
        .show_grid(egui::Vec2b::new(a.grid[0], a.grid[1]))
        .allow_double_click_reset(false)
        .allow_drag(!hands.picking)
        .allow_zoom(!hands.picking)
        .allow_scroll(hands.wheel.pan() != egui::Vec2::ZERO)
        .allow_boxed_zoom(!hands.picking)
        .invert_x(a.reverse[0])
        .invert_y(a.reverse[1])
        .grid_spacing(1.0..=500.0)
        .x_grid_spacer(spacer(a, 0, most[0]))
        .y_grid_spacer(spacer(a, 1, most[1]))
        .custom_x_axes(vec![hints(AxisHints::new_x(), a, 0, 30.0..=45.0, most[0])])
        .custom_y_axes(vec![hints(AxisHints::new_y(), a, 1, 18.0..=28.0, most[1])]);
    if a.equal {
        plot = plot.data_aspect(1.0);
    }
    view.follow(a);
    let both = a.right.as_ref().map(|r| Both::new(a, r));
    let next = view.next.take();
    let width = body.width() as usize;
    let mut turned = false;
    let shown = plot.show(&mut ui, |p| {
        if let Some(limits) = next {
            let limits = [0, 1].map(|d| limits[d].map(|l| l.map(|x| scale(x, log[d]))));
            p.set_auto_bounds([limits[0].is_none(), limits[1].is_none()]);
            if let Some([min, max]) = limits[0] {
                p.set_plot_bounds_x(min..=max);
            }
            if let Some([min, max]) = limits[1] {
                p.set_plot_bounds_y(min..=max);
            }
        } else if let Some(at) = hands.wheel.at {
            let frame = *p.transform().frame();
            let (b, center) = (p.plot_bounds(), p.plot_from_screen(at));
            let center = [center.x, center.y];
            let mut zoom = hands.wheel.zoom(frame, body, a.equal);
            for d in [0, 1] {
                let new = [b.min()[d], b.max()[d]].map(|x| center[d] + (x - center[d]) / zoom[d]);
                let inside = !log[d] || new.iter().all(|x| x.abs() < 300.0);
                if !(wheel::possible(new) && inside) {
                    zoom = [1.0; 2];
                }
            }
            turned = zoom != [1.0; 2];
            if turned {
                p.zoom_bounds(vec2(zoom[0] as f32, zoom[1] as f32), PlotPoint::new(center[0], center[1]));
            }
        }
        let bars: Vec<usize> =
            a.items.iter().filter(|i| matches!(i.shape, Shape::Bars { base: None, .. })).map(|i| i.id).collect();
        for i in &a.items {
            let group = (bars.iter().position(|id| *id == i.id).unwrap_or(0), bars.len());
            match &both {
                Some(b) if i.right => item(p, &b.on_left(i), log, width, group),
                _ => item(p, i, log, width, group),
            }
        }
    });

    let frame = *shown.transform.frame();
    let painter = ui.painter().with_clip_rect(frame.intersect(ui.clip_rect()));
    for i in &a.items {
        if let Shape::Text { at, text } = &i.shape {
            let y = both.as_ref().filter(|_| i.right).map_or(at[1], |b| b.left(at[1]));
            let at = PlotPoint::new(scale(at[0], log[0]), scale(y, log[1]));
            let at = shown.transform.position_from_point(&at);
            label::paint(&painter, at, Align2::LEFT_CENTER, text, 13.0, color(i));
        }
    }
    if let Some(markup) = a.legend {
        let entry = |i: &Item| Entry {
            name: Label { text: i.name.clone(), markup },
            color: color(i),
            style: if matches!(i.shape, Shape::Bars { .. } | Shape::Area { .. } | Shape::Faces { .. }) {
                LineStyle::Solid
            } else {
                i.style
            },
            mark: i.marker.is_some(),
        };
        let entries: Vec<_> = a.items.iter().filter(|i| !i.name.is_empty()).map(entry).collect();
        label::legend(&painter, frame, &entries);
    }
    if named(0) {
        let at = pos2(frame.center().x, body.bottom() + LABEL / 2.0);
        label::paint(ui.painter(), at, Align2::CENTER_CENTER, &a.labels[0], 13.0, INK);
    }
    if named(1) {
        let at = pos2(rect.left() + LABEL / 2.0, frame.center().y);
        let color = a.left_color.map_or(INK, rgb);
        label::lay(ui.painter(), &a.labels[1], 13.0, color).paint(ui.painter(), at, Align2::CENTER_CENTER, UPRIGHT);
    }

    if let (Some(b), Some(r)) = (&both, a.right.as_ref().filter(|_| a.visible)) {
        let (color, left) = (rgb(r.color), a.left_color.map_or(INK, rgb));
        let stroke = |c| egui::Stroke::new(1.0, c);
        ui.painter().vline(frame.left(), frame.y_range(), stroke(left));
        ui.painter().vline(frame.right(), frame.y_range(), stroke(color));
        let shown_y = shown.transform.bounds();
        let mut bounds = [shown_y.min()[1], shown_y.max()[1]].map(|y| b.right(y));
        bounds.sort_by(f64::total_cmp);
        let mut edge = frame.right();
        for m in ticks::marks(&r.ticks, bounds, r.log, (frame.height() / 32.0) as usize) {
            let at = shown.transform.position_from_point(&PlotPoint::new(0.0, b.to_left(m.at))).y;
            ui.painter().hline(frame.right() - 4.0..=frame.right(), at, stroke(color));
            let font = egui::TextStyle::Body.resolve(ui.style());
            let at = pos2(frame.right() + 4.0, at);
            edge = edge.max(ui.painter().text(at, Align2::LEFT_CENTER, m.text, font, color).right());
        }
        let at = pos2(edge + LABEL / 2.0, frame.center().y);
        label::lay(ui.painter(), &r.label, 13.0, color).paint(ui.painter(), at, Align2::CENTER_CENTER, UPRIGHT);
    }

    let r = &shown.response;
    if let Some(p) = hands.at.filter(|p| frame.contains(*p)) {
        let at = shown.transform.value_from_position(p);
        let y = match (&both, &a.right) {
            (Some(b), Some(r)) if r.active => unscale(b.right(at.y), r.log),
            _ => unscale(at.y, log[1]),
        };
        hands.hit = Some((a.id, Some([unscale(at.x, log[0]), y])));
    }
    if hands.picking {
        return None;
    }
    let moved = r.hovered() && (hands.wheel.pan() != egui::Vec2::ZERO || ui.input(|i| i.zoom_delta() != 1.0));
    if r.double_clicked() {
        view.settle.touch(&ui);
        (view.next, view.reset) = (Some(view.home.0), true);
    } else if (r.dragged() && r.drag_delta() != egui::Vec2::ZERO) || moved || turned {
        view.settle.touch(&ui);
        view.reset = false;
    }
    if !view.settle.ready(&ui) {
        return None;
    }
    let limits = if view.reset {
        [0, 1].map(|d| view.home.0[d].filter(|_| view.home.1[d]))
    } else {
        let b = shown.transform.bounds();
        [0, 1].map(|d| Some([b.min()[d], b.max()[d]].map(|x| unscale(x, log[d]))))
    };
    // The program has limits only for its active side, so with two sides the view stays here.
    if both.is_some() {
        return None;
    }
    view.sent = Some(if view.reset { view.home.0 } else { limits });
    Some(Change { axes: a.id, view: [0.0, 90.0], limits })
}

fn color(i: &Item) -> Color32 {
    rgb(i.color)
}
fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Brings values of the right y-axis to the scale of the left one.
struct Both {
    /// The limits on both sides, after the logarithm.
    limits: [[f64; 2]; 2],
    log: [bool; 2],
}
impl Both {
    fn new(a: &Axes, r: &Ruler) -> Self {
        let log = [a.log[1], r.log];
        let scaled = |l: [f64; 2], log| {
            let l = l.map(|y| scale(y, log));
            if l[0] < l[1] { l } else { [0.0, 1.0] }
        };
        let mut limits = [scaled(a.limits[1].unwrap_or([0.0, 1.0]), log[0]), scaled(r.limits, log[1])];
        if a.reverse[1] != r.reverse {
            limits[1].reverse();
        }
        Self { limits, log }
    }
    fn change(y: f64, from: [f64; 2], to: [f64; 2]) -> f64 {
        to[0] + (y - from[0]) / (from[1] - from[0]) * (to[1] - to[0])
    }
    /// From the place on the left scale to that on the right one, and back, both after the logarithm.
    fn right(&self, y: f64) -> f64 {
        Self::change(y, self.limits[0], self.limits[1])
    }
    fn to_left(&self, y: f64) -> f64 {
        Self::change(y, self.limits[1], self.limits[0])
    }
    /// The value on the left side in the same place.
    fn left(&self, y: f64) -> f64 {
        let y = self.to_left(scale(y, self.log[1]));
        if self.log[0] { 10f64.powf(y) } else { y }
    }
    fn on_left(&self, i: &Item) -> Item {
        let shape = match &i.shape {
            Shape::Line(v) => Shape::Line(v.iter().map(|q| [q[0], self.left(q[1])]).collect::<Vec<_>>().into()),
            Shape::Horizontal(y) => Shape::Horizontal(self.left(*y)),
            Shape::Faces { faces, alpha } => {
                let faces = faces.iter().map(|f| f.map(|q| [q[0], self.left(q[1])])).collect();
                Shape::Faces { faces, alpha: *alpha }
            }
            s => s.clone(),
        };
        Item { shape, ..i.clone() }
    }
}

fn hints<'a>(h: AxisHints<'a>, a: &'a Axes, d: usize, spacing: RangeInclusive<f32>, most: usize) -> AxisHints<'a> {
    let text = move |m: GridMark, r: &RangeInclusive<f64>| {
        let all = ticks::marks(&a.ticks[d], [*r.start(), *r.end()], a.log[d], most);
        let near = all.into_iter().min_by(|x, y| (x.at - m.value).abs().total_cmp(&(y.at - m.value).abs()));
        near.map(|t| t.text).unwrap_or_default()
    };
    h.label_spacing(spacing).formatter(text)
}
fn spacer(a: &Axes, d: usize, most: usize) -> impl Fn(GridInput) -> Vec<GridMark> {
    move |g| {
        let all = ticks::marks(&a.ticks[d], [g.bounds.0, g.bounds.1], a.log[d], most);
        all.into_iter().map(|t| GridMark { value: t.at, step_size: t.gap }).collect()
    }
}

fn item(p: &mut PlotUi<'_>, i: &Item, log: [bool; 2], width: usize, group: (usize, usize)) {
    let color = color(i);
    let name = String::new();
    let at = |q: &[f64; 2]| PlotPoint::new(scale(q[0], log[0]), scale(q[1], log[1]));
    let scaled = |v: &[[f64; 2]]| -> Vec<PlotPoint> { v.iter().map(at).collect() };
    let stroke = i.width.max(0.5) * 1.5;
    let style = match i.style {
        LineStyle::Dashed | LineStyle::DashDot => egui_plot::LineStyle::dashed_loose(),
        LineStyle::Dotted => egui_plot::LineStyle::dotted_loose(),
        _ => egui_plot::LineStyle::Solid,
    };
    match &i.shape {
        Shape::Line(v) => {
            let v = scaled(v);
            if i.style != LineStyle::None {
                for part in v.split(|q| !(q.x.is_finite() && q.y.is_finite())).filter(|s| !s.is_empty()) {
                    let part = PlotPoints::Owned(reduce(p, part, width));
                    p.line(Line::new(name.clone(), part).color(color).width(stroke).style(style));
                }
            }
            markers(p, i, v, &name, color);
        }
        Shape::Stem(v) => {
            let v = scaled(v);
            for q in &v {
                let stem = PlotPoints::Owned(vec![PlotPoint::new(q.x, 0.0), *q]);
                p.line(Line::new(name.clone(), stem).color(color).width(stroke).style(style));
            }
            markers(p, i, v, &name, color);
        }
        Shape::Area { parts, alpha, edge } => {
            let floor = p.plot_bounds().min()[1];
            let high = |y: f64| Some(scale(y, log[1])).filter(|y| y.is_finite()).unwrap_or(floor);
            for part in parts {
                let column = |f: &dyn Fn(&[f64; 3]) -> f64| part.iter().map(f).collect::<Vec<f64>>();
                let x = column(&|q| scale(q[0], log[0]));
                let (low, top) = (column(&|q| high(q[1])), column(&|q| high(q[2])));
                let fill = color.gamma_multiply(*alpha);
                if *alpha > 0.0 {
                    p.add(FilledArea::new(name.clone(), &x, &low, &top).fill_color(fill));
                }
                if let Some(e) = edge {
                    let border = kreide_engine::outline(part);
                    let border = border.iter().map(|q| PlotPoint::new(scale(q[0], log[0]), high(q[1]))).collect();
                    p.line(
                        Line::new(name.clone(), PlotPoints::Owned(border)).color(rgb(*e)).width(stroke).style(style),
                    );
                }
            }
        }
        Shape::Bars { points, width, horizontal, base } => {
            let group = if base.is_some() { (0, 1) } else { group };
            let part = width / group.1.max(1) as f64;
            let shift = (group.0 as f64 - (group.1.max(1) - 1) as f64 / 2.0) * part;
            let bar = |(k, q): (usize, &[f64; 2])| {
                let bar = Bar::new(q[0] + shift, q[1]).width(part).fill(color);
                bar.base_offset(base.as_ref().map_or(0.0, |b| b[k]))
            };
            let bars = points.iter().enumerate().filter(|(_, q)| q[1].is_finite()).map(bar).collect();
            let chart = BarChart::new(name, bars).color(color);
            p.bar_chart(if *horizontal { chart.horizontal() } else { chart });
        }
        Shape::Errors { points, below, above, left, right } => {
            for ends in kreide_engine::error_bars(points, [left, right, below, above]) {
                let ends = PlotPoints::Owned(scaled(&ends));
                p.line(Line::new(name.clone(), ends).color(color).width(stroke));
            }
            let v = scaled(points);
            if i.style != LineStyle::None {
                p.line(Line::new(name.clone(), PlotPoints::Owned(v.clone())).color(color).width(stroke).style(style));
            }
            markers(p, i, v, &name, color);
        }
        Shape::Vertical(x) => p.vline(VLine::new(name, scale(*x, log[0])).color(color).width(stroke).style(style)),
        Shape::Horizontal(y) => p.hline(HLine::new(name, scale(*y, log[1])).color(color).width(stroke).style(style)),
        Shape::Faces { faces, alpha } => {
            for f in faces {
                let f = scaled(f);
                if f.iter().all(|q| q.x.is_finite() && q.y.is_finite()) {
                    let face =
                        Polygon::new(name.clone(), PlotPoints::Owned(f)).fill_color(color.gamma_multiply(*alpha));
                    p.polygon(face.stroke(egui::Stroke::NONE));
                }
            }
        }
        Shape::Text { .. } => {}
    }
}

fn markers(p: &mut PlotUi<'_>, i: &Item, v: Vec<PlotPoint>, name: &str, color: Color32) {
    let Some(m) = i.marker else { return };
    let v: Vec<PlotPoint> = v.into_iter().filter(|q| q.x.is_finite() && q.y.is_finite()).collect();
    let shape = match m {
        's' => MarkerShape::Square,
        'd' => MarkerShape::Diamond,
        'x' => MarkerShape::Cross,
        '+' => MarkerShape::Plus,
        '*' | 'p' | 'h' => MarkerShape::Asterisk,
        '^' => MarkerShape::Up,
        'v' => MarkerShape::Down,
        '<' => MarkerShape::Left,
        '>' => MarkerShape::Right,
        _ => MarkerShape::Circle,
    };
    let radius = if m == '.' { i.marker_size / 5.0 } else { i.marker_size / 1.6 };
    let points = Points::new(name, PlotPoints::Owned(v)).shape(shape).radius(radius.max(1.0)).color(color);
    p.points(points.filled(i.filled || m == '.'));
}

/// Keeps the first, lowest, highest and last point in each column of pixels.
fn reduce(p: &PlotUi<'_>, v: &[PlotPoint], width: usize) -> Vec<PlotPoint> {
    if v.len() <= MAX_POINTS || !v.is_sorted_by(|a, b| a.x <= b.x) {
        return v.to_vec();
    }
    let bounds = p.plot_bounds();
    let (min, max) = (bounds.min()[0], bounds.max()[0]);
    if p.auto_bounds().x || min.is_nan() || max.is_nan() || min >= max {
        return columns(v, v[0].x, v[v.len() - 1].x, width);
    }
    let first = v.partition_point(|q| q.x < min).saturating_sub(1);
    let last = (v.partition_point(|q| q.x <= max) + 1).min(v.len());
    columns(&v[first.min(last)..last], min, max, width)
}
fn columns(v: &[PlotPoint], min: f64, max: f64, width: usize) -> Vec<PlotPoint> {
    if v.len() <= MAX_POINTS {
        return v.to_vec();
    }
    let per_x = width.max(1) as f64 / (max - min);
    let mut out = Vec::with_capacity(4 * width);
    for c in v.chunk_by(|a, b| ((a.x - min) * per_x).floor() == ((b.x - min) * per_x).floor()) {
        let (mut low, mut high) = (0, 0);
        for (k, q) in c.iter().enumerate() {
            if q.y < c[low].y {
                low = k;
            }
            if q.y > c[high].y {
                high = k;
            }
        }
        let mut keep = [0, low, high, c.len() - 1];
        keep.sort_unstable();
        out.extend(keep.iter().enumerate().filter(|(n, k)| *n == 0 || keep[n - 1] != **k).map(|(_, k)| c[*k]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_line_keeps_the_extremes() {
        let n = 1_000_000;
        let mut v: Vec<PlotPoint> = (0..n).map(|k| PlotPoint::new(k as f64, (k as f64 * 0.01).sin())).collect();
        v[123_456].y = 9.0;
        v[654_321].y = -7.0;
        let r = columns(&v, 0.0, (n - 1) as f64, 800);
        assert!(r.len() <= 4 * 801, "{}", r.len());
        assert!(r.is_sorted_by(|a, b| a.x < b.x));
        assert!(r.iter().any(|q| q.y == 9.0) && r.iter().any(|q| q.y == -7.0));
        assert_eq!((r[0].x, r[r.len() - 1].x), (0.0, (n - 1) as f64));
    }
}
