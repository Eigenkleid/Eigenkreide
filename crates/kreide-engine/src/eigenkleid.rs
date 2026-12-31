// SPDX-License-Identifier: MPL-2.0
use crate::{
    Ask, Change, Clipboard, Completion, Engine, Event, Export, Input, Outcome, State, Touch,
    figure::{Object, Snapshots},
    value::{Value, Variable, texts},
};
use eigenkleid_sys::*;
use std::{
    cell::RefCell,
    ffi::{CString, c_char, c_int, c_void},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

const STACK: usize = 64 << 20;
/// The interpreter waits when this number of events is not read yet.
const MAX_EVENTS: usize = 1000;
/// The time for the window to answer a question about the clipboard.
const CLIPBOARD_TIME: Duration = Duration::from_secs(5);
const MAX_WAIT: Duration = Duration::from_secs(2);
/// The time without a command before the state is saved.
const IDLE: Duration = Duration::from_secs(2);
/// The time between looks at the callbacks of sounds while no command runs.
const LOOK: Duration = Duration::from_millis(100);
/// The most bytes of variables that are saved while the program runs; at its end there is no limit.
const MAX_IDLE_BYTES: usize = 64 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    Complete,
    Incomplete,
    Wrong,
}

/// Tells whether the text is a complete program, without running it.
pub fn check(code: &str) -> Syntax {
    match unsafe { kreide_check(code.as_ptr().cast(), code.len()) } {
        KREIDE_OK => Syntax::Complete,
        KREIDE_INCOMPLETE => Syntax::Incomplete,
        _ => Syntax::Wrong,
    }
}

/// The file with earlier commands, which other programs can use at the same time.
pub struct HistoryFile(*mut kreide_history);
unsafe impl Send for HistoryFile {}

impl HistoryFile {
    /// Without a file, that of the program eigenkleid.
    pub fn open(file: Option<&Path>, limit: usize) -> Option<Self> {
        let file = file.map(|f| c_path(f).ok_or(())).transpose().ok()?;
        let h = unsafe { kreide_history_open(file.as_ref().map_or(std::ptr::null(), |f| f.as_ptr()), limit) };
        (!h.is_null()).then_some(Self(h))
    }
    /// The entries that were not read yet. All come again after another program made the file shorter.
    pub fn read(&mut self) -> Vec<String> {
        texts(|f, u| unsafe { kreide_history_read(self.0, f, u) })
    }
    pub fn add(&mut self, entry: &str) {
        unsafe { kreide_history_add(self.0, entry.as_ptr().cast(), entry.len()) }
    }
}
impl Drop for HistoryFile {
    fn drop(&mut self) {
        unsafe { kreide_history_free(self.0) }
    }
}

/// The settings file that this program shares with the program eigenkleid.
#[derive(Clone, Debug)]
pub struct ConfigFile(PathBuf);

impl ConfigFile {
    pub fn new(file: PathBuf) -> Self {
        Self(file)
    }
    /// The file of the user, except when EIGENKLEID_CONFIG is empty.
    pub fn of_user() -> Option<Self> {
        let name = texts(|f, u| unsafe { kreide_settings_file(f, u) }).pop()?;
        (!name.is_empty()).then(|| Self(name.into()))
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    /// The correct values of the key.
    pub fn get(&self, key: &str) -> Vec<String> {
        let (Some(file), Ok(key)) = (c_path(&self.0), CString::new(key)) else { return Vec::new() };
        texts(|f, u| unsafe { kreide_settings_get(file.as_ptr(), key.as_ptr(), f, u) })
    }
    /// No values give the usual ones back.
    pub fn set(&self, key: &str, values: &[&str]) -> Result<(), String> {
        let c = |s: &str| CString::new(s).map_err(|_| "A value contains a zero character".to_owned());
        let file = c_path(&self.0).ok_or("The name of the file is not valid")?;
        let (key, values) = (c(key)?, values.iter().map(|v| c(v)).collect::<Result<Vec<_>, _>>()?);
        let list: Vec<_> = values.iter().map(|v| v.as_ptr()).collect();
        let error =
            texts(|f, u| unsafe { kreide_settings_set(file.as_ptr(), key.as_ptr(), list.as_ptr(), list.len(), f, u) });
        error.into_iter().next().map_or(Ok(()), Err)
    }
}

/// The interpreter and its events, for the interrupt and for input; None before the start and after the end.
struct Running(Option<(*mut kreide_engine, *mut kreide_queue)>);
unsafe impl Send for Running {}

enum Request {
    Eval(String),
    /// New views are in the list of changes, or an event came.
    Look,
    Complete(String),
    Rehash,
    Setting(String),
    Keep(Box<State>),
}

type Changes = Arc<Mutex<Vec<Change>>>;

/// EigenKleid in this process, on a thread of its own.
pub struct EigenKleid {
    requests: Option<Sender<Request>>,
    changes: Changes,
    events: Receiver<Event>,
    running: Arc<Mutex<Running>>,
    closing: Arc<AtomicBool>,
    saving: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl EigenKleid {
    /// wake is called on the interpreter thread after each new event.
    pub fn start(folder: &Path, wake: impl Fn() + Send + 'static) -> Self {
        Self::start_with(folder, None, None, wake)
    }
    /// Uses the settings and runs their startup script. Then restores the variables of the state, and saves them after
    /// commands and at the end.
    pub fn start_with(
        folder: &Path,
        state: Option<State>,
        config: Option<ConfigFile>,
        wake: impl Fn() + Send + 'static,
    ) -> Self {
        let (request, requests) = channel();
        let changes = Changes::default();
        let (sender, events) = sync_channel(MAX_EVENTS);
        let closing = Arc::new(AtomicBool::new(false));
        let close = closing.clone();
        let running = Arc::new(Mutex::new(Running(None)));
        let saving = Arc::new(AtomicBool::new(false));
        let keeper =
            Keeper { folder: folder.to_path_buf(), state, saving: saving.clone(), changed: false, waiting: false };
        let (shared, list) = (running.clone(), changes.clone());
        let busy = Arc::new(AtomicBool::new(false));
        let callback = busy.clone();
        let thread = std::thread::Builder::new()
            .name("interpreter".into())
            .stack_size(STACK)
            .spawn(move || run(&requests, &shared, &close, &callback, sender, Box::new(wake), list, keeper, config))
            .expect("the interpreter thread must start");
        Self { requests: Some(request), changes, events, running, closing, saving, busy, thread: Some(thread) }
    }
}

impl Engine for EigenKleid {
    fn eval(&self, code: &str) {
        if let Some(r) = &self.requests {
            let _ = r.send(Request::Eval(code.to_owned()));
        }
    }
    fn interrupt(&self) {
        if let Running(Some((e, _))) = *self.running.lock().unwrap() {
            unsafe { kreide_interrupt(e) }
        }
    }
    fn interrupt_cleanup(&self) {
        if let Running(Some((e, _))) = *self.running.lock().unwrap() {
            unsafe { kreide_interrupt_cleanup(e) }
        }
    }
    fn adjust(&self, change: Change) {
        let mut list = self.changes.lock().unwrap();
        list.retain(|c| c.axes != change.axes);
        list.push(change);
        if let Some(r) = &self.requests {
            let _ = r.send(Request::Look);
        }
    }
    fn post(&self, target: u64, input: Input) -> u64 {
        let number = match *self.running.lock().unwrap() {
            Running(Some((_, queue))) => post(queue, target, input),
            Running(None) => 0,
        };
        if let Some(r) = self.requests.as_ref().filter(|_| number > 0) {
            let _ = r.send(Request::Look);
        }
        number
    }
    fn answer(&self, number: u64, line: Option<&str>) {
        if let Running(Some((_, queue))) = *self.running.lock().unwrap() {
            let (text, length) = line.map_or((std::ptr::null(), 0), |l| (l.as_ptr().cast(), l.len()));
            unsafe { kreide_answer(queue, number, text, length) }
        }
    }
    fn complete(&self, text: &str) {
        if let Some(r) = &self.requests {
            let _ = r.send(Request::Complete(text.to_owned()));
        }
    }
    fn files_changed(&self) {
        if let Some(r) = &self.requests {
            let _ = r.send(Request::Rehash);
        }
    }
    fn keep(&self, state: State) {
        if let Some(r) = &self.requests {
            let _ = r.send(Request::Keep(Box::new(state)));
        }
    }
    fn setting_changed(&self, key: &str) {
        if let Some(r) = &self.requests {
            let _ = r.send(Request::Setting(key.to_owned()));
        }
    }
    fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed)
    }
    fn poll(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
    fn close(&mut self) {
        self.requests = None;
        self.closing.store(true, Ordering::Relaxed);
        let Some(t) = self.thread.take() else { return };
        let begin = Instant::now();
        // A long builtin function cannot be interrupted; its thread then ends with the process.
        while !t.is_finished() && (begin.elapsed() < MAX_WAIT || self.saving.load(Ordering::Relaxed)) {
            self.interrupt();
            while self.poll().is_some() {}
            std::thread::sleep(Duration::from_millis(2));
        }
        if t.is_finished() {
            let _ = t.join();
        }
    }
}

impl Drop for EigenKleid {
    fn drop(&mut self) {
        self.close();
    }
}

fn post(queue: *mut kreide_queue, target: u64, input: Input) -> u64 {
    let (mut kind, mut values, mut words) = (1, vec![], None);
    let none = f64::NAN;
    let (mut at, mut button, mut twice, mut data, mut amount) = ([none; 2], 1, false, None, 0.0);
    let (mut character, mut name, mut held, mut cancelled) = (String::new(), String::new(), [false; 4], false);
    let (mut rows, mut cell) = (0, [0; 2]);
    let count = |k: usize| c_int::try_from(k + 1).unwrap_or(0);
    // The values of ui::Event::Kind.
    match input {
        Input::Press => kind = 0,
        Input::Switch(on) => values.push(f64::from(u8::from(on))),
        Input::Slide { value, end } => {
            kind = if end { 1 } else { 2 };
            values.push(value);
        }
        Input::Text(t) => words = Some(t),
        Input::Typing(t) => (kind, words) = (2, Some(t)),
        Input::Select(k) => values = k.into_iter().map(|k| k as f64 + 1.0).collect(),
        Input::Nodes(ids) => values = ids.into_iter().map(|k| k as f64).collect(),
        Input::Cells(all) => {
            rows = all.len();
            values = [0, 1].iter().flat_map(|k| all.iter().map(|c| c[*k] as f64 + 1.0)).collect();
        }
        Input::Edit(at, text) => (kind, cell, words) = (14, at.map(count), Some(text)),
        Input::Tick(at, on) => {
            (kind, cell) = (14, at.map(count));
            values.push(f64::from(u8::from(on)));
        }
        Input::Move(to) => (kind, at) = (13, to),
        Input::Size(s) => (kind, at) = (10, s.map(f64::from)),
        Input::Close => kind = 11,
        Input::Mouse(m) => {
            kind = match m.touch {
                Touch::Down => 4,
                Touch::Up => 5,
                Touch::Move => 6,
            };
            (at, button, twice, data, held) = (m.at, c_int::from(m.button), m.twice, m.data, m.modifiers);
        }
        Input::Scroll(steps) => (kind, amount) = (7, steps),
        Input::Key(k) => {
            kind = if k.down { 8 } else { 9 };
            (character, name, held) = (k.character, k.name, k.modifiers);
        }
        Input::Reply { texts, indices } => {
            kind = 12;
            words = (!texts.is_empty()).then(|| texts.join("\u{1f}"));
            values = indices.into_iter().map(|k| k as f64 + 1.0).collect();
        }
        Input::Cancel => (kind, cancelled) = (12, true),
    }
    let texts = words.is_some();
    let text = words.unwrap_or_default();
    let (character, key) = (CString::new(character).unwrap_or_default(), CString::new(name).unwrap_or_default());
    let input = kreide_input {
        kind,
        object: target,
        values: values.as_ptr(),
        count: values.len(),
        rows,
        cell,
        texts: texts.into(),
        text: text.as_ptr().cast(),
        length: text.len(),
        x: at[0],
        y: at[1],
        button,
        twice: twice.into(),
        placed: data.is_some().into(),
        data: data.unwrap_or_default(),
        amount,
        character: character.as_ptr(),
        key: key.as_ptr(),
        modifiers: (0..4).map(|k| c_int::from(held[k]) << k).sum(),
        cancelled: cancelled.into(),
    };
    unsafe { kreide_post(queue, &input) }
}

/// Saves and restores the state on the interpreter thread.
struct Keeper {
    /// The working directory at the start.
    folder: PathBuf,
    state: Option<State>,
    saving: Arc<AtomicBool>,
    /// A command ran after the last save.
    changed: bool,
    /// The save after the next idle time is still to do.
    waiting: bool,
}

extern "C" fn add_text(user: *mut c_void, text: *const c_char, length: usize) {
    let bytes = if length == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(text.cast::<u8>(), length) } };
    unsafe { &mut *user.cast::<Vec<String>>() }.push(String::from_utf8_lossy(bytes).into_owned());
}

fn c_path(p: &Path) -> Option<CString> {
    CString::new(p.as_os_str().as_encoded_bytes()).ok()
}

/// The folder for matlabroot that belongs to a program file: in an application of macOS, after an installation, or
/// in the folder of the build, where the tests are some levels deeper.
fn install_folder(program: &Path) -> Option<PathBuf> {
    let program = program.canonicalize().ok()?;
    let folder = program.parent()?;
    let packed = ["../Resources", "../share/eigenkreide"].map(|p| folder.join(p));
    let built = folder.ancestors().take(6).map(Path::to_path_buf);
    packed.into_iter().chain(built).find_map(|p| p.join("eigenkleid-root").canonicalize().ok().filter(|f| f.is_dir()))
}

/// Whether a path is in the folder toolbox of matlabroot, which has the functions of the library but no real files.
pub fn is_built_in(path: &Path) -> bool {
    let folder = std::env::current_exe().ok().and_then(|p| install_folder(&p));
    folder.is_some_and(|f| path.starts_with(f.join("toolbox")))
}

/// Whether the C++ code of the program keeps lists of free small blocks.
pub fn small_blocks() -> bool {
    unsafe { kreide_small_blocks() != 0 }
}

impl Keeper {
    /// Gives the text to show.
    fn restore(&mut self, engine: *mut kreide_engine) -> String {
        let Some(s) = &mut self.state else { return String::new() };
        let mut text = s.note.take().unwrap_or_default();
        let file = s.workspace();
        if !s.keeps() || !file.exists() {
            return text;
        }
        let Some(path) = c_path(&file) else { return text };
        if unsafe { kreide_load(engine, path.as_ptr()) } != KREIDE_OK {
            match s.put_aside() {
                Ok(p) => text += &format!("The file is now {}.\n", p.display()),
                Err(e) => {
                    text += &format!("The variables of this session are not kept: {e}\n");
                    self.state = None;
                }
            }
        } else if !s.missing.is_empty() {
            text += &format!("Variables that were not saved: {}\n", s.missing.join(", "));
        }
        text
    }
    fn save(&mut self, engine: *mut kreide_engine, most: usize) -> Result<(), String> {
        let Some(s) = self.state.as_mut().filter(|s| s.keeps() && self.changed) else { return Ok(()) };
        s.directory = std::env::current_dir().ok();
        let mut missing: Vec<String> = Vec::new();
        let path = c_path(&s.workspace()).ok_or("the name of the folder is not valid")?;
        let user = (&raw mut missing).cast();
        match unsafe { kreide_save(engine, path.as_ptr(), most, add_text, user) } {
            KREIDE_OK => {
                s.missing = missing;
                self.changed = false;
            }
            KREIDE_LARGE => {}
            _ => return Err(format!("{} was not written", s.workspace().display())),
        }
        s.write().map_err(|e| e.to_string())
    }
    fn take(&mut self, state: State) {
        self.state = Some(state);
        self.changed = true;
    }
    fn save_all(&mut self, engine: *mut kreide_engine) {
        self.saving.store(true, Ordering::Relaxed);
        let r = self.save(engine, 0);
        self.saving.store(false, Ordering::Relaxed);
        if let Err(e) = r {
            eprintln!("eigenkreide: the workspace is not saved: {e}");
        }
    }
    /// The save before exit clears the variables; no later save may replace it.
    fn leave(&mut self, engine: *mut kreide_engine) {
        self.changed = true;
        self.save_all(engine);
        self.changed = false;
    }
}

struct Host {
    keeper: Keeper,
    engine: *mut kreide_engine,
    queue: *mut kreide_queue,
    events: SyncSender<Event>,
    wake: Box<dyn Fn() + Send>,
    snapshots: Snapshots,
    changes: Changes,
    /// The search path that was sent.
    path: RefCell<Vec<String>>,
}

impl Host {
    fn send(&self, e: Event) {
        let _ = self.events.send(e);
        (self.wake)();
    }
    /// Gives the interpreter the views that the user changed; false when there are none.
    fn apply_changes(&self) -> bool {
        let list = std::mem::take(&mut *self.changes.lock().unwrap());
        for c in &list {
            let root = Object::new(unsafe { kreide_root(self.engine) });
            if let Some(a) = root.and_then(|r| r.find(c.axes)) {
                a.adjust(c);
            }
        }
        !list.is_empty()
    }
    fn done(&self) -> u64 {
        if self.queue.is_null() { 0 } else { unsafe { kreide_events_done(self.queue) } }
    }
    fn send_figures(&mut self) {
        self.apply_changes();
        let figures = self.snapshots.take(self.engine, self.done(), None);
        self.send(Event::Figures(Arc::new(figures)));
    }
    fn export(&mut self, text: &str) -> Result<(), String> {
        self.apply_changes();
        let mut lines = text.splitn(5, '\n');
        let mut next = || lines.next().unwrap_or_default();
        let id = next().parse().unwrap_or(0);
        let axes: usize = next().parse().unwrap_or(0);
        let dots_per_inch = next().parse().unwrap_or(150.0);
        let crop = next() == "1";
        let path = next().into();
        let figures = self.snapshots.take(self.engine, self.done(), Some(id));
        let mut figure = figures.into_iter().find(|f| f.id == id).ok_or("the figure does not exist")?;
        if axes != 0 {
            figure.axes.retain(|a| a.id == axes);
            figure.title = Default::default();
        }
        let (reply, answer) = channel();
        self.send(Event::Export(Export { figure, path, dots_per_inch, crop, reply }));
        answer.recv().unwrap_or_else(|_| Err("no program shows figures".into()))
    }
    fn clipboard(&self, copy: Option<String>) -> Result<String, String> {
        let (reply, answer) = channel();
        self.send(Event::Clipboard(Clipboard { copy, reply }));
        answer.recv_timeout(CLIPBOARD_TIME).map_err(|_| "clipboard: the window did not answer".into())
    }
    fn send_workspace(&self) {
        let mut names = texts(|f, u| unsafe { kreide_names(self.engine, f, u) });
        names.sort_by_key(|n| n.to_lowercase());
        let get = |n: String| {
            let c = CString::new(n.as_str()).ok()?;
            Some(Variable::new(n, Value::new(unsafe { kreide_get(self.engine, c.as_ptr()) })?))
        };
        self.send(Event::Workspace(names.into_iter().filter_map(get).collect()));
        let path = texts(|f, u| unsafe { kreide_path(self.engine, f, u) });
        if *self.path.borrow() != path {
            self.send(Event::Path(path.iter().map(PathBuf::from).collect()));
            self.path.replace(path);
        }
    }
}

extern "C" fn on_event(user: *mut c_void, kind: c_int, text: *const c_char, length: usize) {
    // The interpreter calls this only on its own thread, inside kreide_new or kreide_eval.
    let host = unsafe { &mut *user.cast::<Host>() };
    if kind == KREIDE_REFRESH {
        return host.send_figures();
    }
    if kind == KREIDE_LEAVE {
        return host.keeper.leave(host.engine);
    }
    if kind == KREIDE_CLEAR {
        return host.send(Event::Clear);
    }
    let bytes = if length == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(text.cast::<u8>(), length) } };
    let text = String::from_utf8_lossy(bytes).into_owned();
    if kind == KREIDE_EXPORT {
        if let Err(e) = host.export(&text) {
            let e = format!("The export failed: {e}");
            unsafe { kreide_fail(host.engine, e.as_ptr().cast(), e.len()) };
        }
        return;
    }
    if kind == KREIDE_COPY || kind == KREIDE_PASTE {
        match host.clipboard((kind == KREIDE_COPY).then_some(text)) {
            Ok(t) => unsafe { kreide_paste(host.engine, t.as_ptr().cast(), t.len()) },
            Err(e) => unsafe { kreide_fail(host.engine, e.as_ptr().cast(), e.len()) },
        }
        return;
    }
    if kind == KREIDE_READ {
        host.send_workspace();
    }
    host.send(match kind {
        KREIDE_READ => {
            let (number, prompt) = text.split_once('\n').unwrap_or((&text, ""));
            Event::Read { number: number.parse().unwrap_or(0), prompt: prompt.into() }
        }
        KREIDE_READ_END => Event::ReadEnd(text.parse().unwrap_or(0)),
        KREIDE_REQUEST => Event::Ask(Box::new(Ask::read(&text))),
        KREIDE_PAUSE => Event::Pause(text == "1"),
        KREIDE_PLACE => {
            let (line, file) = text.split_once('\n').unwrap_or((&text, ""));
            Event::Place { file: (!file.is_empty()).then(|| file.into()), line: line.parse().unwrap_or(0) }
        }
        KREIDE_WITHDRAW => Event::Withdraw(text.parse().unwrap_or(0)),
        _ => Event::Output { text, error: kind == KREIDE_ERROR },
    });
}

/// Uses the settings and runs their script; gives its result.
fn start_script(host: &Host, engine: *mut kreide_engine, config: &CString) -> c_int {
    let script = texts(|f, u| unsafe { kreide_settings_start(engine, config.as_ptr(), f, u) }).pop();
    let Some(code) = script.map(|s| format!("run('{}');", s.replace('\'', "''"))) else { return KREIDE_OK };
    let result = unsafe { kreide_eval(engine, code.as_ptr().cast(), code.len()) };
    if result == KREIDE_INTERRUPTED {
        host.send(Event::Output { text: "Interrupted\n".into(), error: true });
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn run(
    requests: &Receiver<Request>,
    shared: &Mutex<Running>,
    closing: &AtomicBool,
    busy: &AtomicBool,
    events: SyncSender<Event>,
    wake: Box<dyn Fn() + Send>,
    changes: Changes,
    keeper: Keeper,
    config: Option<ConfigFile>,
) {
    let snapshots = Snapshots::default();
    let host = Box::into_raw(Box::new(Host {
        keeper,
        engine: std::ptr::null_mut(),
        queue: std::ptr::null_mut(),
        events,
        wake,
        snapshots,
        changes,
        path: RefCell::default(),
    }));
    let engine = unsafe { kreide_new(on_event, host.cast()) };
    if engine.is_null() {
        let text = "error: the interpreter did not start\n".to_owned();
        unsafe { Box::from_raw(host) }.send(Event::Output { text, error: true });
        return;
    }
    let queue = unsafe { kreide_events(engine) };
    unsafe { ((*host).engine, (*host).queue) = (engine, queue) };
    if let Some(f) = c_path(unsafe { &(*host).keeper.folder }) {
        unsafe { kreide_folder(engine, f.as_ptr()) };
    }
    if let Some(f) = std::env::current_exe().ok().and_then(|p| install_folder(&p)).as_deref().and_then(c_path) {
        unsafe { kreide_install_folder(engine, f.as_ptr()) };
    }
    shared.lock().unwrap().0 = Some((engine, queue));
    let config = config.as_ref().and_then(|c| c_path(&c.0));
    // An exit in the startup script must not replace the variables of the last session.
    let state = unsafe { (*host).keeper.state.take() };
    let mut exits = config.as_ref().is_some_and(|c| unsafe { start_script(&*host, engine, c) } == KREIDE_EXIT);
    if !exits {
        unsafe { (*host).keeper.state = state };
        let text = unsafe { (*host).keeper.restore(engine) };
        if !text.is_empty() {
            unsafe { (*host).send(Event::Output { text, error: false }) };
        }
        unsafe { (*host).send_workspace() };
        unsafe { (*host).send_figures() };
        unsafe { (*host).send(Event::Ready) };
    }
    let mut last = Instant::now();
    // Callbacks ran after the last list of variables, which was sent at this time.
    let (mut old, mut sent) = (false, Instant::now());
    // A timer ran after the last list of figures.
    let mut drawn = false;
    // False ends the loop.
    let mut callbacks = move |last: &mut Instant| {
        let host = unsafe { &mut *host };
        let timer = unsafe { kreide_timer_seconds(engine) } <= 0.0;
        let some = timer || unsafe { kreide_events_waiting(queue) } > 0;
        busy.store(some, Ordering::Relaxed);
        let result = unsafe { kreide_idle(engine) };
        busy.store(false, Ordering::Relaxed);
        if result == KREIDE_INTERRUPTED {
            host.send(Event::Output { text: "Interrupted\n".into(), error: true });
        }
        if some {
            old = true;
            (host.keeper.changed, host.keeper.waiting) = (true, true);
            *last = Instant::now();
        }
        drawn |= timer;
        if old && sent.elapsed() >= LOOK {
            (old, sent) = (false, Instant::now());
            host.send_workspace();
            if std::mem::take(&mut drawn) {
                host.send_figures();
            }
        }
        result != KREIDE_EXIT
    };
    while !exits {
        let timer = unsafe { kreide_timer_seconds(engine) }.clamp(0.0, LOOK.as_secs_f64());
        let request = match requests.recv_timeout(Duration::from_secs_f64(timer)) {
            Ok(r) => r,
            Err(RecvTimeoutError::Timeout) => {
                if !callbacks(&mut last) {
                    exits = true;
                    break;
                }
                let keeper = unsafe { &mut (*host).keeper };
                if !keeper.waiting || last.elapsed() < IDLE {
                    continue;
                }
                keeper.waiting = false;
                // The save at the end tries again and shows an error.
                let _ = keeper.save(engine, MAX_IDLE_BYTES);
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if closing.load(Ordering::Relaxed) && !matches!(request, Request::Keep(_)) {
            break;
        }
        let code = match request {
            Request::Keep(state) => {
                let keeper = unsafe { &mut (*host).keeper };
                keeper.take(*state);
                keeper.save_all(engine);
                continue;
            }
            Request::Eval(code) => code,
            Request::Rehash => {
                unsafe { kreide_rehash(engine) };
                continue;
            }
            Request::Setting(key) => {
                if let (Some(c), Ok(key)) = (&config, CString::new(key)) {
                    unsafe { kreide_settings_apply(engine, c.as_ptr(), key.as_ptr()) };
                    unsafe { (*host).send_workspace() };
                }
                continue;
            }
            Request::Complete(text) => {
                let mut start = 0;
                let mut words = texts(|f, u| unsafe {
                    start = kreide_complete(engine, text.as_ptr().cast(), text.len(), f, u);
                })
                .into_iter();
                let prefix = words.next().unwrap_or_default();
                let candidates = std::iter::from_fn(|| Some((words.next()?, words.next()?))).collect();
                unsafe { (*host).send(Event::Completion(Completion { text, start, prefix, candidates })) };
                continue;
            }
            Request::Look => {
                let host = unsafe { &mut *host };
                if host.apply_changes() {
                    host.send_figures();
                }
                if !callbacks(&mut last) {
                    exits = true;
                    break;
                }
                continue;
            }
        };
        unsafe { (*host).apply_changes() };
        let result = unsafe { kreide_eval(engine, code.as_ptr().cast(), code.len()) };
        if result == KREIDE_EXIT {
            exits = true;
            break;
        }
        let host = unsafe { &mut *host };
        (host.keeper.changed, host.keeper.waiting) = (true, true);
        last = Instant::now();
        let outcome = match result {
            KREIDE_OK => Outcome::Ok,
            KREIDE_INTERRUPTED => Outcome::Interrupted,
            _ => Outcome::Failed,
        };
        host.send_workspace();
        host.send_figures();
        host.send(Event::Done(outcome));
    }
    // A request that came during the last command still counts, but not after an exit, which cleared the variables.
    let late = requests.try_iter().filter_map(|r| if let Request::Keep(s) = r { Some(*s) } else { None }).last();
    if let Some(s) = late.filter(|_| !exits) {
        unsafe { (*host).keeper.take(s) };
    }
    shared.lock().unwrap().0 = None;
    unsafe { kreide_events_free(queue) };
    unsafe { (*host).queue = std::ptr::null_mut() };
    unsafe {
        (*host).keeper.save_all(engine);
        if exits {
            (*host).send(Event::Exit(kreide_exit_code(engine)));
        }
        (*host).snapshots = Snapshots::default();
        kreide_free(engine);
        drop(Box::from_raw(host));
    }
}
