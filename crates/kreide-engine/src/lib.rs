// SPDX-License-Identifier: MPL-2.0
//! The interpreter on its own thread, and snapshots of its data that a user interface can keep.

mod contour;
mod control;
mod eigenkleid;
mod figure;
mod first;
mod group;
mod polygon;
mod space;
mod state;
mod value;

pub use eigenkleid_sys::{
    COMMIT as EIGENKLEID_COMMIT, HDF5 as EIGENKLEID_HDF5, NOTICES as EIGENKLEID_NOTICES, VERSION as EIGENKLEID_VERSION,
};

pub use control::{
    Ask, AskKind, CellKind, Column, Control, Controls, Edge, Input, KeyPress, Kind, Menu, Modifiers, Mouse, Node,
    Scroll, Side, Table, Touch,
};
pub use eigenkleid::{ConfigFile, Eigenkleid, HistoryFile, Syntax, check, is_built_in, small_blocks};
pub use figure::{
    Axes, Figure, Item, Label, LineStyle, Markup, Points, Ruler, Shape, Ticks, Wants, error_bars, outline, ticks,
};
pub use first::{FirstStart, default_workbench, old_variables, user_folder};
pub use group::Placement;
pub use space::{Mark, Mesh, Path, Placed, Space, SpaceText};
pub use state::State;
pub use value::{Content, Numeric, Variable, size_text};

use std::{
    path::PathBuf,
    sync::{Arc, mpsc::Sender},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ok,
    Failed,
    Interrupted,
}

#[derive(Clone, Debug)]
pub enum Event {
    Ready,
    Completion(Completion),
    Output {
        text: String,
        error: bool,
    },
    /// The place of the last error, without a file when it is not known.
    Place {
        file: Option<PathBuf>,
        line: usize,
    },
    /// The folders of the search path.
    Path(Vec<PathBuf>),
    /// The program asked for an empty command window.
    Clear,
    Workspace(Vec<Variable>),
    Figures(Arc<Vec<Figure>>),
    Export(Export),
    /// The program needs a dialog and waits for the answer.
    Ask(Box<Ask>),
    /// The dialog with this number is not needed any more.
    Withdraw(u64),
    /// The program waits for any key, or does not wait any more.
    Pause(bool),
    /// The program waits for a line of the user, after this prompt; `Engine::answer` gives it.
    Read {
        number: u64,
        prompt: String,
    },
    /// The program does not wait for this line any more.
    ReadEnd(u64),
    Clipboard(Clipboard),
    Done(Outcome),
    /// The program must end with this code; the state is saved.
    Exit(i32),
}

/// What can stand at the end of a text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Completion {
    pub text: String,
    /// The candidates replace the text from this byte on.
    pub start: usize,
    /// The longest common start of the candidates.
    pub prefix: String,
    /// The candidates and their kinds.
    pub candidates: Vec<(String, String)>,
}

/// A figure to write to a file. The interpreter waits for the reply.
#[derive(Clone, Debug)]
pub struct Export {
    pub figure: Figure,
    pub path: PathBuf,
    pub dots_per_inch: f32,
    /// Only the part with the axes.
    pub crop: bool,
    pub reply: Sender<Result<(), String>>,
}

/// A program uses the clipboard of the system. The interpreter waits for the reply.
#[derive(Clone, Debug)]
pub struct Clipboard {
    /// The text to copy; None asks for the text of the clipboard.
    pub copy: Option<String>,
    pub reply: Sender<String>,
}

/// A view of axes that the user changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub axes: usize,
    /// Azimuth and elevation in degrees.
    pub view: [f64; 2],
    /// The limits of x and y; None is automatic.
    pub limits: [Option<[f64; 2]>; 2],
}

/// The only way from the user interface to an interpreter. No method waits for a computation.
pub trait Engine {
    fn eval(&self, code: &str);
    /// Ends the running evaluation at the next possible point. An evaluation that did not start yet does not see it, so
    /// repeat it until `Event::Done`.
    fn interrupt(&self);
    /// Stops the cleanup task that runs after an interrupt; without it, the task runs to its end.
    fn interrupt_cleanup(&self);
    /// Tells the program about a new view; a running evaluation gets it at its next drawnow or pause.
    fn adjust(&self, change: Change);
    /// Tells what the user did with a control or a figure; gives the number of the event, or 0.
    fn post(&self, target: u64, input: Input) -> u64;
    /// Gives the line for `Event::Read` with this number; None is the end of the input.
    fn answer(&self, _number: u64, _line: Option<&str>) {}
    /// Asks for the completion of the text; the answer is an event, after the running evaluation.
    fn complete(&self, text: &str);
    /// Program files have new text; the next evaluation reads them.
    fn files_changed(&self) {}
    /// Keeps the variables in this state from now on.
    fn keep(&self, _state: State) {}
    /// The key has a new value in the shared settings file.
    fn setting_changed(&self, _key: &str) {}
    /// A callback runs, but no command.
    fn is_busy(&self) -> bool;
    fn poll(&self) -> Option<Event>;
    /// Stops the interpreter and saves its state.
    fn close(&mut self);
}
