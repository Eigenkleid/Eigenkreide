// SPDX-License-Identifier: MPL-2.0
//! The user interface of EigenKreide. It knows the interpreter only through `kreide_engine::Engine`.

pub mod about;
pub mod bench;
mod command;
mod complete;
mod controls;
mod dialog;
mod edit;
mod editor;
mod export;
mod files;
mod find;
pub mod first;
mod grid;
mod hands;
mod history;
mod label;
mod layout;
#[cfg(target_os = "macos")]
mod mac;
pub mod mcp;
mod menu;
pub mod paths;
mod place;
pub mod places;
mod plot;
mod remote;
mod select;
mod settings;
mod shared;
mod space;
mod syntax;
mod table;
mod ticks;
mod wheel;

use command::Command;
use dialog::Dialog;
use editor::Doc;
use eframe::egui::{self, Context, RichText, Ui, ViewportBuilder, ViewportId, WidgetText};
use eframe::egui_wgpu::RenderState;
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer, tab_viewer::OnCloseResponse};
use files::{Files, quoted};
pub use history::History;
use kreide_engine::{Ask, AskKind, Clipboard, Engine, Event, Figure, Input, KeyPress, Outcome, Variable};
pub use remote::Remote;
pub use settings::Settings;
use space::Gpu;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering},
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

/// A clipboard without text gives no answer; it counts as empty after this time and these frames.
const PASTE_TIME: Duration = Duration::from_millis(300);
const PASTE_FRAMES: u32 = 5;
/// The time for events in each frame, so that much output does not stop the window.
const EVENT_TIME: Duration = Duration::from_millis(6);
/// The time after which a callback is shown like a command.
const SLOW: Duration = Duration::from_millis(300);
/// A double-click or a held Ctrl+C repeats faster than this, and is one request to stop.
const SECOND_STOP: Duration = Duration::from_millis(800);

#[derive(Clone, Debug, PartialEq)]
enum Tab {
    Command,
    Workbench,
    Files,
    Variable(String),
    /// The id of the figure, because not all figures have a number.
    Figure(usize),
    /// The number of a file in the editor.
    Editor(usize),
}

/// The numbers of the dialogs of this program start here; those of the interpreter are smaller.
const OWN: u64 = 1 << 63;

/// What follows after a file is saved.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Next {
    Nothing,
    Run,
    Close,
    Quit,
}

/// The reason for an own dialog.
#[derive(Debug, PartialEq)]
enum Purpose {
    Tell,
    Load(String),
    Close(usize),
    Replace(usize, Next),
    SaveAs(usize, Next),
    Folder,
    OpenFile,
    OpenBench,
    KeepAs,
    Quit,
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Prompt,
    Browser,
    Remote,
}

/// What a pane asks from the program.
enum Action {
    Run(String),
    Edit(String),
    /// The candidates for the end of this text.
    Complete(String),
    Interrupt,
    /// The line that a program waits for; None is the end of the input.
    Answer(Option<String>),
    /// An empty command window.
    Clear,
    Open(Tab),
    PullOut(usize),
    Close(usize),
    /// A key for a program that waits for one.
    Key(KeyPress),
    /// Changes the current folder.
    Folder(String),
    /// Asks, and then loads the variables of a file.
    Load(String),
    /// Opens a file in the editor, at a line.
    OpenFile(PathBuf, Option<usize>),
    New,
    Save(usize),
    SaveAs(usize),
    RunDoc(usize),
    /// Asks first when the document has changes.
    CloseDoc(usize),
    /// Closes the other files.
    CloseOthers(usize),
    /// Shows a file in the pane with the files.
    Reveal(PathBuf),
    NewBench,
    OpenBench(String),
    /// Asks for the folder of a workbench.
    SelectBench,
    /// Asks for the name of a temporary workbench.
    KeepAs,
    QuitAll,
}

/// The picture for the windows and the Dock.
pub fn icon() -> egui::IconData {
    let picture = image::load_from_memory(include_bytes!("../../../packaging/icon.png")).expect("the picture is valid");
    // The Dock shows large pictures; a window of X11 needs a small one.
    let size = if cfg!(target_os = "macos") { 512 } else { 256 };
    let picture = picture.resize_exact(size, size, image::imageops::FilterType::Lanczos3).into_rgba8();
    egui::IconData { rgba: picture.into_raw(), width: size, height: size }
}

struct State {
    engine: Box<dyn Engine>,
    running: Option<Instant>,
    /// A stop is requested for the running command.
    stopping: bool,
    asked_stop: Option<Instant>,
    ready: bool,
    command: Command,
    history: History,
    workspace: Vec<Variable>,
    figures: Arc<Vec<Figure>>,
    views: HashMap<usize, plot::View>,
    gpu: Option<Gpu>,
    /// The place of each figure in its window.
    areas: HashMap<usize, egui::Rect>,
    actions: Vec<Action>,
    pending: controls::Pending,
    /// The size of each figure that the interpreter knows, and the number of the event.
    sizes: HashMap<usize, ([f32; 2], u64)>,
    /// The time when the program gave a window its size.
    placed: HashMap<usize, Instant>,
    grip: hands::Grip,
    dialogs: Vec<Dialog>,
    /// Answers of the own dialogs.
    answers: Vec<(u64, Input)>,
    files: Files,
    docs: BTreeMap<usize, Doc>,
    /// The start of the callback that runs now.
    busy: Option<Instant>,
    /// Keys of the menus for the text fields of a window.
    keys: Vec<(ViewportId, egui::Event)>,
    /// The text field that had the keyboard last in the main window, and its selection.
    field: Option<(egui::Id, Option<egui::text::CCursorRange>)>,
    /// The menu asked for a cut, copy or paste, which comes with a later frame.
    edit_comes: bool,
    /// The text field gets the keyboard back in the next frame.
    returns: bool,
    /// Programs that wait for the text of the clipboard, and the time and the frames since the request.
    pastes: Vec<Sender<String>>,
    paste_asked: Option<(Instant, u32)>,
}

type Answers = (Sender<(u64, Input)>, Receiver<(u64, Input)>);

pub struct App {
    state: State,
    dock: DockState<Tab>,
    /// Figures in windows of their own.
    windows: BTreeSet<usize>,
    icon: Arc<egui::IconData>,
    /// The size that the program wants for the window of a figure.
    wanted: HashMap<usize, [f32; 2]>,
    /// Answers of the file dialogs.
    files: Answers,
    /// Takes the place of the file dialogs of the system in tests.
    pub answer_files: Option<fn(&Ask) -> Input>,
    /// The own dialogs that are open, by their number.
    asked: HashMap<u64, Purpose>,
    asks: u64,
    /// The file of the running or last command from the editor.
    ran: Option<PathBuf>,
    /// The context of the main window.
    wake: Context,
    /// The file for changes that are not saved when the program ends without a question.
    unsaved: Option<PathBuf>,
    /// The program asks for the current folder when it has a window.
    pub ask_folder: bool,
    /// The current folder after the running command.
    folder: Option<String>,
    /// The window closes without a question.
    leaving: bool,
    /// The interpreter has ended.
    ended: bool,
    remote: Option<Remote>,
    settings: Settings,
    own: Option<bench::Own>,
    finder: Option<find::Finder>,
    /// The list of the keys is shown.
    keys_open: bool,
    about_open: bool,
    /// The time of the request to come to the front.
    fronting: Option<Instant>,
    #[cfg(target_os = "macos")]
    native: Option<mac::Bar>,
    control_click: bool,
    /// Starts another process of this program.
    pub launcher: fn(&[String]) -> std::io::Result<()>,
    /// More arguments for other processes.
    pub launch_with: Vec<String>,
    /// The code of `exit`, for the end of the process.
    pub exit_code: Arc<AtomicI32>,
}

impl App {
    pub fn new(engine: Box<dyn Engine>, history: History, gpu: Option<RenderState>, settings: Settings) -> Self {
        let mut dock = DockState::new(vec![Tab::Command]);
        let [_, right] = dock.main_surface_mut().split_right(NodeIndex::root(), 0.72, vec![Tab::Workbench]);
        dock.main_surface_mut().split_below(right, 0.5, vec![Tab::Files]);
        let state = State {
            engine,
            running: None,
            stopping: false,
            asked_stop: None,
            ready: false,
            command: Command::new(settings.prompts()),
            history,
            workspace: Vec::new(),
            figures: Arc::default(),
            views: HashMap::new(),
            gpu: gpu.map(Gpu::new),
            areas: HashMap::new(),
            actions: Vec::new(),
            pending: Default::default(),
            sizes: HashMap::new(),
            placed: HashMap::new(),
            grip: Default::default(),
            dialogs: Vec::new(),
            answers: Vec::new(),
            files: Files::default(),
            docs: BTreeMap::new(),
            busy: None,
            keys: Vec::new(),
            field: None,
            edit_comes: false,
            returns: false,
            pastes: Vec::new(),
            paste_asked: None,
        };
        Self {
            state,
            dock,
            windows: BTreeSet::new(),
            icon: icon().into(),
            wanted: HashMap::new(),
            files: channel(),
            answer_files: None,
            asked: HashMap::new(),
            asks: 0,
            ran: None,
            wake: Context::default(),
            unsaved: None,
            ask_folder: false,
            folder: None,
            leaving: false,
            ended: false,
            remote: None,
            settings,
            own: None,
            finder: None,
            keys_open: false,
            about_open: false,
            fronting: None,
            #[cfg(target_os = "macos")]
            native: None,
            control_click: false,
            launcher: bench::launch,
            launch_with: Vec::new(),
            exit_code: Arc::default(),
        }
    }

    /// Opens the changes that the last session kept in the file, and keeps new ones there.
    pub fn keep_unsaved(&mut self, file: PathBuf) {
        for d in Doc::take_unsaved(&file) {
            self.add_or_replace(d);
        }
        self.unsaved = Some(file);
    }
    pub fn submit(&mut self, code: &str) {
        self.run(code, Source::Prompt);
    }

    fn run(&mut self, code: &str, source: Source) {
        let s = &mut self.state;
        if s.running.is_some() || code.trim().is_empty() {
            return;
        }
        self.ran = None;
        match source {
            Source::Remote => s.command.echo(&format!("{code}  % MCP")),
            Source::Browser => s.command.echo(code),
            Source::Prompt => {
                s.command.echo(code);
                s.history.add(code);
            }
        }
        s.engine.eval(code);
        s.running = Some(Instant::now());
        s.stopping = false;
    }

    /// The places of the figures in their windows.
    pub fn figure_areas(&self) -> Vec<egui::Rect> {
        self.state.areas.values().copied().collect()
    }
    pub fn is_running(&self) -> bool {
        self.state.running.is_some()
    }
    /// The layout of each figure window is the one for its present size.
    pub fn is_settled(&self) -> bool {
        let s = &self.state;
        let good = |f: &&Figure| {
            s.sizes.get(&f.id).is_some_and(|(size, n)| *n <= f.controls.done && *size == f.size.map(f32::round))
        };
        s.figures.iter().filter(|f| f.window && f.wants.size).all(|f| good(&f))
    }

    fn read_events(&mut self, ctx: &Context) {
        let begin = Instant::now();
        while let Some(e) = self.state.engine.poll() {
            match e {
                Event::Ready => {
                    self.state.ready = true;
                    // The layout can have variables that were not saved.
                    let all = &self.state.workspace;
                    self.dock.retain_tabs(|t| !matches!(t, Tab::Variable(n) if all.iter().all(|v| v.name != *n)));
                }
                Event::Completion(c) => self.state.command.completed(c),
                Event::Output { text, error } => {
                    self.remote_output(&text);
                    self.state.command.output(&text, error);
                }
                Event::Clear => self.state.command.clear(),
                Event::Workspace(w) => self.state.workspace = w,
                Event::Path(p) => self.state.files.path = p.into_iter().collect(),
                Event::Place { file, line } => {
                    if let Some(f) = file.or_else(|| self.ran.clone()).filter(|_| line > 0) {
                        self.state.command.place(f, line);
                    }
                }
                Event::Figures(f) => self.set_figures(f),
                Event::Ask(a) => self.ask(ctx, *a),
                Event::Pause(on) => self.state.command.paused = on,
                Event::Read { number, prompt } => {
                    let focus = self.state.prompt_can_focus(ctx);
                    self.state.command.read(number, &prompt, focus);
                    self.show_commands();
                    self.remote_reads();
                }
                Event::ReadEnd(number) => {
                    let focus = self.state.prompt_can_focus(ctx);
                    self.state.command.read_ends(number, focus);
                }
                Event::Clipboard(Clipboard { copy: Some(text), reply }) => {
                    ctx.copy_text(text);
                    let _ = reply.send(String::new());
                }
                Event::Clipboard(Clipboard { copy: None, reply }) => {
                    self.state.pastes.push(reply);
                    self.state.paste_asked = Some((Instant::now(), 0));
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, egui::ViewportCommand::RequestPaste);
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, egui::ViewportCommand::RequestPaintWhileHidden);
                }
                Event::Withdraw(id) => self.state.dialogs.retain(|d| d.ask.id != id),
                Event::Export(e) => {
                    let gpu = self.state.gpu.as_ref().ok_or("export needs wgpu".to_owned());
                    let _ = e.reply.send(gpu.and_then(|g| export::export(g.state(), &e)));
                }
                Event::Exit(code) => {
                    self.state.running = None;
                    self.state.stopping = false;
                    self.remote_done(Outcome::Ok);
                    self.ended = true;
                    self.exit_code.store(code, Ordering::Relaxed);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Event::Done(outcome) => {
                    self.state.running = None;
                    self.state.stopping = false;
                    self.remote_done(outcome);
                    if outcome == Outcome::Interrupted {
                        self.state.command.output("Interrupted\n", true);
                    }
                }
            }
            if begin.elapsed() > EVENT_TIME {
                ctx.request_repaint();
                break;
            }
        }
    }

    fn set_figures(&mut self, figures: Arc<Vec<Figure>>) {
        let exists = |id: &usize| figures.iter().any(|f| f.id == *id);
        let old = std::mem::replace(&mut self.state.figures, figures.clone());
        self.windows.retain(exists);
        self.wanted.retain(|id, _| exists(id));
        self.state.areas.retain(|id, _| exists(id));
        self.state.sizes.retain(|id, _| exists(id));
        self.state.placed.retain(|id, _| exists(id));
        self.dock.retain_tabs(|t| !matches!(t, Tab::Figure(n) if !exists(n)));
        let ids: Vec<usize> = figures.iter().flat_map(|f| f.axes.iter().map(|a| a.id)).collect();
        self.state.views.retain(|id, _| ids.contains(id));
        self.state.pending.follow(&figures.iter().map(|f| &*f.controls).collect::<Vec<_>>());
        for f in figures.iter() {
            let known = self.state.sizes.get(&f.id);
            // No new size from the user is on its way.
            if known.is_none_or(|(_, number)| *number <= f.controls.done) {
                let own = known.is_some_and(|(size, _)| *size == f.size.map(f32::round));
                if self.wanted.insert(f.id, f.size) != Some(f.size) && !own {
                    self.state.placed.insert(f.id, Instant::now());
                }
            }
            if old.iter().any(|o| o.id == f.id) {
                continue;
            }
            if f.window {
                self.windows.insert(f.id);
            } else {
                self.open(Tab::Figure(f.id));
            }
        }
    }

    fn ask(&mut self, ctx: &Context, a: Ask) {
        if !matches!(a.kind, AskKind::OpenFile | AskKind::SaveFile | AskKind::Folder) {
            self.state.dialogs.push(Dialog::new(a));
        } else if let Some(answer) = self.answer_files {
            self.state.post(ctx, a.id, answer(&a));
        } else {
            let ctx = ctx.clone();
            dialog::ask_file(&a, self.files.0.clone(), move || ctx.request_repaint());
        }
    }

    /// Shows the pane with the prompt, when a different tab hides it.
    fn show_commands(&mut self) {
        let shown = self.dock.find_tab(&Tab::Command).is_some_and(|p| {
            self.dock.leaf(p.node_path()).is_ok_and(|l| l.tabs().get(l.active.0) == Some(&Tab::Command))
        });
        if !shown {
            self.open(Tab::Command);
        }
    }
    pub(crate) fn answer_program(&mut self, line: Option<&str>) {
        let focus = self.state.prompt_can_focus(&self.wake);
        if let Some(number) = self.state.command.answer(line, focus) {
            self.state.engine.answer(number, line);
        }
    }

    fn open(&mut self, tab: Tab) {
        self.dock_tab(tab.clone());
        if let Some(path) = self.dock.find_tab(&tab) {
            let _ = self.dock.set_active_tab(path);
            self.dock.set_focused_node_and_surface(path.node_path());
        }
    }
    fn dock_tab(&mut self, tab: Tab) {
        if self.dock.find_tab(&tab).is_some() {
            return;
        }
        let content = |t: &Tab| matches!(t, Tab::Figure(_) | Tab::Variable(_) | Tab::Editor(_));
        let main = |t: &Tab| self.dock.find_tab(t).filter(|p| p.surface.is_main()).map(|p| p.node);
        let side = [Tab::Workbench, Tab::Files];
        if side.contains(&tab) && !self.dock.main_surface().is_empty() {
            let (upper, lower) = (main(&side[0]), main(&side[1]));
            let tree = self.dock.main_surface_mut();
            match (upper, lower) {
                (Some(n), _) => tree.split_below(n, 0.5, vec![tab]),
                (_, Some(n)) => tree.split_above(n, 0.5, vec![tab]),
                _ => tree.split_right(NodeIndex::root(), 0.72, vec![tab]),
            };
            return;
        }
        if tab == Tab::Command
            && let Some(p) = self.dock.find_tab_from(content).filter(|p| p.surface.is_main())
        {
            self.dock.main_surface_mut().split_below(p.node, 0.62, vec![tab]);
            return;
        }
        if let Some(path) = self.dock.find_tab_from(content) {
            if let Ok(leaf) = self.dock.leaf_mut(path.node_path()) {
                leaf.append_tab(tab);
            }
        } else if let Some(path) = self.dock.find_tab(&Tab::Command).filter(|p| p.surface.is_main()) {
            self.dock.main_surface_mut().split_above(path.node, 0.62, vec![tab]);
        } else {
            self.dock.push_to_first_leaf(tab);
        }
    }

    fn act(&mut self) {
        for a in std::mem::take(&mut self.state.actions) {
            match a {
                Action::Run(code) => self.submit(&code),
                Action::Edit(code) => self.state.command.set_input(code),
                Action::Complete(text) => self.state.engine.complete(&text),
                Action::Interrupt => {
                    let again =
                        self.state.asked_stop.replace(Instant::now()).is_some_and(|t| t.elapsed() > SECOND_STOP);
                    if self.state.stopping && again {
                        self.state.engine.interrupt_cleanup();
                    }
                    self.state.stopping = true;
                }
                Action::Close(id) => drop(self.state.engine.post(id as u64, Input::Close)),
                Action::Key(key) => drop(self.state.engine.post(0, Input::Key(key))),
                Action::Answer(line) => self.answer_program(line.as_deref()),
                Action::Clear => self.state.command.clear(),
                Action::Open(tab) => self.open(tab),
                Action::Folder(name) => self.run(&format!("cd({})", quoted(&name)), Source::Browser),
                Action::Load(name) => {
                    let text = format!("Load {name}? Variables with the same names are replaced.");
                    self.question(&text, &["Load", "Cancel"], Purpose::Load(name));
                }
                Action::OpenFile(path, line) => self.open_file(&path, line),
                Action::New => drop(self.add_doc(Doc::default())),
                Action::Save(id) => self.save(id, Next::Nothing),
                Action::SaveAs(id) => self.save_as(id, Next::Nothing),
                Action::RunDoc(id) => self.save(id, Next::Run),
                Action::CloseDoc(id) if !self.state.docs.get(&id).is_some_and(Doc::is_changed) => self.close_doc(id),
                Action::CloseOthers(id) => {
                    let others = self.state.docs.keys().filter(|k| **k != id).map(|k| Action::CloseDoc(*k));
                    self.state.actions.extend(others.collect::<Vec<_>>());
                }
                Action::Reveal(path) => {
                    self.open(Tab::Files);
                    self.state.files.reveal(&path);
                }
                Action::CloseDoc(id) => {
                    let name = self.state.docs.get(&id).map(Doc::name).unwrap_or_default();
                    let text = format!("Save the changes of {name}?");
                    self.question(&text, &["Save", "Discard", "Cancel"], Purpose::Close(id));
                }
                Action::NewBench => self.new_bench(),
                Action::OpenBench(name) => self.open_bench(&name),
                Action::SelectBench => self.select_bench(),
                Action::KeepAs => self.ask_name(),
                Action::QuitAll => self.quit_all(),
                Action::PullOut(id) => {
                    self.windows.insert(id);
                    self.dock.retain_tabs(|t| *t != Tab::Figure(id));
                }
            }
        }
    }

    fn ask_own(&mut self, ask: Ask, purpose: Purpose) -> Ask {
        self.asks += 1;
        let id = OWN + self.asks;
        self.asked.insert(id, purpose);
        Ask { id, ..ask }
    }
    /// Shows a question; the first button is the usual one.
    fn question(&mut self, text: &str, buttons: &[&str], purpose: Purpose) {
        if self.asked.values().any(|p| *p == purpose) {
            return;
        }
        let items: Vec<String> = buttons.iter().map(|b| b.to_string()).collect();
        let ask = Ask {
            kind: AskKind::Question,
            title: "EigenKreide".into(),
            text: text.into(),
            defaults: items[..1].to_vec(),
            items,
            ..Ask::default()
        };
        self.show_own(ask, purpose);
    }
    fn show_own(&mut self, ask: Ask, purpose: Purpose) {
        let ask = self.ask_own(ask, purpose);
        self.state.dialogs.push(Dialog::new(ask));
    }

    fn add_doc(&mut self, doc: Doc) -> usize {
        let id = self.state.docs.last_key_value().map_or(1, |(k, _)| k + 1);
        self.state.docs.insert(id, doc);
        self.open(Tab::Editor(id));
        id
    }
    fn open_file(&mut self, path: &Path, line: Option<usize>) {
        if kreide_engine::is_built_in(path) {
            let name = path.file_stem().unwrap_or_default().to_string_lossy();
            let text = format!("The function {name} is built in. It has no file that can be opened.");
            return self.question(&text, &["OK"], Purpose::Tell);
        }
        let same = |p: &Path| p == path || p.canonicalize().ok().is_some_and(|p| path.canonicalize().ok() == Some(p));
        let known = self.state.docs.iter().find(|(_, d)| d.path.as_deref().is_some_and(same)).map(|(k, _)| *k);
        let id = match known {
            Some(id) => {
                self.open(Tab::Editor(id));
                id
            }
            None => match Doc::open(path) {
                Ok(d) => self.add_doc(d),
                Err(e) => return self.question(&format!("{}: {e}", path.display()), &["OK"], Purpose::Tell),
            },
        };
        if let Some(d) = self.state.docs.get_mut(&id).filter(|_| line.is_some()) {
            d.go = line;
        }
    }
    fn save_as(&mut self, id: usize, next: Next) {
        let Some(d) = self.state.docs.get(&id) else { return };
        let path = d.path.clone().unwrap_or_else(|| std::env::current_dir().unwrap_or_default().join(d.name()));
        let ask = Ask {
            kind: AskKind::SaveFile,
            title: "Save as".into(),
            path: path.to_string_lossy().into_owned(),
            filters: vec![("*.m".into(), "Programs".into()), ("*".into(), "All files".into())],
            ..Ask::default()
        };
        self.open_dialog(ask, Purpose::SaveAs(id, next));
    }
    fn select_folder(&mut self) {
        let ask = Ask {
            kind: AskKind::Folder,
            title: "Select the current folder".into(),
            path: std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned(),
            ..Ask::default()
        };
        self.open_dialog(ask, Purpose::Folder);
    }
    fn select_file(&mut self) {
        let ask = Ask {
            kind: AskKind::OpenFile,
            title: "Open a file".into(),
            path: std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned(),
            filters: vec![("*.m".into(), "Programs".into()), ("*".into(), "All files".into())],
            ..Ask::default()
        };
        self.open_dialog(ask, Purpose::OpenFile);
    }
    fn open_dialog(&mut self, ask: Ask, purpose: Purpose) {
        let ask = self.ask_own(ask, purpose);
        if let Some(answer) = self.answer_files {
            self.state.answers.push((ask.id, answer(&ask)));
        } else {
            let wake = self.wake.clone();
            dialog::ask_file(&ask, self.files.0.clone(), move || wake.request_repaint());
        }
    }
    fn save(&mut self, id: usize, next: Next) {
        let Some(d) = self.state.docs.get(&id) else { return };
        if d.path.is_none() {
            return self.save_as(id, next);
        }
        if d.is_changed() && d.is_stale() {
            let text = format!("Another program changed {}. Replace its changes?", d.name());
            return self.question(&text, &["Replace", "Cancel"], Purpose::Replace(id, next));
        }
        self.write(id, next);
    }
    fn write(&mut self, id: usize, next: Next) {
        let Some(d) = self.state.docs.get_mut(&id) else { return };
        // A file without changes keeps its time.
        if d.is_changed() || d.path.as_ref().is_some_and(|p| !p.exists()) {
            if let Err(e) = d.save() {
                let text = format!("{} was not saved: {e}", d.name());
                return self.question(&text, &["OK"], Purpose::Tell);
            }
            self.state.engine.files_changed();
        }
        match next {
            Next::Nothing => {}
            Next::Run => self.run_doc(id),
            Next::Close => self.close_doc(id),
            Next::Quit => self.save_all(),
        }
    }
    fn run_doc(&mut self, id: usize) {
        let s = &self.state;
        let Some(d) = s.docs.get(&id).filter(|_| s.running.is_none()) else { return };
        let names: Vec<&str> = s.workspace.iter().map(|v| v.name.as_str()).collect();
        let folder = std::env::current_dir().unwrap_or_default();
        let path = d.path.clone();
        if let Some(code) = d.command(&folder, &s.files.path, &names) {
            self.submit(&code);
            self.ran = path;
        }
    }
    fn close_doc(&mut self, id: usize) {
        self.dock.retain_tabs(|t| *t != Tab::Editor(id));
        self.state.docs.remove(&id);
    }
    /// Saves the files one after the other, and then closes the window.
    fn save_all(&mut self) {
        match self.state.docs.iter().find(|(_, d)| d.is_changed()).map(|(k, _)| *k) {
            Some(id) => self.save(id, Next::Quit),
            None => self.leave(),
        }
    }
    fn leave(&mut self) {
        self.leaving = true;
        self.wake.send_viewport_cmd(egui::ViewportCommand::Close);
    }
    /// Asks before the window closes with changes that are not saved.
    fn guard_close(&mut self, ctx: &Context) {
        let close = ctx.input(|i| i.viewport().close_requested());
        let changed = self.state.docs.values().filter(|d| d.is_changed()).count();
        if !close || self.leaving || changed == 0 {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        let text =
            format!("{changed} {} changes that are not saved.", if changed == 1 { "file has" } else { "files have" });
        let buttons: &[&str] = if self.ended { &["Save all", "Discard"] } else { &["Save all", "Discard", "Cancel"] };
        self.question(&text, buttons, Purpose::Quit);
    }

    fn answer(&mut self, id: u64, answer: Input) {
        let Some(purpose) = self.asked.remove(&id) else { return };
        let words = if let Input::Reply { texts, .. } = answer { texts } else { vec![] };
        let word = words.first().map_or("", String::as_str);
        match (purpose, word) {
            (Purpose::Load(name), "Load") => self.run(&format!("load({})", quoted(&name)), Source::Browser),
            (Purpose::Close(id), "Save") => self.save(id, Next::Close),
            (Purpose::Close(id), "Discard") => self.close_doc(id),
            (Purpose::Replace(id, next), "Replace") => self.write(id, next),
            (Purpose::OpenFile, path) if !path.is_empty() => self.open_file(Path::new(path), None),
            (Purpose::OpenBench, path) if !path.is_empty() => self.open_bench(path),
            (Purpose::KeepAs, name) if !name.is_empty() => self.keep_as(name),
            (Purpose::Folder, path) if !path.is_empty() => self.folder = Some(path.to_owned()),
            (Purpose::SaveAs(id, next), path) if !path.is_empty() => {
                if let Some(d) = self.state.docs.get_mut(&id) {
                    d.rename(Path::new(path));
                }
                self.write(id, next);
            }
            (Purpose::Quit, "Save all") => self.save_all(),
            (Purpose::Quit, "Discard") => self.leave(),
            // Without the interpreter the window can only close.
            (Purpose::Quit | Purpose::SaveAs(_, Next::Quit) | Purpose::Replace(_, Next::Quit), _) if self.ended => {
                self.wake.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    fn bar(&mut self, ui: &mut Ui) {
        // The free part of the bar, below its buttons.
        let back = ui.interact(ui.max_rect(), ui.scope_id().with("back"), egui::Sense::click());
        self.folder_menu(&back);
        egui::MenuBar::new().ui(ui, |ui| {
            if !self.has_native_menus() {
                self.draw_menus(ui);
                ui.separator();
            }
            let running = self.state.works();
            let stop = ui.add_enabled(running.is_some() || !self.state.ready, egui::Button::new("Stop"));
            if stop
                .on_hover_text("Interrupt the running command (Ctrl+C). A second click also stops its cleanup task.")
                .clicked()
            {
                self.state.actions.push(Action::Interrupt);
                self.state.returns = true;
            }
            match running {
                Some(t) => {
                    ui.spinner();
                    if self.state.command.paused {
                        ui.label("Press a key to continue");
                    } else if self.state.command.reads().is_some() {
                        ui.label("Waiting for input in Commands");
                    } else {
                        ui.label(format!("Running, {:.0} s", t.elapsed().as_secs_f32()));
                    }
                }
                None if self.state.ready => drop(ui.label("Ready")),
                None => drop(ui.label("Starting")),
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.keep_button(ui);
            });
        });
    }

    fn figure_windows(&mut self, ctx: &Context) {
        let figures = self.state.figures.clone();
        let windows = self.windows.clone();
        for f in figures.iter().filter(|f| windows.contains(&f.id)) {
            let size = self.wanted.get(&f.id).filter(|_| f.window).copied().unwrap_or([640.0, 500.0]);
            let size = [size[0], size[1] + if f.menus.is_empty() { 0.0 } else { hands::MENU_HEIGHT }];
            let builder = ViewportBuilder::default()
                .with_title(figure_title(f))
                .with_inner_size(size)
                .with_icon(self.icon.clone());
            let s = &mut self.state;
            let closed = ctx.show_viewport_immediate(figure_viewport(f.id), builder, |ui, _| {
                s.send_keys(ui.ctx());
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    s.figure(ui, f);
                });
                s.show_dialogs(ui.ctx(), Some(f.id));
                ui.ctx().input(|i| i.viewport().close_requested())
            });
            if closed && f.window {
                self.state.actions.push(Action::Close(f.id));
            } else if closed {
                self.windows.remove(&f.id);
                self.state.actions.push(Action::Open(Tab::Figure(f.id)));
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        self.state.send_keys(&ctx);
        self.follow_keyboard(&ctx);
        self.turn_keys(&ctx);
        // The prompt has its own functions for some keys, so it is first.
        let prompt = self.at_prompt(&ctx);
        if !prompt {
            self.menu_keys(&ctx);
        }
        egui::Panel::top("bar").show(ui, |ui| self.bar(ui));
        self.finder_bar(ui);
        self.state.command.wrap = self.settings.wraps();
        let mut style = Style::from_egui(ui.style());
        style.tab.focused.outline_color = ui.visuals().selection.bg_fill;
        style.tab.focused.bg_fill = ui.visuals().selection.bg_fill.gamma_multiply(0.5);
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            DockArea::new(&mut self.dock)
                .style(style)
                .show_leaf_close_all_buttons(false)
                .show_leaf_collapse_buttons(false)
                .show_inside(ui, &mut Panes(&mut self.state));
        });
        if prompt {
            self.menu_keys(&ctx);
        }
        self.figure_windows(&ctx);
        self.state.show_dialogs(&ctx, None);
        self.keys_window(&ctx);
        about::window(&ctx, &mut self.about_open);
        for key in self.settings.window(&ctx) {
            self.state.engine.setting_changed(key);
            self.state.command.prompts = self.settings.prompts();
        }
        self.act();
        self.take_shots(&ctx);
    }

    /// Shows the menus in the menu bar of the system. Only for the main thread.
    pub fn use_native_menus(&mut self, ctx: &Context) {
        #[cfg(target_os = "macos")]
        {
            self.native = Some(mac::Bar::new(ctx));
        }
        let _ = ctx;
    }
    fn has_native_menus(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.native.is_some();
        #[cfg(not(target_os = "macos"))]
        false
    }
    fn native_menus(&mut self, ctx: &Context) {
        #[cfg(target_os = "macos")]
        if let Some(mut bar) = self.native.take() {
            for what in bar.chosen() {
                self.perform(ctx, &what);
            }
            bar.sync(self.menus(ctx, true));
            self.native = Some(bar);
        }
        let _ = ctx;
    }

    /// Work that is also necessary while the window is hidden.
    pub fn work(&mut self, ctx: &Context) {
        self.wake = ctx.clone();
        self.guard_close(ctx);
        self.read_events(ctx);
        self.serve_remote(ctx);
        self.come_to_front(ctx);
        self.native_menus(ctx);
        if std::mem::take(&mut self.ask_folder) {
            self.select_folder();
        }
        if self.state.ready
            && self.state.running.is_none()
            && let Some(f) = self.folder.take()
        {
            self.state.actions.push(Action::Folder(f));
        }
        self.act();
        while let Ok((id, answer)) = self.files.1.try_recv() {
            self.state.reply(ctx, id, answer);
        }
        for (id, answer) in std::mem::take(&mut self.state.answers) {
            self.answer(id, answer);
        }
        self.state.finish_paste(ctx);
        let s = &mut self.state;
        s.busy = if s.engine.is_busy() { s.busy.or(Some(Instant::now())) } else { None };
        if s.busy.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        s.stopping &= s.busy.is_some() || s.running.is_some();
        if self.state.stopping {
            // Again until the end, because a command that was just sent does not run yet.
            self.state.engine.interrupt();
            ctx.request_repaint_after(Duration::from_millis(20));
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        self.work(ctx);
        self.tend(ctx, frame.winit_window().map(|w| &**w));
    }
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.show(ui);
    }
    fn raw_input_hook(&mut self, _: &Context, input: &mut egui::RawInput) {
        if cfg!(target_os = "macos") {
            control_clicks(&mut input.events, &mut self.control_click);
        }
        self.state.take_paste(&mut input.events);
    }
    fn on_exit(&mut self) {
        if let Some(f) = self.unsaved.as_ref().filter(|_| !self.leaving)
            && let Err(e) = Doc::keep_unsaved(f, self.state.docs.values())
        {
            eprintln!("eigenkreide: changes in the editor are lost: {e}");
        }
        self.save_window();
        self.state.engine.close();
        self.leave_bench();
    }
}

fn title(tab: &Tab) -> String {
    match tab {
        Tab::Command => "Commands".into(),
        Tab::Workbench => "Workbench".into(),
        Tab::Variable(name) => name.clone(),
        Tab::Figure(_) => "Figure".into(),
        Tab::Files => "Files".into(),
        Tab::Editor(_) => "Editor".into(),
    }
}

impl State {
    /// The start of the command, or of the slow callback, that runs now.
    fn works(&self) -> Option<Instant> {
        self.running.or(self.busy.filter(|t| t.elapsed() >= SLOW))
    }
    /// No other part of the main window has the keyboard.
    fn prompt_can_focus(&self, ctx: &Context) -> bool {
        ctx.memory(|m| m.focused()).is_none_or(|f| Some(f) == self.command.id)
    }
    /// Gives the text of the clipboard to the programs that asked for it.
    fn take_paste(&mut self, events: &mut Vec<egui::Event>) {
        let text = |e: &egui::Event| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None };
        if self.paste_asked.is_some()
            && let Some((k, t)) = events.iter().enumerate().find_map(|(k, e)| Some((k, text(e)?)))
        {
            events.remove(k);
            self.give_paste(&t);
        }
    }
    fn give_paste(&mut self, text: &str) {
        self.paste_asked = None;
        for reply in self.pastes.drain(..) {
            let _ = reply.send(text.to_owned());
        }
    }
    /// No event comes for a clipboard without text.
    fn finish_paste(&mut self, ctx: &Context) {
        let Some((begin, frames)) = &mut self.paste_asked else { return };
        *frames += 1;
        if *frames > PASTE_FRAMES && begin.elapsed() > PASTE_TIME {
            self.give_paste("");
        } else {
            ctx.request_repaint();
        }
    }
    /// Gives the keyboard back to the text field that lost it to a menu.
    fn return_keyboard(&self, ctx: &Context) {
        if let Some((id, range)) = self.field.filter(|_| ctx.memory(|m| m.focused().is_none())) {
            if let Some(mut t) = egui::text_edit::TextEditState::load(ctx, id) {
                t.cursor.set_char_range(range);
                t.store(ctx, id);
            }
            ctx.memory_mut(|m| m.request_focus(id));
        }
    }
    /// Gives the keys of the menus to the text field of this window.
    fn send_keys(&mut self, ctx: &Context) {
        let window = ctx.viewport_id();
        if window == ViewportId::ROOT {
            let focus = ctx.memory(|m| m.focused());
            let look = |id| egui::text_edit::TextEditState::load(ctx, id).map(|t| (id, t.cursor.char_range()));
            self.field = focus.and_then(look).or(self.field);
            if std::mem::take(&mut self.returns) {
                self.return_keyboard(ctx);
            }
            let edits = |e: &egui::Event| matches!(e, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_));
            if self.edit_comes && ctx.input(|i| i.events.iter().any(edits)) {
                self.edit_comes = false;
                self.return_keyboard(ctx);
            }
        }
        let (now, later) = std::mem::take(&mut self.keys).into_iter().partition(|k| k.0 == window);
        self.keys = later;
        let now: Vec<(ViewportId, egui::Event)> = now;
        if !now.is_empty() {
            self.return_keyboard(ctx);
            ctx.input_mut(|i| i.events.extend(now.into_iter().map(|k| k.1)));
        }
    }
    /// Gives an answer to the interpreter, or keeps it for this program.
    fn reply(&mut self, ctx: &Context, id: u64, answer: Input) {
        if id >= OWN {
            self.answers.push((id, answer));
            ctx.request_repaint();
        } else {
            self.post(ctx, id, answer);
        }
    }
    /// Shows the dialogs that belong to the window of a figure, or all others.
    fn show_dialogs(&mut self, ctx: &Context, figure: Option<usize>) {
        let mut all = std::mem::take(&mut self.dialogs);
        let windows = self.figures.clone();
        all.retain_mut(|d| {
            let own = windows.iter().find(|f| f.window && f.id as u64 == d.ask.figure).map(|f| f.id);
            if own != figure {
                return true;
            }
            let answer = d.show(ctx);
            let open = answer.is_none();
            if let Some(a) = answer {
                self.reply(ctx, d.ask.id, a);
            }
            open
        });
        self.dialogs = all;
    }
}

fn figure_viewport(n: usize) -> ViewportId {
    ViewportId::from_hash_of(("figure", n))
}

fn figure_title(f: &Figure) -> String {
    match (f.numbered && f.number > 0, f.name.is_empty()) {
        (true, true) => format!("Figure {}", f.number),
        (true, false) => format!("Figure {}: {}", f.number, f.name),
        (false, true) => "Figure".into(),
        (false, false) => f.name.clone(),
    }
}

struct Panes<'a>(&'a mut State);

impl Panes<'_> {
    /// The menu of the tab of a file; the dock adds its own items.
    fn file_menu(&mut self, ui: &mut Ui, id: usize) {
        let s = &mut *self.0;
        let path = s.docs.get(&id).and_then(|d| d.path.as_deref());
        paths::items(ui, path, "This file is not saved yet.");
        let here = path.filter(|p| s.files.holds(p));
        let reveal = ui.add_enabled(here.is_some(), egui::Button::new("Reveal in Files"));
        if reveal.on_disabled_hover_text("The file is not in the current folder.").clicked() {
            s.actions.extend(here.map(|p| Action::Reveal(p.into())));
            ui.close();
        }
        ui.separator();
        if ui.add_enabled(s.docs.len() > 1, egui::Button::new("Close Others")).clicked() {
            s.actions.push(Action::CloseOthers(id));
            ui.close();
        }
    }
}

impl TabViewer for Panes<'_> {
    type Tab = Tab;

    fn id(&mut self, tab: &mut Tab) -> egui::Id {
        egui::Id::unique(match tab {
            Tab::Figure(id) => format!("figure {id}"),
            Tab::Editor(id) => format!("editor {id}"),
            _ => title(tab),
        })
        .with(matches!(tab, Tab::Variable(_)))
    }
    fn title(&mut self, tab: &mut Tab) -> WidgetText {
        let named = |id: usize| self.0.figures.iter().find(|f| f.id == id).map(figure_title);
        match tab {
            Tab::Figure(n) => named(*n).unwrap_or_else(|| title(tab)).into(),
            Tab::Editor(id) => {
                self.0.docs.get(id).map_or("Editor".into(), |d| {
                    format!("{}{}", if d.is_changed() { "• " } else { "" }, d.name()).into()
                })
            }
            _ => title(tab).into(),
        }
    }
    fn ui(&mut self, ui: &mut Ui, tab: &mut Tab) {
        let s = &mut *self.0;
        match tab {
            Tab::Command => {
                if !s.command.uses_history() {
                    s.history.look();
                }
                s.command.works = s.works().is_some();
                s.command.show(ui, &s.history, s.running.is_some(), &mut s.actions);
            }
            Tab::Workbench => workspace(ui, &s.workspace, &mut s.actions),
            Tab::Files => s.files.show(ui, s.running.is_some(), &mut s.actions),
            Tab::Editor(id) => {
                if let Some(d) = s.docs.get_mut(id) {
                    d.show(ui, *id, s.running.is_some(), &mut s.actions);
                }
            }
            Tab::Variable(name) => match s.workspace.iter().find(|v| v.name == *name) {
                Some(v) => table::variable(ui, v, &mut s.actions),
                None => drop(ui.label(format!("{name} does not exist now."))),
            },
            Tab::Figure(n) => {
                let figures = s.figures.clone();
                if let Some(f) = figures.iter().find(|f| f.id == *n) {
                    s.figure(ui, f);
                }
            }
        }
    }
    fn on_close(&mut self, tab: &mut Tab) -> OnCloseResponse {
        if let Tab::Editor(id) = tab {
            if self.0.docs.get(id).is_some_and(Doc::is_changed) {
                self.0.actions.push(Action::CloseDoc(*id));
                return OnCloseResponse::Ignore;
            }
            self.0.docs.remove(id);
        }
        let Tab::Figure(n) = tab else { return OnCloseResponse::Close };
        // The tab goes away when the program has deleted the figure.
        self.0.actions.push(Action::Close(*n));
        OnCloseResponse::Ignore
    }
    fn context_menu(&mut self, ui: &mut Ui, tab: &mut Tab, _: egui_dock::NodePath) {
        if let Tab::Editor(id) = tab {
            return self.file_menu(ui, *id);
        }
        let Tab::Figure(n) = tab else { return };
        if ui.button("Open in a window").clicked() {
            self.0.actions.push(Action::PullOut(*n));
            ui.close();
        }
        let number = self.0.figures.iter().find(|f| f.id == *n).map_or(0, |f| f.number);
        if let Some(n) = Some(number).filter(|n| *n > 0) {
            for kind in ["pdf", "svg", "png"] {
                if ui.button(format!("Export as {}...", kind.to_uppercase())).clicked() {
                    self.0.actions.push(Action::Edit(format!("exportgraphics(figure({n}), 'figure{n}.{kind}')")));
                    ui.close();
                }
            }
        }
    }
    fn clear_background(&self, tab: &Tab) -> bool {
        !matches!(tab, Tab::Figure(_))
    }
    fn scroll_bars(&self, _: &Tab) -> [bool; 2] {
        [false, false]
    }
}

/// On macOS, a click with Control is a right-click; `held` is true until the button goes up.
fn control_clicks(events: &mut [egui::Event], held: &mut bool) {
    for e in events {
        if let egui::Event::PointerButton { button: b @ egui::PointerButton::Primary, pressed, modifiers, .. } = e {
            if *pressed {
                *held = modifiers.ctrl;
            }
            if *held {
                *b = egui::PointerButton::Secondary;
            }
        }
    }
}

/// The end of a text that is too wide, with "..." before it.
fn end_of(ui: &Ui, text: &str, width: f32) -> String {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let fits = |t: &str| {
        let size = ui.painter().layout_no_wrap(t.to_owned(), font.clone(), egui::Color32::WHITE).size();
        size.x <= width
    };
    if fits(text) {
        return text.to_owned();
    }
    let places: Vec<usize> = text.char_indices().map(|c| c.0).collect();
    let short = |k: usize| format!("...{}", &text[places[k]..]);
    let first = (0..places.len()).collect::<Vec<_>>().partition_point(|k| !fits(&short(*k)));
    if first < places.len() { short(first) } else { "...".into() }
}

/// The height of a line in a table.
fn row_height(ui: &Ui) -> f32 {
    let height = |s| ui.text_style_height(&s);
    height(egui::TextStyle::Body).max(height(egui::TextStyle::Monospace)) + 4.0
}

fn workspace(ui: &mut Ui, variables: &[Variable], actions: &mut Vec<Action>) {
    use egui_extras::{Column, TableBuilder};
    if variables.is_empty() {
        ui.weak("No variables");
        return;
    }
    let height = row_height(ui);
    TableBuilder::new(ui)
        .striped(true)
        .sense(egui::Sense::click())
        .column(Column::initial(80.0).resizable(true).clip(true))
        .column(Column::initial(70.0).resizable(true).clip(true))
        .column(Column::remainder().clip(true))
        .header(height, |mut h| {
            for t in ["Name", "Size", "Value"] {
                h.col(|ui| drop(ui.strong(t)));
            }
        })
        .body(|body| {
            body.rows(height, variables.len(), |mut row| {
                let v = &variables[row.index()];
                let cell = |ui: &mut Ui, t: RichText| drop(ui.add(egui::Label::new(t).selectable(false).truncate()));
                row.col(|ui| cell(ui, RichText::new(&v.name).monospace()));
                row.col(|ui| cell(ui, kreide_engine::size_text(&v.dims).into()));
                row.col(|ui| cell(ui, RichText::new(&v.preview)));
                let r = row.response().on_hover_text(format!("{} ({})", v.name, v.class));
                if r.double_clicked() {
                    actions.push(Action::Open(Tab::Variable(v.name.clone())));
                }
            });
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn control_click_is_a_right_click() {
        use eframe::egui::{Event, Modifiers, PointerButton::*, pos2};
        let mut held = false;
        let mut result = |button, pressed, modifiers| {
            let mut e = [Event::PointerButton { pos: pos2(1.0, 1.0), button, pressed, modifiers }];
            super::control_clicks(&mut e, &mut held);
            let [Event::PointerButton { button, .. }] = e else { panic!() };
            button
        };
        assert_eq!(result(Primary, true, Modifiers::CTRL), Secondary);
        assert_eq!(result(Primary, false, Modifiers::NONE), Secondary, "Control went up first");
        assert_eq!(result(Primary, true, Modifiers::NONE), Primary);
        assert_eq!(result(Primary, false, Modifiers::CTRL), Primary);
    }
    #[test]
    fn end_of_a_long_text() {
        let ctx = eframe::egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let path = "/a/long/path/to/the/größte/folder";
            assert_eq!(super::end_of(ui, path, 1e4), path);
            let short = super::end_of(ui, path, 90.0);
            assert!(short.starts_with("...") && short.ends_with("folder") && short.len() < path.len(), "{short}");
            assert_eq!(super::end_of(ui, path, 1.0), "...");
        });
        out.textures_delta.clear();
    }
}
