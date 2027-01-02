// SPDX-License-Identifier: MPL-2.0
use crate::group::{Part, Placement, parts};
use crate::space::{Maps, Meshes, Space, is_space};
use crate::value::{Value, text, texts};
use crate::{Change, Control, Controls, Edge, Kind, Menu, Node, Scroll, Side, Table};
use eigenkleid_sys::*;
use std::{collections::HashMap, ffi::CString, ptr::NonNull, sync::Arc};

pub type Points = Arc<Vec<[f64; 2]>>;

#[derive(Clone, Debug)]
pub struct Figure {
    pub id: usize,
    pub number: i32,
    pub name: String,
    pub title: Label,
    /// Width and height in points.
    pub size: [f32; 2],
    pub axes: Vec<Axes>,
    pub controls: Arc<Controls>,
    pub menus: Vec<Menu>,
    /// The context menus of the figure, its axes and its controls.
    pub contexts: Vec<(u64, Menu)>,
    /// The figure has a window of its own from the start.
    pub window: bool,
    /// The title has the number.
    pub numbered: bool,
    /// None is the white of usual figures.
    pub background: Option<[u8; 3]>,
    /// The program waits for points.
    pub cross: bool,
    pub wants: Wants,
}

/// What the program does with the mouse, the keyboard and the size of a figure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wants {
    pub buttons: bool,
    pub motion: bool,
    pub wheel: bool,
    pub keys: bool,
    pub size: bool,
}

/// How the characters of a text are read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Markup {
    None,
    #[default]
    Tex,
    Latex,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Label {
    pub text: String,
    pub markup: Markup,
}

/// The ticks of the program for its limits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ticks {
    /// The program set the places or the texts.
    pub fixed: bool,
    pub all: Vec<(f64, String)>,
}

/// The ticks between limits, for about this many parts of the axis; a program sees those for 5 parts.
pub fn ticks(limits: [f64; 2], log: bool, parts: f64) -> Vec<f64> {
    let mut v = vec![0.0; 1000];
    let n = unsafe { kreide_ticks(limits.as_ptr(), log.into(), parts, v.as_mut_ptr(), v.len()) };
    v.truncate(n);
    v
}

/// The y-axis on the right side of yyaxis.
#[derive(Clone, Debug, PartialEq)]
pub struct Ruler {
    pub limits: [f64; 2],
    pub ticks: Ticks,
    pub log: bool,
    pub reverse: bool,
    pub label: Label,
    pub color: [u8; 3],
    /// The properties of the axes are for this side.
    pub active: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Axes {
    pub id: usize,
    /// Left, bottom, width and height as parts of the figure.
    pub position: [f32; 4],
    /// The position includes the labels, because a grid gives it.
    pub labels_inside: bool,
    /// The part of the figure where the axes can be seen, when a container cuts them.
    pub clip: Option<[f32; 4]>,
    pub title: Label,
    pub labels: [Label; 2],
    /// Limits to show; None when only the user interface can find them.
    pub limits: [Option<[f64; 2]>; 2],
    pub ticks: [Ticks; 2],
    /// The limits do not follow the data.
    pub manual: [bool; 2],
    pub log: [bool; 2],
    pub reverse: [bool; 2],
    pub grid: [bool; 2],
    pub visible: bool,
    /// The items with `right` have this scale; the other values for y are then those of the left side.
    pub right: Option<Ruler>,
    /// The color of the left y-axis, only with a right one.
    pub left_color: Option<[u8; 3]>,
    pub legend: Option<Markup>,
    pub equal: bool,
    pub items: Vec<Item>,
    /// Present when the axes need the 3-D renderer; `items` is then empty.
    pub space: Option<Arc<Space>>,
    /// Types of objects that cannot be drawn yet.
    pub missing: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineStyle {
    None,
    Solid,
    Dashed,
    Dotted,
    DashDot,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: usize,
    pub name: String,
    pub color: [u8; 3],
    pub style: LineStyle,
    pub width: f32,
    /// The marker character, for example 'o'.
    pub marker: Option<char>,
    pub marker_size: f32,
    pub filled: bool,
    pub right: bool,
    pub shape: Shape,
}

#[derive(Clone, Debug)]
pub enum Shape {
    Line(Points),
    Stem(Points),
    /// The parts of an area without gaps, with x, the lower and the upper y.
    Area {
        parts: Vec<Vec<[f64; 3]>>,
        alpha: f32,
        edge: Option<[u8; 3]>,
    },
    Bars {
        points: Points,
        width: f64,
        horizontal: bool,
        /// Where stacked bars start; bars side by side start at 0.
        base: Option<Vec<f64>>,
    },
    Errors {
        points: Points,
        below: Vec<f64>,
        above: Vec<f64>,
        left: Vec<f64>,
        right: Vec<f64>,
    },
    Vertical(f64),
    Horizontal(f64),
    /// Bars or an area that a transform moved.
    Faces {
        faces: Vec<[[f64; 2]; 4]>,
        alpha: f32,
    },
    Text {
        at: [f64; 2],
        text: Label,
    },
}

pub(crate) struct Object(NonNull<kreide_object>);

impl Drop for Object {
    fn drop(&mut self) {
        unsafe { kreide_object_free(self.0.as_ptr()) }
    }
}
impl Object {
    pub fn new(p: *mut kreide_object) -> Option<Self> {
        NonNull::new(p).map(Self)
    }
    pub fn id(&self) -> usize {
        unsafe { kreide_object_id(self.0.as_ptr()) as usize }
    }
    pub fn side(&self) -> i32 {
        unsafe { kreide_object_side(self.0.as_ptr()) }
    }
    /// A value of the side of yyaxis that is not active.
    fn other(&self, which: usize) -> Option<Value> {
        Value::new(unsafe { kreide_side_value(self.0.as_ptr(), which) })
    }
    /// The label of the y-axis on that side.
    pub fn other_label(&self) -> Option<Object> {
        self.other(8).and_then(|v| Object::new(unsafe { kreide_value_object(v.raw()) }))
    }
    /// Both y-axes, left and right.
    pub fn rulers(&self) -> Option<[Ruler; 2]> {
        let side = self.side();
        let text = |k| self.other(k).map(|v| lines(&v)).unwrap_or_default();
        let color = self.other(6)?.reals();
        let mut limits = [0.0, 1.0];
        unsafe { kreide_side_limits(self.0.as_ptr(), limits.as_mut_ptr()) };
        let mut ticks = Ticks { fixed: text(13) == "manual" || text(14) == "manual", all: vec![] };
        if ticks.fixed {
            let own = self.other(1).filter(|_| text(13) == "manual").map(|v| v.reals());
            let labels = (text(14) == "manual").then(|| text(2));
            let mut labels = labels.iter().flat_map(|t| t.split('\n'));
            let places = own.unwrap_or_else(|| crate::ticks(limits, text(4) == "log", 5.0));
            ticks.all = places.into_iter().map(|t| (t, labels.next().map_or(t.to_string(), str::to_owned))).collect();
        }
        let other = Ruler {
            limits,
            ticks,
            log: text(4) == "log",
            reverse: text(5) == "reverse",
            label: self.other_label().map(|o| o.text()).unwrap_or_default(),
            color: std::array::from_fn(|k| (color.get(k).copied().unwrap_or(0.0) * 255.0).round() as u8),
            active: false,
        };
        let own = Ruler {
            limits: self.numbers("YLim").try_into().ok()?,
            ticks: self.ticks("Y"),
            log: self.is("YScale", "log"),
            reverse: self.is("YDir", "reverse"),
            label: self.label("YLabel"),
            color: self.color("YColor").unwrap_or_default(),
            active: true,
        };
        Some(if side == 2 { [other, own] } else { [own, other] })
    }
    pub fn ticks(&self, axis: &str) -> Ticks {
        let name = |rest: &str| format!("{axis}Tick{rest}");
        let labels = self.string(&name("Label"));
        let mut labels = labels.split('\n');
        let text = |t| (t, labels.next().unwrap_or("").to_owned());
        let fixed = ["Mode", "LabelMode"].iter().any(|m| self.is(&name(m), "manual"));
        Ticks { fixed, all: self.numbers(&name("")).into_iter().map(text).collect() }
    }
    pub fn kind(&self) -> String {
        text(|f, u| unsafe { kreide_object_type(self.0.as_ptr(), f, u) })
    }
    pub fn children(&self) -> impl Iterator<Item = Object> {
        let n = unsafe { kreide_object_children(self.0.as_ptr()) };
        (0..n).filter_map(|k| Object::new(unsafe { kreide_object_child(self.0.as_ptr(), k) }))
    }
    pub fn get(&self, property: &str) -> Option<Value> {
        let name = CString::new(property).ok()?;
        Value::new(unsafe { kreide_object_get(self.0.as_ptr(), name.as_ptr()) })
    }
    pub fn numbers(&self, property: &str) -> Vec<f64> {
        self.get(property).filter(Value::is_number).map(|v| v.reals()).unwrap_or_default()
    }
    pub fn number(&self, property: &str, otherwise: f64) -> f64 {
        self.numbers(property).first().copied().unwrap_or(otherwise)
    }
    /// A char array, or the lines of a cell array.
    pub fn string(&self, property: &str) -> String {
        self.get(property).map(|v| lines(&v)).unwrap_or_default()
    }
    pub fn is(&self, property: &str, value: &str) -> bool {
        self.string(property).eq_ignore_ascii_case(value)
    }
    /// The property has a value that is not empty.
    pub fn has(&self, property: &str) -> bool {
        self.get(property).is_some_and(|v| v.numel() > 0)
    }
    pub fn object(&self, property: &str) -> Option<Object> {
        self.get(property).and_then(|v| Object::new(unsafe { kreide_value_object(v.raw()) }))
    }
    fn view(&self) -> kreide_view {
        let mut v = kreide_view::default();
        unsafe { kreide_object_view(self.0.as_ptr(), &mut v) };
        v
    }
    fn words(&self, which: std::ffi::c_int) -> Vec<String> {
        texts(|f, u| unsafe { kreide_object_words(self.0.as_ptr(), which, f, u) })
    }
    fn nodes(&self, depth: usize, all: &mut Vec<Node>) {
        for c in self.children().filter(|c| c.kind() == "uitreenode") {
            let v = c.view();
            let text = c.words(KREIDE_TEXT).concat();
            let leaf = !c.children().any(|c| c.kind() == "uitreenode");
            all.push(Node { id: c.id() as u64, text, depth, on: v.on != 0, open: v.open != 0, leaf });
            if v.open != 0 {
                c.nodes(depth + 1, all);
            }
        }
    }
    fn menu(&self) -> Menu {
        let shown = |c: &Object| c.kind() == "uimenu" && !c.is("Visible", "off");
        Menu {
            id: self.id() as u64,
            text: plain(&self.string("Text")),
            checked: self.is("Checked", "on"),
            separator: self.is("Separator", "on"),
            enabled: !self.is("Enable", "off"),
            shortcut: self.string("Accelerator"),
            items: self.children().filter(shown).map(|c| c.menu()).collect(),
        }
    }
    pub fn style(&self) -> LineStyle {
        match self.string("LineStyle").as_str() {
            "none" => LineStyle::None,
            "--" => LineStyle::Dashed,
            ":" => LineStyle::Dotted,
            "-." => LineStyle::DashDot,
            _ => LineStyle::Solid,
        }
    }
    pub fn marker(&self) -> Option<char> {
        self.string("Marker").chars().next().filter(|_| !self.is("Marker", "none"))
    }
    pub fn markup(&self) -> Markup {
        match self.string("Interpreter").to_lowercase().as_str() {
            "none" => Markup::None,
            "latex" => Markup::Latex,
            _ => Markup::Tex,
        }
    }
    pub fn text(&self) -> Label {
        Label { text: self.string("String"), markup: self.markup() }
    }
    /// The text of a label object such as the title.
    pub fn label(&self, property: &str) -> Label {
        self.object(property).map(|o| o.text()).unwrap_or_default()
    }
    pub fn find(&self, id: usize) -> Option<Object> {
        self.children().find_map(|c| if c.id() == id { Some(c) } else { c.find(id) })
    }
    pub fn set(&self, property: &str, v: &[f64]) {
        if let Ok(p) = CString::new(property) {
            unsafe { kreide_object_set(self.0.as_ptr(), p.as_ptr(), v.as_ptr(), v.len()) }
        }
    }
    /// Sets only the properties that differ, because each one stops the automatic value.
    pub fn adjust(&self, c: &Change) {
        if self.numbers("View") != c.view {
            self.set("View", &c.view);
        }
        for (name, limits) in ["XLim", "YLim"].into_iter().zip(c.limits) {
            match limits {
                Some(l) if self.numbers(name) != l => self.set(name, &l),
                Some(_) => {}
                None => {
                    let mode = CString::new(format!("{name}Mode")).unwrap_or_default();
                    unsafe { kreide_object_set_text(self.0.as_ptr(), mode.as_ptr(), c"auto".as_ptr()) }
                }
            }
        }
    }
    pub fn color(&self, property: &str) -> Option<[u8; 3]> {
        let v = self.get(property)?;
        if v.is_number() {
            let c = v.reals();
            return (c.len() == 3).then(|| [0, 1, 2].map(|k| (c[k].clamp(0.0, 1.0) * 255.0).round() as u8));
        }
        Some(match lines(&v).to_lowercase().as_str() {
            "r" | "red" => [255, 0, 0],
            "g" | "green" => [0, 255, 0],
            "b" | "blue" => [0, 0, 255],
            "c" | "cyan" => [0, 255, 255],
            "m" | "magenta" => [255, 0, 255],
            "y" | "yellow" => [255, 255, 0],
            "k" | "black" => [0, 0, 0],
            "w" | "white" => [255, 255, 255],
            _ => return None,
        })
    }
}

pub(crate) fn lines(v: &Value) -> String {
    match v.kind() {
        KREIDE_CELL => (0..v.numel()).filter_map(|k| v.cell(k)).map(|c| c.text()).collect::<Vec<_>>().join("\n"),
        KREIDE_CHAR => v.text(),
        _ if v.class() == "string" => v.text(),
        _ => String::new(),
    }
}

/// The text of a menu without the mark of its key.
fn plain(text: &str) -> String {
    text.replace("&&", "\0").replace('&', "").replace('\0', "&")
}

fn has_shortcut(m: &Menu) -> bool {
    !m.shortcut.is_empty() || m.items.iter().any(has_shortcut)
}

fn rgb(c: [f64; 3]) -> [u8; 3] {
    c.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// The color that figures and controls have when the program sets none.
const USUAL: [u8; 3] = [240; 3];

/// The most cells of a table that the window gets.
const MOST_CELLS: usize = 200_000;

/// Pixels for the titles of tabs, as in Eigenkleid.
const STRIP: [f64; 2] = [100.0, 24.0];

/// A control for the window; None for objects that are none.
fn control(o: &Object, v: &kreide_view, height: f64, tables: &mut Tables) -> Option<Control> {
    let on = v.on != 0;
    let selected = || o.words(KREIDE_SELECTED).iter().filter_map(|k| k.parse::<usize>().ok()?.checked_sub(1)).collect();
    // The values of ui::View::Kind.
    let edge = || match o.string("TabLocation").as_str() {
        "bottom" => Edge::Bottom,
        "left" => Edge::Left,
        "right" => Edge::Right,
        _ => Edge::Top,
    };
    let member = matches!(o.kind().as_str(), "uiradiobutton" | "uitogglebutton");
    let kind = match v.kind {
        2 | 4 if member => Kind::Member { on, round: v.kind == 4 },
        1 => Kind::Button,
        2 => Kind::Toggle(on),
        3 => Kind::Check(on),
        4 => Kind::Radio(on),
        5 | 6 => Kind::Edit { lines: v.multiline != 0, editable: v.editable != 0, follow: o.has("ValueChangingFcn") },
        7 => Kind::Label,
        8 => Kind::Slider { value: v.value, range: [v.minimum, v.maximum], step: v.step },
        9 => Kind::List { items: o.words(KREIDE_ITEMS), selected: selected(), many: v.multiple != 0 },
        10 => Kind::Popup { items: o.words(KREIDE_ITEMS), selected: selected().first().copied() },
        11 => Kind::Panel(v.border != 0),
        13 => {
            Kind::Spinner { value: v.value, range: [v.minimum, v.maximum], step: v.step[0], editable: v.editable != 0 }
        }
        14 => Kind::Table(tables.get(o)),
        15 => Kind::Tabs { items: o.words(KREIDE_ITEMS), selected: selected().first().copied(), edge: edge() },
        16 => Kind::Panel(false),
        17 => {
            let mut nodes = Vec::new();
            o.nodes(0, &mut nodes);
            Kind::Tree { nodes, many: v.multiple != 0 }
        }
        _ => return None,
    };
    let [mut x, mut y, mut w, mut h] = v.area;
    // A page has its title in the strip, and the group draws only the strip.
    if let Kind::Tabs { edge, .. } = &kind {
        let strip = [STRIP[0].min(w), STRIP[1].min(h)];
        match edge {
            Edge::Top => (y, h) = (y + h - strip[1], strip[1]),
            Edge::Bottom => h = strip[1],
            Edge::Left => w = strip[0],
            Edge::Right => (x, w) = (x + w - strip[0], strip[0]),
        }
    }
    let plain = v.transparent != 0 || matches!(kind, Kind::Member { round: true, .. });
    let background = (!plain).then(|| rgb(v.background));
    Some(Control {
        id: o.id() as u64,
        area: [x, height - y - h, w, h].map(|x| x as f32),
        clip: None,
        text: if v.kind == 16 { String::new() } else { o.words(KREIDE_TEXT).concat() },
        tip: o.words(KREIDE_TIP).concat(),
        enabled: v.enabled != 0,
        color: Some(rgb(v.color)),
        background: background.filter(|b| *b != USUAL || matches!(kind, Kind::Panel(_))),
        font_size: v.font as f32,
        align: [Side::Left, Side::Center, Side::Right][v.align.clamp(0, 2) as usize],
        kind,
    })
}

/// The tables that did not change are not read again.
#[derive(Default)]
struct Tables {
    old: HashMap<usize, (u64, Arc<Table>)>,
    kept: HashMap<usize, (u64, Arc<Table>)>,
}

impl Tables {
    fn get(&mut self, o: &Object) -> Arc<Table> {
        let revision = unsafe { kreide_object_revision(o.0.as_ptr()) };
        let known = self.old.remove(&o.id()).filter(|(r, _)| *r == revision).map(|(_, t)| t);
        let read =
            || Arc::new(Table::read(texts(|f, u| unsafe { kreide_object_table(o.0.as_ptr(), MOST_CELLS, f, u) })));
        let table = known.unwrap_or_else(read);
        self.kept.insert(o.id(), (revision, table.clone()));
        table
    }
}

/// The parts of a figure while they are collected.
#[derive(Default)]
struct Parts {
    size: [f64; 2],
    axes: Vec<Axes>,
    legend: Vec<(usize, Markup)>,
    controls: Vec<Control>,
    menus: Vec<Menu>,
    contexts: Vec<(u64, Menu)>,
    scrolls: Vec<Scroll>,
    /// The container that cuts the next objects.
    clip: Option<[f32; 4]>,
}

impl Parts {
    /// Notes the scroll bars of a container, and cuts the objects in it.
    fn enter(&mut self, o: &Object) {
        let mut s = kreide_scroll::default();
        if unsafe { kreide_object_scroll(o.0.as_ptr(), &mut s) } == 0 {
            return;
        }
        let [x, y, w, h] = s.shown;
        let area = [x, self.size[1] - y - h, w, h].map(|x| x as f32);
        self.scrolls.push(Scroll { id: o.id() as u64, area, whole: s.whole, at: s.at });
        self.clip = Some(self.clip.map_or(area, |[a, b, c, d]| {
            let (left, top) = (a.max(area[0]), b.max(area[1]));
            let (right, bottom) = ((a + c).min(area[0] + area[2]), (b + d).min(area[1] + area[3]));
            [left, top, (right - left).max(0.0), (bottom - top).max(0.0)]
        }));
    }
    fn context(&mut self, o: &Object) {
        let menu = o.object("ContextMenu").filter(|m| m.kind() == "uicontextmenu");
        self.contexts.extend(menu.map(|m| (o.id() as u64, m.menu())));
    }
}

type Entry = (Value, Value, Points);

/// Makes snapshots of the figures; points are converted again only when their data changed.
#[derive(Default)]
pub(crate) struct Snapshots {
    points: HashMap<usize, Entry>,
    tables: Tables,
    meshes: Meshes,
}

impl Snapshots {
    /// The visible figures, and the one with the given id.
    pub fn take(&mut self, engine: *mut kreide_engine, done: u64, also: Option<usize>) -> Vec<Figure> {
        let mut old = std::mem::take(&mut self.points);
        self.meshes.begin(engine);
        let Some(root) = Object::new(unsafe { kreide_root(engine) }) else { return Vec::new() };
        // A figure that stands for a dialog has nothing to draw.
        let shown = |f: &Object| also == Some(f.id()) || !(f.is("Visible", "off") || f.is("Dialog", "on"));
        let figures = root.children().filter(|f| f.kind() == "figure" && shown(f));
        let mut out: Vec<Figure> = figures.map(|f| self.figure(&f, done, &mut old)).collect();
        out.sort_by_key(|f| (f.number, f.id));
        self.meshes.end();
        self.tables.old = std::mem::take(&mut self.tables.kept);
        out
    }
    fn figure(&mut self, f: &Object, done: u64, old: &mut HashMap<usize, Entry>) -> Figure {
        let [_, _, width, height] = f.view().area;
        let size = if width >= 1.0 && height >= 1.0 { [width, height] } else { [560.0, 420.0] };
        let mut parts = Parts { size, ..Default::default() };
        parts.context(f);
        parts.enter(f);
        self.meshes.map = Maps::of(f);
        self.collect(f, old, &mut parts);
        let Parts { mut axes, legend, controls, menus, contexts, scrolls, .. } = parts;
        for a in &mut axes {
            a.legend = legend.iter().find(|(id, _)| *id == a.id).map(|(_, m)| *m);
        }
        let size = size.map(|x| x as f32);
        // The figures of uifigure have no number, and their pixels are those of a window.
        let window = f.is("AutoResizeChildren", "on") || f.is("Tag", "TMWWaitbar");
        let any = |names: &[&str]| names.iter().any(|n| f.has(n));
        let wants = Wants {
            buttons: any(&["WindowButtonDownFcn", "WindowButtonMotionFcn", "ButtonDownFcn"]),
            motion: any(&["WindowButtonMotionFcn"]),
            wheel: any(&["WindowScrollWheelFcn"]),
            keys: any(&["KeyPressFcn", "WindowKeyPressFcn", "KeyReleaseFcn", "WindowKeyReleaseFcn"])
                || menus.iter().any(has_shortcut),
            size: any(&["SizeChangedFcn"]) || !controls.is_empty(),
        };
        Figure {
            id: f.id(),
            number: unsafe { kreide_object_number(f.0.as_ptr()) },
            name: f.string("Name"),
            title: f.children().find(|c| c.kind() == "subplottext").map(|c| c.text()).unwrap_or_default(),
            size,
            axes,
            controls: Arc::new(Controls { size, items: controls, scrolls, done }),
            menus,
            contexts,
            window,
            numbered: !f.is("NumberTitle", "off"),
            background: f.color("Color").filter(|c| window || *c != USUAL),
            cross: f.is("Pointer", "crosshair"),
            wants,
        }
    }
    fn collect(&mut self, o: &Object, old: &mut HashMap<usize, Entry>, parts: &mut Parts) {
        for c in o.children() {
            match c.kind().as_str() {
                "axes" => {
                    let a = self.axes(&c, parts.size, old);
                    parts.axes.push(Axes { clip: parts.clip, ..a });
                    parts.context(&c);
                }
                "legend" if !c.is("Visible", "off") => parts.legend.extend(
                    c.get("Axes")
                        .and_then(|v| Object::new(unsafe { kreide_value_object(v.raw()) }))
                        .map(|a| (a.id(), c.markup())),
                ),
                "tiledlayout" => self.collect(&c, old, parts),
                "uimenu" if !c.is("Visible", "off") => parts.menus.push(c.menu()),
                kind if kind.starts_with("ui") && kind != "uimenu" => {
                    let v = c.view();
                    if v.kind == 0 || v.visible == 0 {
                        continue;
                    }
                    let made = control(&c, &v, parts.size[1], &mut self.tables);
                    parts.controls.extend(made.map(|c| Control { clip: parts.clip, ..c }));
                    parts.context(&c);
                    // Panels, grids, groups of tabs and their pages.
                    if matches!(v.kind, 11 | 12 | 15 | 16) {
                        let outer = parts.clip;
                        if v.kind != 15 {
                            parts.enter(&c);
                        }
                        self.collect(&c, old, parts);
                        parts.clip = outer;
                    }
                }
                _ => {}
            }
        }
    }
    fn axes(&mut self, a: &Object, size: [f64; 2], old: &mut HashMap<usize, Entry>) -> Axes {
        let per_axis = |f: &dyn Fn(&str) -> bool| [f("X"), f("Y")];
        let limits = ["X", "Y"].map(|d| {
            let v = a.numbers(&format!("{d}Lim"));
            (v.len() == 2 && v[0] < v[1]).then(|| [v[0], v[1]])
        });
        let manual = ["XLimMode", "YLimMode"].map(|m| a.is(m, "manual"));
        let [x, y, w, h] = a.view().area;
        let [x, y, w, h] = [x / size[0], y / size[1], w / size[0], h / size[1]].map(|x| x as f32);
        let mut out = Axes {
            id: a.id(),
            labels_inside: a.object("Parent").is_some_and(|p| p.kind() == "uigridlayout"),
            position: if w > 0.0 && h > 0.0 { [x, y, w, h] } else { [0.13, 0.11, 0.775, 0.815] },
            title: a.label("Title"),
            labels: [a.label("XLabel"), a.label("YLabel")],
            limits,
            ticks: ["X", "Y"].map(|d| a.ticks(d)),
            manual,
            log: per_axis(&|d| a.is(&format!("{d}Scale"), "log")),
            reverse: per_axis(&|d| a.is(&format!("{d}Dir"), "reverse")),
            grid: per_axis(&|d| a.is(&format!("{d}Grid"), "on")),
            visible: !a.is("Visible", "off"),
            equal: a.is("DataAspectRatioMode", "manual") && {
                let r = a.numbers("DataAspectRatio");
                r.len() == 3 && r[0] == r[1]
            },
            ..Default::default()
        };
        let all = parts(a);
        if is_space(a, &all) {
            let (space, missing) = self.meshes.space(a, all);
            (out.space, out.missing) = (Some(Arc::new(space)), missing);
            return out;
        }
        let bars = |p: &&Part| matches!(p.kind.as_str(), "bar" | "histogram");
        let alone = |p: &&Part| bars(p) && !p.object.is("BarLayout", "stacked");
        let groups: Vec<_> = all.iter().filter(alone).map(|p| (p.object.id(), (p.place, p.side))).collect();
        let rulers = a.rulers();
        let (mut tops, mut heights) = (Vec::new(), Vec::<((Placement, i32), Heights)>::new());
        for Part { object: c, kind, place, name, side } in all {
            let Some(mut item) = self.item(&c, &kind, old) else {
                if kind != "text" && !out.missing.contains(&kind) {
                    out.missing.push(kind);
                }
                continue;
            };
            item.name = name;
            item.right = rulers.is_some() && side == 2;
            if let Shape::Bars { points, base: Some(base), .. } = &mut item.shape {
                stack(&mut tops, (place, side), points, base);
            }
            if let Shape::Area { parts, .. } = &mut item.shape {
                let key = (place, side);
                let at = heights.iter().position(|h| h.0 == key).unwrap_or(heights.len());
                if at == heights.len() {
                    heights.push((key, Heights::new()));
                }
                let tops = &mut heights[at].1;
                *parts = self.points(&c, old).map_or(vec![], |p| layer(&p, c.number("BaseValue", 0.0), tops));
            }
            if out.log != [false; 2] && matches!(item.shape, Shape::Bars { .. }) {
                out.missing.push(format!("{kind} with a logarithmic axis"));
                continue;
            }
            if place.is_unit() && !item.right {
                out.items.push(item);
            } else {
                let mut near = groups.iter().filter(|g| g.1 == (place, side));
                let count = near.clone().count();
                out.items.extend(moved(item, &place, (near.position(|g| g.0 == c.id()).unwrap_or(0), count)));
            }
        }
        if let Some([left, right]) = rulers {
            (out.limits[1], out.log[1], out.reverse[1]) = (Some(left.limits), left.log, left.reverse);
            (out.labels[1], out.left_color, out.right) = (left.label, Some(left.color), Some(right));
            out.ticks[1] = left.ticks;
        }
        out
    }
    fn points(&mut self, o: &Object, old: &mut HashMap<usize, Entry>) -> Option<Points> {
        let (x, y) = (o.get("XData")?, o.get("YData")?);
        let key = (x.data(), y.data(), x.numel(), y.numel());
        let kept = old.remove(&o.id()).filter(|(a, b, _)| (a.data(), b.data(), a.numel(), b.numel()) == key);
        let p = match kept {
            Some((_, _, p)) if key.0 != 0 && key.1 != 0 => p,
            _ if x.is_number() && y.is_number() => {
                Arc::new(x.reals().into_iter().zip(y.reals()).map(|(x, y)| [x, y]).collect())
            }
            _ => return None,
        };
        self.points.insert(o.id(), (x, y, p.clone()));
        Some(p)
    }
    fn item(&mut self, o: &Object, kind: &str, old: &mut HashMap<usize, Entry>) -> Option<Item> {
        if !o.numbers("ZData").is_empty() {
            return None;
        }
        let shape = match kind {
            "line" => Shape::Line(self.points(o, old)?),
            "scatter" => Shape::Line(self.points(o, old)?),
            "stair" => Shape::Line(Arc::new(steps(&self.points(o, old)?))),
            "stem" => Shape::Stem(self.points(o, old)?),
            "area" => {
                let edge = o.color("EdgeColor").or((!o.is("EdgeColor", "none")).then_some([0; 3]));
                Shape::Area {
                    parts: vec![],
                    alpha: if o.is("FaceColor", "none") {
                        0.0
                    } else {
                        o.number("FaceAlpha", 1.0).clamp(0.0, 1.0) as f32
                    },
                    edge: edge.filter(|_| o.style() != LineStyle::None),
                }
            }
            "errorbar" => Shape::Errors {
                points: self.points(o, old)?,
                below: o.numbers("YNegativeDelta"),
                above: o.numbers("YPositiveDelta"),
                left: o.numbers("XNegativeDelta"),
                right: o.numbers("XPositiveDelta"),
            },
            "bar" => {
                let points = self.points(o, old)?;
                let gap = points.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).filter(|d| *d > 0.0);
                Shape::Bars {
                    width: o.number("BarWidth", 0.8) * gap.reduce(f64::min).unwrap_or(1.0),
                    points,
                    horizontal: o.is("Horizontal", "on"),
                    base: o.is("BarLayout", "stacked").then(Vec::new),
                }
            }
            "histogram" => {
                let (e, n) = (o.numbers("BinEdges"), o.numbers("Values"));
                let points = e.windows(2).zip(n).map(|(w, n)| [(w[0] + w[1]) / 2.0, n]).collect();
                Shape::Bars {
                    width: e.windows(2).map(|w| w[1] - w[0]).reduce(f64::min)?,
                    points: Arc::new(points),
                    horizontal: false,
                    base: None,
                }
            }
            "constantline" => {
                let at = o.number("Value", f64::NAN);
                if o.is("InterceptAxis", "x") { Shape::Vertical(at) } else { Shape::Horizontal(at) }
            }
            "text" => {
                let p = o.numbers("Position");
                let at = [*p.first()?, *p.get(1)?];
                Shape::Text { at, text: o.text() }
            }
            _ => return None,
        };
        let scatter = kind == "scatter";
        let size = if scatter { o.number("SizeData", 36.0).max(0.0).sqrt() } else { o.number("MarkerSize", 6.0) };
        Some(Item {
            id: o.id(),
            name: String::new(),
            color: ["FaceColor", "Color", "CData"].iter().find_map(|p| o.color(p)).unwrap_or([0, 114, 189]),
            style: if scatter { LineStyle::None } else { o.style() },
            width: o.number("LineWidth", 0.5) as f32,
            marker: o.marker(),
            marker_size: size as f32,
            filled: o.get("MarkerFaceColor").is_some() && !o.is("MarkerFaceColor", "none"),
            right: false,
            shape,
        })
    }
}

/// The upper sides of the areas below, at each x; the number counts the points with the same x.
type Heights = HashMap<(u64, usize), f64>;

/// An area on top of the earlier ones of the same place.
fn layer(points: &[[f64; 2]], base: f64, tops: &mut Heights) -> Vec<Vec<[f64; 3]>> {
    let mut same = HashMap::new();
    let mut parts: Vec<Vec<[f64; 3]>> = vec![vec![]];
    for [x, y] in points {
        let count: &mut usize = same.entry(x.to_bits()).or_default();
        let top = tops.entry((x.to_bits(), *count)).or_insert(base);
        *count += 1;
        let low = *top;
        *top += y;
        if ![*x, *top].iter().all(|v| v.is_finite()) {
            parts.push(vec![]);
            continue;
        }
        let Some(part) = parts.last_mut() else { continue };
        if let Some([a, l, h]) = part.last().copied()
            && (h - l) * y < 0.0
        {
            let t = (h - l) / (h - l - y);
            let middle = l + t * (low - l);
            part.push([a + t * (x - a), middle, middle]);
        }
        part.push([*x, low, *top]);
    }
    parts.retain(|p| p.len() > 1);
    parts
}

/// The border of a part of an area.
pub fn outline(part: &[[f64; 3]]) -> Vec<[f64; 2]> {
    let upper = part.iter().map(|q| [q[0], q[2]]);
    let lower = part.iter().rev().map(|q| [q[0], q[1]]);
    upper.chain(lower).chain(part.first().map(|q| [q[0], q[2]])).collect()
}

type Tops = Vec<((Placement, i32), [HashMap<u64, f64>; 2])>;

/// Sets where the bars start, on the earlier bars of the same place with the same sign.
fn stack(tops: &mut Tops, key: (Placement, i32), points: &[[f64; 2]], base: &mut Vec<f64>) {
    if !tops.iter().any(|t| t.0 == key) {
        tops.push((key, Default::default()));
    }
    let Some((_, tops)) = tops.iter_mut().find(|t| t.0 == key) else { return };
    base.extend(points.iter().map(|[x, y]| {
        let top = tops[usize::from(*y < 0.0)].entry(x.to_bits()).or_default();
        let start = *top;
        *top += if y.is_finite() { *y } else { 0.0 };
        start
    }));
}

/// The items for an object below a transform, or on the right side. `group` is the place among bars side by side, and their number.
fn moved(i: Item, place: &Placement, group: (usize, usize)) -> Vec<Item> {
    let line = |p: &[[f64; 2]]| Shape::Line(Arc::new(p.iter().map(|q| place.flat(*q)).collect()));
    let faces = |f: Vec<[[f64; 2]; 4]>| f.into_iter().map(|f| f.map(|q| place.flat(q))).collect();
    // Lines with a gap after each one.
    let pairs = |p: &mut dyn Iterator<Item = [[f64; 2]; 2]>| {
        line(&p.flat_map(|[a, b]| [a, b, [f64::NAN; 2]]).collect::<Vec<_>>())
    };
    let plain = Item { name: String::new(), marker: None, ..i.clone() };
    match &i.shape {
        Shape::Line(p) => vec![Item { shape: line(p), ..i }],
        Shape::Stem(p) => vec![
            Item { shape: pairs(&mut p.iter().map(|q| [[q[0], 0.0], *q])), ..plain },
            Item { shape: line(p), style: LineStyle::None, ..i },
        ],
        Shape::Area { parts, alpha, edge } => {
            let quad =
                |w: &[[f64; 3]]| [[w[0][0], w[0][1]], [w[0][0], w[0][2]], [w[1][0], w[1][2]], [w[1][0], w[1][1]]];
            let all = faces(parts.iter().flat_map(|p| p.windows(2)).map(quad).collect());
            let face = Item { shape: Shape::Faces { faces: all, alpha: *alpha }, marker: None, ..i.clone() };
            let borders = parts.iter().flat_map(|p| outline(p).into_iter().chain([[f64::NAN; 2]])).collect::<Vec<_>>();
            let edge = edge.map(|color| Item { shape: line(&borders), color, ..plain });
            [Some(face), edge].into_iter().flatten().collect()
        }
        Shape::Bars { points, width, horizontal, base } => {
            let group = if base.is_some() { (0, 1) } else { group };
            let part = width / group.1.max(1) as f64;
            let shift = (group.0 as f64 - (group.1.max(1) - 1) as f64 / 2.0) * part;
            let bar = |(k, q): (usize, &[f64; 2])| {
                let low = base.as_ref().map_or(0.0, |b| b[k]);
                let (l, r) = (q[0] + shift - part / 2.0, q[0] + shift + part / 2.0);
                [[l, low], [l, low + q[1]], [r, low + q[1]], [r, low]]
                    .map(|[x, y]| if *horizontal { [y, x] } else { [x, y] })
            };
            let all = points.iter().enumerate().filter(|(_, q)| q[1].is_finite()).map(bar).collect();
            vec![Item { shape: Shape::Faces { faces: faces(all), alpha: 1.0 }, ..i }]
        }
        Shape::Errors { points, below, above, left, right } => {
            let bars = pairs(&mut error_bars(points, [left, right, below, above]).into_iter());
            vec![Item { shape: bars, style: LineStyle::Solid, ..plain }, Item { shape: line(points), ..i }]
        }
        Shape::Text { at, text } => {
            vec![Item { shape: Shape::Text { at: place.flat(*at), text: text.clone() }, ..i }]
        }
        // Constant lines go through the whole axes.
        Shape::Vertical(_) | Shape::Horizontal(_) | Shape::Faces { .. } => vec![i],
    }
}

/// The lines of error bars from the lengths to the left, to the right, down and up.
pub fn error_bars(points: &[[f64; 2]], lengths: [&[f64]; 4]) -> Vec<[[f64; 2]; 2]> {
    let at = |v: usize, k: usize| lengths[v].get(k).copied().unwrap_or(0.0);
    let bar = |(k, [x, y]): (usize, &[f64; 2])| {
        [[[x - at(0, k), *y], [x + at(1, k), *y]], [[*x, y - at(2, k)], [*x, y + at(3, k)]]]
    };
    points.iter().enumerate().flat_map(bar).filter(|[a, b]| a != b).collect()
}

fn steps(p: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(2 * p.len());
    for w in p.windows(2) {
        out.extend([w[0], [w[1][0], w[0][1]]]);
    }
    out.extend(p.last());
    out
}
