// SPDX-License-Identifier: MPL-2.0
use crate::contour::contour;
use crate::{
    figure::{Label, LineStyle, Object, Ticks},
    group::{Part, Placement},
    polygon,
    value::Value,
};
use eigenkleid_sys::*;
use std::{collections::HashMap, ffi::CString, sync::Arc};

pub type Color = [u8; 4];

/// The content of axes with a 3-D view, a surface or an image.
#[derive(Clone, Debug)]
pub struct Space {
    /// Azimuth and elevation in degrees.
    pub view: [f64; 2],
    pub limits: [[f64; 2]; 3],
    pub ticks: [Ticks; 3],
    pub log: [bool; 3],
    pub reverse: [bool; 3],
    pub grid: [bool; 3],
    pub z_label: Label,
    /// The lengths of a data unit, when the program set them.
    pub aspect: Option<[f64; 3]>,
    pub meshes: Vec<Placed>,
    pub paths: Vec<Path>,
    pub texts: Vec<SpaceText>,
    pub light: Option<[f64; 3]>,
    /// Colors and limits of the color bar.
    pub color_bar: Option<(Arc<Vec<Color>>, [f64; 2])>,
}

/// A mesh in its place, so that a program can move it without a new mesh.
#[derive(Clone, Debug)]
pub struct Placed {
    pub name: String,
    pub mesh: Arc<Mesh>,
    pub place: Placement,
}

#[derive(Clone, Debug)]
pub struct Mesh {
    pub points: Vec<[f64; 3]>,
    /// The first corner gives the color of a triangle when `flat` is set.
    pub triangles: Vec<[u32; 3]>,
    pub colors: Vec<Color>,
    pub flat: bool,
    pub edges: Vec<[u32; 2]>,
    pub edge_colors: Vec<Color>,
    pub edge_width: f32,
}

#[derive(Clone, Debug)]
pub struct Mark {
    pub kind: char,
    /// One size, or one for each point.
    pub sizes: Vec<f32>,
    pub filled: bool,
}

#[derive(Clone, Debug)]
pub struct Path {
    pub name: String,
    pub points: Vec<[f64; 3]>,
    /// One color, or one for each point.
    pub colors: Vec<Color>,
    /// Each pair of points is a line of its own.
    pub pairs: bool,
    pub style: LineStyle,
    pub width: f32,
    pub mark: Option<Mark>,
}

#[derive(Clone, Debug)]
pub struct SpaceText {
    pub at: [f64; 3],
    pub text: Label,
    pub color: [u8; 3],
    /// Other places for the label of a contour, which must not cover a different label.
    pub places: Vec<[f64; 3]>,
}

const SOLID: [&str; 5] = ["surface", "patch", "image", "quiver", "contour"];
/// Those that look the same here as in the 2-D part.
const SIMPLE: [&str; 6] = ["line", "stair", "scatter", "stem", "constantline", "text"];

pub(crate) fn is_space(a: &Object, all: &[Part]) -> bool {
    let view = a.numbers("View");
    let flat = view.len() != 2 || view == [0.0, 90.0];
    !flat
        || all.iter().any(|p| SOLID.contains(&p.kind.as_str()) || !p.object.numbers("ZData").is_empty())
        || all.iter().any(|p| p.kind == "scatter" && varied(&p.object))
            && all.iter().all(|p| SIMPLE.contains(&p.kind.as_str()))
            && a.rulers().is_none()
}

/// The points have colors or sizes of their own.
fn varied(o: &Object) -> bool {
    let many = |p: &str| o.get(p).filter(Value::is_number).map_or(0, |v| v.numel());
    let n = many("XData");
    n > 1 && (many("SizeData") == n || many("CData") == 3 * n || many("CData") == n && n != 3)
}

/// Colormaps of a figure, and the axes that have a color bar.
#[derive(Default)]
pub(crate) struct Maps {
    figure: Vec<f64>,
    bars: Vec<usize>,
}

impl Maps {
    pub fn of(f: &Object) -> Self {
        let bars = f.children().filter(|c| c.kind() == "colorbar" && !c.is("Visible", "off"));
        let axes = |c: Object| Object::new(unsafe { kreide_value_object(c.get("Axes")?.raw()) }).map(|a| a.id());
        Self { figure: f.numbers("Colormap"), bars: bars.filter_map(axes).collect() }
    }
}

struct Kept {
    /// Holding the values keeps their addresses, so that equal addresses mean equal data.
    _values: Vec<Value>,
    key: String,
    mesh: Arc<Mesh>,
    /// The lines and texts of a contour.
    lines: (Vec<Path>, Vec<SpaceText>),
}

/// Makes meshes, and keeps those with the same data.
#[derive(Default)]
pub(crate) struct Meshes {
    pub map: Maps,
    default_map: Vec<f64>,
    old: HashMap<usize, Kept>,
    kept: HashMap<usize, Kept>,
}

pub(crate) struct Colors<'a> {
    map: &'a [Color],
    limits: [f64; 2],
}

impl Colors<'_> {
    pub fn at(&self, value: f64, direct: bool) -> Option<Color> {
        let n = self.map.len() as f64;
        let k = if direct { value - 1.0 } else { (value - self.limits[0]) / (self.limits[1] - self.limits[0]) * n };
        (!k.is_nan()).then(|| self.map[k.floor().clamp(0.0, n - 1.0) as usize])
    }
}

impl Meshes {
    pub fn begin(&mut self, engine: *mut kreide_engine) {
        if self.default_map.is_empty() {
            let name = CString::new("parula").unwrap();
            let map = Value::new(unsafe { kreide_call(engine, name.as_ptr(), 256.0) });
            self.default_map = map.map(|m| m.reals()).unwrap_or_default();
        }
        self.old = std::mem::take(&mut self.kept);
    }
    pub fn end(&mut self) {
        self.old.clear();
    }

    fn colormap(&self, a: &Object) -> Vec<Color> {
        let own = a.numbers("Colormap");
        let m = [&own, &self.map.figure, &self.default_map].into_iter().find(|m| m.len() >= 3);
        let Some(m) = m else { return vec![[128, 128, 128, 255]] };
        let n = m.len() / 3;
        let byte = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        (0..n).map(|k| [byte(m[k]), byte(m[k + n]), byte(m[k + 2 * n]), 255]).collect()
    }

    /// The content of the axes, and the types that cannot be drawn.
    pub fn space(&mut self, a: &Object, all: Vec<Part>) -> (Space, Vec<String>) {
        let each = |f: &dyn Fn(&str) -> bool| ["X", "Y", "Z"].map(f);
        let map = self.colormap(a);
        let limits = match a.numbers("CLim")[..] {
            [low, high] if low < high => [low, high],
            _ => [0.0, 1.0],
        };
        let bar = self.map.bars.contains(&a.id()).then(|| (Arc::new(map.clone()), limits));
        let view = a.numbers("View");
        let aspect = a.numbers("DataAspectRatio");
        let mut out = Space {
            view: if view.len() == 2 { [view[0], view[1]] } else { [0.0, 90.0] },
            limits: ["X", "Y", "Z"].map(|d| {
                let v = a.numbers(&format!("{d}Lim"));
                if v.len() == 2 && v[0] < v[1] { [v[0], v[1]] } else { [0.0, 1.0] }
            }),
            ticks: ["X", "Y", "Z"].map(|d| a.ticks(d)),
            log: each(&|d| a.is(&format!("{d}Scale"), "log")),
            reverse: each(&|d| a.is(&format!("{d}Dir"), "reverse")),
            grid: each(&|d| a.is(&format!("{d}Grid"), "on")),
            z_label: a.label("ZLabel"),
            aspect: (a.is("DataAspectRatioMode", "manual") && aspect.len() == 3)
                .then(|| [aspect[0], aspect[1], aspect[2]]),
            meshes: vec![],
            paths: vec![],
            texts: vec![],
            light: None,
            color_bar: bar,
        };
        let colors = Colors { map: &map, limits };
        let mut missing: Vec<String> = Vec::new();
        for Part { object: o, kind, place, name, .. } in all {
            let placed = |mesh| Placed { name: name.clone(), mesh, place };
            // The last path has the name, because the lines of stems come first.
            let moved = |mut all: Vec<Path>| {
                for q in all.iter_mut().flat_map(|p| &mut p.points).filter(|_| kind != "constantline") {
                    *q = place.apply(*q);
                }
                if let Some(p) = all.last_mut() {
                    p.name = name.clone();
                }
                all
            };
            let known = match kind.as_str() {
                "surface" | "patch" | "image" => {
                    self.kept(&o, &kind, &colors).map(|k| out.meshes.push(placed(k.mesh.clone())))
                }
                "contour" => self.kept(&o, &kind, &colors).map(|k| {
                    let (mesh, (paths, texts)) = (k.mesh.clone(), k.lines.clone());
                    if !mesh.triangles.is_empty() {
                        out.meshes.push(placed(mesh));
                    }
                    let first = out.paths.len();
                    out.paths.extend(moved(paths));
                    if o.is("Fill", "on") {
                        out.paths[first..].iter_mut().for_each(|p| p.name.clear());
                    }
                    out.texts.extend(texts.into_iter().map(|t| t.moved(&place)));
                }),
                "line" | "stair" | "scatter" | "stem" | "quiver" | "constantline" => {
                    paths(&o, &kind, &colors, &out.limits).map(|p| out.paths.extend(moved(p)))
                }
                "text" => text(&o).map(|t| out.texts.push(t.moved(&place))),
                "light" => vector(&o.numbers("Position")).map(|p| out.light = Some(place.apply(p))),
                _ => None,
            };
            if known.is_none() && kind != "text" && !missing.contains(&kind) {
                missing.push(kind);
            }
        }
        (out, missing)
    }

    fn kept(&mut self, o: &Object, kind: &str, colors: &Colors<'_>) -> Option<&Kept> {
        let data = ["XData", "YData", "ZData", "CData", "Faces", "Vertices", "FaceVertexCData", "LevelList"];
        let values: Vec<Value> = data.iter().filter_map(|d| o.get(d)).collect();
        let mut key = format!("{:?}{:?}", colors.limits, colors.map);
        for v in &values {
            key += &format!("{:?},{:?};", v.data(), v.dims());
        }
        let more = ["Fill", "Color", "LineColor", "ShowText", "ZLocation", "LevelListMode"];
        let all = ["FaceColor", "EdgeColor", "FaceAlpha", "LineStyle", "LineWidth", "CDataMapping"];
        for p in all.iter().chain(more.iter().filter(|_| kind == "contour")) {
            key += &format!("{:?}{};", o.numbers(p), o.string(p));
        }
        let kept = self.old.remove(&o.id()).filter(|k| k.key == key);
        let kept = match kept {
            Some(k) => k,
            None => {
                let mut lines = Default::default();
                let mesh = match kind {
                    "contour" => contour(o, colors).map(|(mesh, paths, texts)| {
                        lines = (paths, texts);
                        mesh
                    }),
                    "surface" => surface(o, colors),
                    "image" => image(o, colors),
                    _ => patch(o, colors),
                }?;
                Kept { _values: values, key, mesh: Arc::new(mesh), lines }
            }
        };
        Some(self.kept.entry(o.id()).insert_entry(kept).into_mut())
    }
}

fn vector(v: &[f64]) -> Option<[f64; 3]> {
    Some([*v.first()?, *v.get(1)?, v.get(2).copied().unwrap_or(0.0)])
}

fn is_rgb(v: &Value) -> bool {
    let d = v.dims();
    d.len() == 3 && d[2] == 3
}

/// The colors of CData for `count` points; None where the value is NaN.
fn data_colors(o: &Object, name: &str, count: usize, colors: &Colors<'_>) -> Option<Vec<Option<Color>>> {
    let v = o.get(name).filter(Value::is_number)?;
    let d = v.dims();
    let c = v.reals();
    let rgb = is_rgb(&v) || (name == "FaceVertexCData" && d[1] == 3);
    if rgb && c.len() == 3 * count {
        let scale = if v.class().starts_with("uint8") { 1.0 } else { 255.0 };
        let byte = |x: f64| (x * scale).round().clamp(0.0, 255.0) as u8;
        return Some((0..count).map(|k| Some([byte(c[k]), byte(c[k + count]), byte(c[k + 2 * count]), 255])).collect());
    }
    let direct = o.is("CDataMapping", "direct");
    // Integer indices of a direct image start at 0.
    let first = if direct && v.class().starts_with("uint") { 1.0 } else { 0.0 };
    (c.len() == count).then(|| c.into_iter().map(|x| colors.at(x + first, direct)).collect())
}

/// Colors for points from a property such as FaceColor; None when nothing is drawn.
fn paint(o: &Object, property: &str, data: &Option<Vec<Option<Color>>>, count: usize) -> Option<Vec<Option<Color>>> {
    if o.is(property, "none") {
        return None;
    }
    if let Some([r, g, b]) = o.color(property) {
        return Some(vec![Some([r, g, b, 255]); count]);
    }
    data.clone().or_else(|| Some(vec![Some([128, 128, 128, 255]); count]))
}

/// The faces of a surface or an image have four corners; `free` faces can have any shape.
fn finish(
    o: &Object,
    mut points: Vec<[f64; 3]>,
    faces: &[Vec<u32>],
    data: Option<Vec<Option<Color>>>,
    free: bool,
) -> Mesh {
    let n = points.len();
    let flat = !o.is("FaceColor", "interp");
    let alpha = (o.number("FaceAlpha", 1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
    let valid = |k: u32| points[k as usize].iter().all(|x| x.is_finite());
    let face = paint(o, "FaceColor", &data, n);
    let edge = paint(o, "EdgeColor", &data, n).filter(|_| o.style() != LineStyle::None);
    // One face with a last corner of NaN is an open line.
    let line = free && faces.len() == 1 && faces[0].last().is_some_and(|k| !valid(*k));
    // A corner that is not finite separates the parts of a face.
    let parts = |f: &[u32]| -> Vec<Vec<u32>> {
        f.split(|k| !valid(*k)).filter(|p| !p.is_empty()).map(<[u32]>::to_vec).collect()
    };
    let (mut triangles, mut more) = (Vec::new(), polygon::Extra::new(n));
    if let Some(c) = face.as_ref().filter(|_| !line) {
        for f in faces.iter().filter(|f| free || f.iter().all(|k| valid(*k))) {
            let parts = parts(f);
            let Some(first) = parts.first().map(|p| p[0]) else { continue };
            let seen = |k: u32| c[k as usize].is_some();
            if if flat { !seen(first) } else { !parts.iter().flatten().all(|k| seen(*k)) } {
                continue;
            }
            if parts.len() == 1 && (!free || polygon::is_convex(&points, &parts[0])) {
                let f = &parts[0];
                triangles.extend((1..f.len().max(2) - 1).map(|k| [f[0], f[k], f[k + 1]]));
            } else {
                let color = |k: u32| c[if flat { first } else { k } as usize].unwrap_or_default();
                more.add(&points, &parts, &color, &mut triangles);
            }
        }
    }
    let mut edges = Vec::new();
    if edge.is_some() {
        // A missing point of a surface leaves a gap, and a part of a free face is closed.
        let rings = faces.iter().flat_map(|f| if free { parts(f) } else { vec![f.clone()] });
        for p in rings {
            let count = if line { p.len() - 1 } else { p.len() };
            edges.extend((0..count).map(|k| [p[k], p[(k + 1) % p.len()]]).filter(|e| valid(e[0]) && valid(e[1])));
        }
        edges.iter_mut().for_each(|e| e.sort_unstable());
        edges.sort_unstable();
        edges.dedup();
    }
    let fill = |c: Option<Vec<Option<Color>>>, alpha: u8| -> Vec<Color> {
        c.unwrap_or_default().into_iter().map(|c| c.map_or([0; 4], |[r, g, b, _]| [r, g, b, alpha])).collect()
    };
    let mut face = fill(face, alpha);
    face.extend(more.colors.into_iter().map(|[r, g, b, _]| [r, g, b, alpha]));
    points.extend(more.points);
    Mesh {
        points,
        triangles,
        colors: face,
        flat,
        edges,
        edge_colors: fill(edge, 255),
        edge_width: o.number("LineWidth", 0.5) as f32,
    }
}

fn grid_faces(m: usize, n: usize) -> Vec<Vec<u32>> {
    let at = |i: usize, j: usize| (i + j * m) as u32;
    let cell = |(i, j): (usize, usize)| vec![at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
    (0..n.saturating_sub(1)).flat_map(|j| (0..m.saturating_sub(1)).map(move |i| (i, j))).map(cell).collect()
}

fn surface(o: &Object, colors: &Colors<'_>) -> Option<Mesh> {
    let z = o.get("ZData").filter(Value::is_number)?;
    let d = z.dims();
    let (m, n) = (d[0], d[1]);
    let (x, y, z) = (o.numbers("XData"), o.numbers("YData"), z.reals());
    if z.len() != m * n || !(x.len() == m * n || x.len() == n) || !(y.len() == m * n || y.len() == m) {
        return None;
    }
    let point = |k: usize| {
        let (i, j) = (k % m, k / m);
        [if x.len() == m * n { x[k] } else { x[j] }, if y.len() == m * n { y[k] } else { y[i] }, z[k]]
    };
    let data = data_colors(o, "CData", m * n, colors);
    Some(finish(o, (0..m * n).map(point).collect(), &grid_faces(m, n), data, false))
}

/// Each pixel is a cell, and its first corner has its color.
fn image(o: &Object, colors: &Colors<'_>) -> Option<Mesh> {
    let d = o.get("CData")?.dims();
    let (m, n) = (d[0], d[1]);
    if m == 0 || n == 0 {
        return None;
    }
    let c = data_colors(o, "CData", m * n, colors)?;
    let edges = |v: Vec<f64>, n: usize| -> Vec<f64> {
        let (a, b) = (v.first().copied().unwrap_or(1.0), v.last().copied().unwrap_or(n as f64));
        let step = if n > 1 { (b - a) / (n - 1) as f64 } else { 1.0 };
        (0..=n).map(|k| a + (k as f64 - 0.5) * step).collect()
    };
    let (x, y) = (edges(o.numbers("XData"), n), edges(o.numbers("YData"), m));
    let points = x.iter().flat_map(|x| y.iter().map(|y| [*x, *y, 0.0])).collect();
    let mut data = Vec::with_capacity((m + 1) * (n + 1));
    for j in 0..=n {
        data.extend((0..=m).map(|i| if i < m && j < n { c[i + j * m] } else { None }));
    }
    let mut mesh = finish(o, points, &grid_faces(m + 1, n + 1), Some(data), false);
    mesh.edges.clear();
    Some(mesh)
}

fn patch(o: &Object, colors: &Colors<'_>) -> Option<Mesh> {
    let Some(v) = o.get("Vertices").filter(|v| v.is_number() && v.numel() > 0) else {
        return polygons(o, colors);
    };
    let d = v.dims();
    let (count, v) = (d[0], v.reals());
    if d.len() != 2 || !(2..=3).contains(&d[1]) {
        return None;
    }
    let point = |k: usize| [v[k], v[k + count], if d[1] == 3 { v[k + 2 * count] } else { 0.0 }];
    let mut points: Vec<[f64; 3]> = (0..count).map(point).collect();
    let f = o.get("Faces").filter(Value::is_number)?;
    let rows = f.dims()[0];
    let f = f.reals();
    let corner = |r: usize| {
        let row = f[r..].iter().step_by(rows).take_while(|k| !k.is_nan());
        row.map(|k| *k as usize).filter(|k| (1..=count).contains(k)).map(|k| k as u32 - 1).collect::<Vec<u32>>()
    };
    let mut faces: Vec<Vec<u32>> = (0..rows).map(corner).filter(|f| f.len() > 2).collect();
    let find = |n: usize| ["FaceVertexCData", "CData"].iter().find_map(|p| data_colors(o, p, n, colors));
    let mut data = find(count);
    if data.is_none() && faces.len() == rows {
        // One color for each face: each face gets points of its own.
        if let Some(c) = find(rows) {
            let shared = std::mem::take(&mut points);
            let mut all = Vec::new();
            for (f, c) in faces.iter_mut().zip(c) {
                for k in f.iter_mut() {
                    points.push(shared[*k as usize]);
                    all.push(c);
                    *k = points.len() as u32 - 1;
                }
            }
            data = Some(all);
        }
    }
    Some(finish(o, points, &faces, data, true))
}

/// A patch without vertices: each column of the data is a face.
fn polygons(o: &Object, colors: &Colors<'_>) -> Option<Mesh> {
    let d = o.get("XData").filter(Value::is_number)?.dims();
    let [x, y, z] = ["XData", "YData", "ZData"].map(|p| o.numbers(p));
    if x.is_empty() || x.len() != y.len() {
        return None;
    }
    let corners = if d[0] == 1 { x.len() } else { d[0] };
    let points = (0..x.len()).map(|k| [x[k], y[k], z.get(k).copied().unwrap_or(0.0)]).collect::<Vec<_>>();
    let all: Vec<u32> = (0..x.len() as u32).collect();
    let faces: Vec<_> = all.chunks(corners).filter(|f| f.len() > 2).map(<[u32]>::to_vec).collect();
    let data = data_colors(o, "CData", points.len(), colors);
    Some(finish(o, points, &faces, data, true))
}

impl SpaceText {
    fn moved(mut self, place: &Placement) -> Self {
        self.at = place.apply(self.at);
        self.places.iter_mut().for_each(|p| *p = place.apply(*p));
        self
    }
}

fn text(o: &Object) -> Option<SpaceText> {
    let at = vector(&o.numbers("Position"))?;
    Some(SpaceText { at, text: o.text(), color: o.color("Color").unwrap_or([0; 3]), places: vec![] })
}

fn paths(o: &Object, kind: &str, colors: &Colors<'_>, limits: &[[f64; 2]; 3]) -> Option<Vec<Path>> {
    let scatter = kind == "scatter";
    let sizes = o.numbers(if scatter { "SizeData" } else { "MarkerSize" }).into_iter();
    let sizes = sizes.map(|s| if scatter { s.max(0.0).sqrt() } else { s } as f32);
    let mut sizes: Vec<_> = sizes.collect();
    if sizes.is_empty() {
        sizes.push(6.0);
    }
    let filled = o.get("MarkerFaceColor").is_some() && !o.is("MarkerFaceColor", "none");
    let [r, g, b] = ["Color", "CData"].iter().find_map(|p| o.color(p)).unwrap_or([0, 114, 189]);
    let mut path = Path {
        name: String::new(),
        points: vec![],
        colors: vec![[r, g, b, 255]],
        pairs: false,
        style: if scatter { LineStyle::None } else { o.style() },
        width: o.number("LineWidth", 0.5) as f32,
        mark: o.marker().map(|kind| Mark { kind, sizes, filled }),
    };
    if kind == "constantline" {
        let at = o.number("Value", f64::NAN);
        let [x, y, z] = *limits;
        let ends = if o.is("InterceptAxis", "x") { [[at, y[0]], [at, y[1]]] } else { [[x[0], at], [x[1], at]] };
        path.points = ends.map(|p| [p[0], p[1], z[0].clamp(0.0f64.min(z[1]), z[1])]).to_vec();
        path.mark = None;
        return Some(vec![path]);
    }
    let (x, y, z) = (o.numbers("XData"), o.numbers("YData"), o.numbers("ZData"));
    if x.len() != y.len() || !(z.is_empty() || z.len() == x.len()) {
        return None;
    }
    let height = |k: usize| z.get(k).copied().unwrap_or(0.0);
    path.points = (0..x.len()).map(|k| [x[k], y[k], height(k)]).collect();
    match kind {
        "scatter" if x.len() != 1 => {
            if let Some(c) = data_colors(o, "CData", x.len(), colors) {
                path.colors = c.into_iter().map(|c| c.unwrap_or([0; 4])).collect();
            } else if let Some(c) = o.get("CData").filter(|c| c.is_number() && c.numel() == 3 * x.len()) {
                let (c, n) = (c.reals(), x.len());
                let byte = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                path.colors = (0..n).map(|k| [byte(c[k]), byte(c[k + n]), byte(c[k + 2 * n]), 255]).collect();
            }
        }
        "stair" => {
            let corner = |w: &[[f64; 3]]| [w[0], [w[1][0], w[0][1], w[0][2]]];
            path.points = path.points.windows(2).flat_map(corner).chain(path.points.last().copied()).collect();
        }
        "stem" => {
            let base = |p: &[f64; 3]| if z.is_empty() { [p[0], 0.0, 0.0] } else { [p[0], p[1], 0.0] };
            let lines = path.points.iter().flat_map(|p| [base(p), *p]).collect();
            let stems = Path { points: lines, pairs: true, mark: None, name: String::new(), ..path.clone() };
            path.style = LineStyle::None;
            return Some(vec![stems, path]);
        }
        "quiver" => {
            let (u, v, w) = (o.numbers("UData"), o.numbers("VData"), o.numbers("WData"));
            if u.len() != x.len() || v.len() != x.len() || !(w.is_empty() || w.len() == x.len()) {
                return None;
            }
            let ends = path.points.iter().enumerate();
            path.points = ends.flat_map(|(k, p)| arrow(*p, [u[k], v[k], w.get(k).copied().unwrap_or(0.0)])).collect();
            path.pairs = true;
            path.mark = None;
        }
        _ => {}
    }
    Some(vec![path])
}

/// The shaft and the two lines of the head.
fn arrow(p: [f64; 3], d: [f64; 3]) -> [[f64; 3]; 6] {
    let end = [0, 1, 2].map(|k| p[k] + d[k]);
    // A direction at right angles to the arrow, in the horizontal plane if possible.
    let side = if d[0] == 0.0 && d[1] == 0.0 { [d[2], 0.0, 0.0] } else { [-d[1], d[0], 0.0] };
    let head = |s: f64| [0, 1, 2].map(|k| end[k] - 0.25 * d[k] + s * side[k]);
    [p, end, end, head(0.1), end, head(-0.1)]
}
