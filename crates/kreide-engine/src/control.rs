// SPDX-License-Identifier: MPL-2.0
//! Buttons, fields and lists in a figure, and what the user does with them.

use std::sync::Arc;

/// The controls of a figure, each panel before its content.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Controls {
    /// The size of the figure that the rectangles belong to.
    pub size: [f32; 2],
    pub items: Vec<Control>,
    pub scrolls: Vec<Scroll>,
    /// The number of the last event that the interpreter has done.
    pub done: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    /// Never used again for a different object.
    pub id: u64,
    pub kind: Kind,
    /// Left, top, width and height in points, from the upper left corner of the figure.
    pub area: [f32; 4],
    /// The part of the figure where the control can be seen, when a container cuts it.
    pub clip: Option<[f32; 4]>,
    pub text: String,
    pub tip: String,
    pub enabled: bool,
    pub color: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
    pub font_size: f32,
    pub align: Side,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// With a border or without one.
    Panel(bool),
    Label,
    Button,
    Toggle(bool),
    Check(bool),
    Radio(bool),
    /// The text is in `Control::text`.
    Edit {
        lines: bool,
        editable: bool,
        /// The program wants the text while the user types.
        follow: bool,
    },
    Slider {
        value: f64,
        range: [f64; 2],
        /// The parts of the range for an arrow and for a click beside the knob.
        step: [f64; 2],
    },
    List {
        items: Vec<String>,
        selected: Vec<usize>,
        /// More than one item can be selected.
        many: bool,
    },
    Popup {
        items: Vec<String>,
        selected: Option<usize>,
    },
    /// One button of a group; `round` is a radio button. It sends `Input::Press`.
    Member {
        on: bool,
        round: bool,
    },
    /// The text of the number is in `Control::text`; the step has the units of the value.
    Spinner {
        value: f64,
        range: [f64; 2],
        step: f64,
        editable: bool,
    },
    /// The titles at an edge of the area.
    Tabs {
        items: Vec<String>,
        selected: Option<usize>,
        edge: Edge,
    },
    Tree {
        nodes: Vec<Node>,
        many: bool,
    },
    Table(Arc<Table>),
}

impl Kind {
    /// Drawn behind the axes.
    pub fn is_back(&self) -> bool {
        matches!(self, Kind::Panel(_) | Kind::Tabs { .. })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: u64,
    pub text: String,
    pub depth: usize,
    pub on: bool,
    pub open: bool,
    pub leaf: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellKind {
    #[default]
    Text,
    Number,
    Check,
    Choice,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    pub name: String,
    pub kind: CellKind,
    pub editable: bool,
    pub choices: Vec<String>,
    /// In pixels.
    pub width: Option<f32>,
    /// The part of the free width, or 0.
    pub weight: f32,
}

/// The texts of a table, up to a limit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// Can be more than there are texts.
    pub rows: usize,
    pub columns: Vec<Column>,
    /// Empty when they are not shown.
    pub row_names: Vec<String>,
    /// The columns have titles.
    pub titled: bool,
    pub many: bool,
    /// Whole rows or whole columns are selected.
    pub whole: [bool; 2],
    /// Row and column of the selected cells; only one of the two counts when `whole` is set.
    pub chosen: Vec<[usize; 2]>,
    pub stripes: [[u8; 3]; 2],
    /// Row by row; a check box has "1" or "0".
    pub cells: Vec<String>,
}

impl Table {
    /// Reads the texts that the C interface makes.
    pub(crate) fn read(all: Vec<String>) -> Self {
        let mut t = Self { stripes: [[255; 3]; 2], ..Self::default() };
        let (mut stripe, mut striped) = (0, true);
        for mut s in all {
            if s.is_empty() {
                continue;
            }
            let name = s.remove(0);
            let part = |k: usize| s.split('\u{1f}').nth(k).unwrap_or("");
            match name {
                'r' => t.rows = s.parse().unwrap_or(0),
                'f' => {
                    let mut flags = s.chars().map(|c| c == '1');
                    let mut next = || flags.next().unwrap_or(false);
                    (t.titled, t.many, striped) = (next(), next(), next());
                }
                'm' => t.whole = [s == "row", s == "column"],
                's' if stripe < 2 => {
                    let color =
                        |k: usize| (part(k).parse::<f64>().unwrap_or(1.0).clamp(0.0, 1.0) * 255.0).round() as u8;
                    t.stripes[stripe] = [0, 1, 2].map(color);
                    stripe += 1;
                }
                'c' => t.columns.push(Column {
                    kind: match part(0) {
                        "1" => CellKind::Number,
                        "2" => CellKind::Check,
                        "3" => CellKind::Choice,
                        _ => CellKind::Text,
                    },
                    editable: part(1) == "1",
                    width: part(2).parse().ok().filter(|w| *w >= 0.0),
                    weight: part(3).parse().unwrap_or(0.0),
                    name: part(4).into(),
                    choices: s.split('\u{1f}').skip(5).map(Into::into).collect(),
                }),
                'x' => t.chosen.push([0, 1].map(|k| part(k).parse::<usize>().unwrap_or(0).saturating_sub(1))),
                'n' => t.row_names.push(s),
                't' => t.cells.push(s),
                _ => {}
            }
        }
        if !striped {
            t.stripes[1] = t.stripes[0];
        }
        t
    }
}

/// A container with more content than it can show.
#[derive(Clone, Debug, PartialEq)]
pub struct Scroll {
    pub id: u64,
    /// The visible part in the figure, as the area of a control.
    pub area: [f32; 4],
    /// The lower left corner and the size of the content.
    pub whole: [f64; 4],
    /// The lower left corner of the visible part of the content.
    pub at: [f64; 2],
}

/// A menu, a menu item or a context menu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Menu {
    pub id: u64,
    pub text: String,
    pub checked: bool,
    /// A line is above the item.
    pub separator: bool,
    pub enabled: bool,
    /// The key that does the same together with Ctrl or Cmd.
    pub shortcut: String,
    pub items: Vec<Menu>,
}

/// What the user did. The interpreter sets the property first and calls the callback then.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Press,
    Switch(bool),
    /// `end` is false while the knob moves.
    Slide {
        value: f64,
        end: bool,
    },
    /// The complete text, at Enter or when the keyboard goes away.
    Text(String),
    /// The text while the user types.
    Typing(String),
    Select(Vec<usize>),
    /// The ids of the selected nodes of a tree.
    Nodes(Vec<u64>),
    /// The selected cells of a table.
    Cells(Vec<[usize; 2]>),
    /// The new text of a cell in a row and a column.
    Edit([usize; 2], String),
    /// The new state of a check box in a table.
    Tick([usize; 2], bool),
    /// The content of a container moved: the new lower left corner of the visible part.
    Move([f64; 2]),
    /// The new size of a figure, whose id is the target.
    Size([f32; 2]),
    /// The user wants to close the figure.
    Close,
    Mouse(Mouse),
    /// Steps of the wheel, positive downward.
    Scroll(f64),
    Key(KeyPress),
    /// The answer to a request, whose number is the target.
    Reply {
        texts: Vec<String>,
        indices: Vec<usize>,
    },
    /// The user ended the dialog without an answer.
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Down,
    Up,
    Move,
}

/// The target is the object under the pointer, or the figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouse {
    pub touch: Touch,
    /// From the lower left corner of the figure, in the size that the interpreter knows.
    pub at: [f64; 2],
    /// 1 left, 2 middle, 3 right.
    pub button: u8,
    pub twice: bool,
    /// The point in the units of the axes.
    pub data: Option<[f64; 2]>,
    pub modifiers: Modifiers,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyPress {
    pub down: bool,
    pub character: String,
    /// The name, such as "a" or "leftarrow".
    pub name: String,
    pub modifiers: Modifiers,
}

/// Shift, Ctrl, Alt and Cmd.
pub type Modifiers = [bool; 4];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AskKind {
    OpenFile,
    SaveFile,
    Folder,
    Input,
    Question,
    List,
    #[default]
    Message,
}

/// A dialog that the program needs. The answer is `Input::Reply` or `Input::Cancel`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub id: u64,
    pub kind: AskKind,
    /// The figure for the dialog, or 0; for a message it is only a place holder.
    pub figure: u64,
    pub title: String,
    pub text: String,
    pub icon: String,
    pub path: String,
    pub multiple: bool,
    pub ok: String,
    pub cancel: String,
    /// Patterns such as "*.png;*.jpg", and the name.
    pub filters: Vec<(String, String)>,
    /// The prompts, the buttons or the lines of a list.
    pub items: Vec<String>,
    pub defaults: Vec<String>,
    /// The height of each field in lines.
    pub lines: Vec<usize>,
    pub selected: Vec<usize>,
}

impl Ask {
    /// Reads the text that the C interface makes.
    pub(crate) fn read(text: &str) -> Self {
        let mut a = Self::default();
        for (name, value) in text.split('\u{1e}').filter_map(|r| r.split_once('\u{1f}')) {
            let number = value.parse().unwrap_or(0);
            match name {
                "id" => a.id = number,
                "figure" => a.figure = number,
                "kind" => {
                    use AskKind::*;
                    let all = [OpenFile, SaveFile, Folder, Input, Question, List, Message];
                    a.kind = all.get(number as usize).copied().unwrap_or_default();
                }
                "title" => a.title = value.into(),
                "text" => a.text = value.into(),
                "icon" => a.icon = value.into(),
                "path" => a.path = value.into(),
                "multiple" => a.multiple = value == "1",
                "ok" => a.ok = value.into(),
                "cancel" => a.cancel = value.into(),
                "filter" => a.filters.extend(value.split_once('\u{1f}').map(|(p, n)| (p.into(), n.into()))),
                "item" => a.items.push(value.into()),
                "default" => a.defaults.push(value.into()),
                "lines" => a.lines.push(number as usize),
                "selected" => a.selected.extend((number as usize).checked_sub(1)),
                _ => {}
            }
        }
        a
    }
}
