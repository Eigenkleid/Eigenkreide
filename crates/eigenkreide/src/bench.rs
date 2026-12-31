// SPDX-License-Identifier: MPL-2.0
//! Workbenches: folders with the variables, the window and the open files of a session. Each one has its own process.

use crate::{Action, App, Doc, Purpose, Tab, layout, mcp, menu::NO_FOLDER, paths, place::Place, places::Places};
use eframe::egui::{Context, Response, Ui, ViewportCommand};
use kreide_engine::{Ask, AskKind, State};
use serde_json::{Value, json};
use std::{
    fs, io,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};

const DEFAULT: &str = "default";
/// Windows that close within this number of seconds are open again after the next start.
const TOGETHER: u64 = 10;
const NOT_FULL: &str = "Give a name without a slash, or the full path of a folder: /... or ~/...";
const MAX_RECENT: usize = 10;
const SAVE_WINDOW: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Default,
    Named(PathBuf),
    /// Nothing of it is kept.
    Temporary,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bench {
    places: Places,
    kind: Kind,
}

impl Bench {
    pub fn usual(places: &Places) -> Self {
        Self { places: places.clone(), kind: Kind::Default }
    }
    pub fn temporary(places: &Places) -> Self {
        Self { places: places.clone(), kind: Kind::Temporary }
    }
    /// The workbench with a name, or with a path if the text has a slash.
    pub fn parse(places: &Places, text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text == DEFAULT {
            return Ok(Self::usual(places));
        }
        if text.is_empty() || text.starts_with(['.', '-']) && !text.contains('/') || text.contains(char::is_control) {
            return Err(format!("'{text}' cannot be the name of a workbench"));
        }
        let home = std::env::home_dir().filter(|_| text.starts_with("~/"));
        let path = match home {
            Some(h) => h.join(&text[2..]),
            None if text.contains('/') => std::path::absolute(text).map_err(|e| e.to_string())?,
            None => places.workbenches().join(text),
        };
        let path = path.canonicalize().unwrap_or(path);
        if path.is_file() {
            return Err(format!("{text} is a file. The command load reads the variables of a MAT-file."));
        }
        if path.join("workspace.mat").exists() && !path.join("session").exists() {
            return Err(format!("{text} is not a workbench, but it has a file workspace.mat"));
        }
        let same = places.default == path || places.default.canonicalize().is_ok_and(|d| d == path);
        Ok(Self { places: places.clone(), kind: if same { Kind::Default } else { Kind::Named(path) } })
    }
    pub fn folder(&self) -> Option<&Path> {
        match &self.kind {
            Kind::Default => Some(&self.places.default),
            Kind::Named(p) => Some(p),
            Kind::Temporary => None,
        }
    }
    pub fn exists(&self) -> bool {
        self.folder().is_some_and(|f| f.join("session").exists())
    }
    /// The text for `parse`; None for a temporary one.
    pub fn name(&self) -> Option<String> {
        let folder = match &self.kind {
            Kind::Default => return Some(DEFAULT.into()),
            Kind::Named(p) => p,
            Kind::Temporary => return None,
        };
        let own = self.places.workbenches();
        let short = folder.strip_prefix(own).ok().filter(|n| n.components().count() == 1);
        Some(short.unwrap_or(folder).to_string_lossy().into_owned())
    }
    /// The name for the user.
    pub fn label(&self) -> String {
        match &self.kind {
            Kind::Default => DEFAULT.into(),
            Kind::Named(p) => p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            Kind::Temporary => "Temporary workbench".into(),
        }
    }
    /// The process that has it open.
    pub fn owner(&self) -> Option<u32> {
        State::owner(self.folder()?)
    }
    /// Brings its window to the front; false when no program answers.
    pub fn show(&self) -> bool {
        self.owner().is_some_and(|p| mcp::signal(&self.places.program(), p, "show").is_ok())
    }
}

/// The names of the open and the recent workbenches, in a file that all processes share.
struct List<'a>(&'a Places);

impl List<'_> {
    fn read(&self) -> Value {
        let text = fs::read(self.0.program().join("workbenches.json")).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or(json!({}))
    }
    fn change<T>(&self, f: impl FnOnce(&mut Vec<(String, Option<u64>)>, &mut Vec<String>) -> T) -> io::Result<T> {
        fs::create_dir_all(self.0.program())?;
        let lock = fs::File::create(self.0.program().join("workbenches.lock"))?;
        lock.lock()?;
        let v = self.read();
        let entry = |e: &Value| Some((e["name"].as_str()?.to_owned(), e["closed"].as_u64()));
        let mut open = v["open"].as_array().into_iter().flatten().filter_map(entry).collect();
        let mut recent = names(&v["recent"]);
        let result = f(&mut open, &mut recent);
        let open: Vec<_> = open.iter().map(|(n, t)| json!({"name": n, "closed": t})).collect();
        write(&self.0.program().join("workbenches.json"), &json!({"open": open, "recent": recent}).to_string())?;
        Ok(result)
    }
    fn runs(&self, name: &str) -> bool {
        Bench::parse(self.0, name).is_ok_and(|b| b.owner().is_some())
    }
    fn opened(&self, name: &str) -> io::Result<()> {
        self.change(|open, recent| {
            open.retain(|e| e.0 != name);
            // A program that ended without a word closed at this time or before.
            open.iter_mut().filter(|e| e.1.is_none() && !self.runs(&e.0)).for_each(|e| e.1 = Some(now()));
            open.push((name.to_owned(), None));
            recent.retain(|n| n != name);
            recent.insert(0, name.to_owned());
            recent.truncate(MAX_RECENT);
        })
    }
    fn closed(&self, name: &str) -> io::Result<()> {
        self.change(|open, _| {
            let now = now();
            open.iter_mut().filter(|e| e.0 == name).for_each(|e| e.1 = Some(now));
            open.retain(|e| e.1.is_none_or(|t| t + TOGETHER >= now));
        })
    }
    /// The workbenches that were open at the last end of the program; none while one of them runs.
    fn last(&self) -> io::Result<Vec<String>> {
        self.change(|open, _| {
            if open.iter().any(|e| self.runs(&e.0)) {
                return vec![];
            }
            let end = open.iter().filter_map(|e| e.1).max().unwrap_or(0);
            let all = std::mem::take(open);
            let good = |n: &String| Bench::parse(self.0, n).is_ok_and(|b| b.exists());
            all.into_iter().filter(|e| e.1.is_none_or(|t| t + TOGETHER >= end)).map(|e| e.0).filter(good).collect()
        })
    }
    /// All known workbenches, the recent ones first.
    fn known(&self) -> Vec<String> {
        let mut all = names(&self.read()["recent"]);
        let mut others: Vec<String> = fs::read_dir(self.0.workbenches())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n != DEFAULT)
            .chain([DEFAULT.to_owned()])
            .filter(|n| !all.contains(n))
            .collect();
        others.sort();
        all.extend(others);
        all.retain(|n| n == DEFAULT || Bench::parse(self.0, n).is_ok_and(|b| b.exists()));
        all
    }
}

fn names(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|n| n.as_str().map(str::to_owned)).collect()
}
fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
fn write(file: &Path, text: &str) -> io::Result<()> {
    let part = file.with_extension("part");
    fs::write(&part, text)?;
    fs::rename(part, file)
}

/// The workbench for a start without a name, and the others that were open with it at the last end.
pub fn last(places: &Places) -> (Bench, Vec<String>) {
    let mut all = List(places).last().unwrap_or_default();
    let first = all.iter().position(|n| n == DEFAULT).unwrap_or(0);
    let first = if all.is_empty() { None } else { Bench::parse(places, &all.remove(first)).ok() };
    (first.unwrap_or_else(|| Bench::usual(places)), all)
}

/// Starts this program again, independent of this process.
pub fn launch(arguments: &[String]) -> io::Result<()> {
    let mut c = Command::new(std::env::current_exe()?);
    let mut child = c.args(arguments).stdin(Stdio::null()).process_group(0).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The part of the program that knows its workbench.
pub struct Own {
    pub bench: Bench,
    pub place: Option<Place>,
    /// The text in the file of the window.
    saved: String,
    looked: Instant,
    titled: bool,
    /// The workbenches that a user can open.
    pub known: Vec<String>,
    pub peers: Vec<mcp::Peer>,
    /// The text in the file for the other processes.
    told: String,
}

impl Own {
    fn new(bench: Bench, place: Option<Place>) -> Self {
        let (saved, told) = Default::default();
        let (known, peers) = (List(&bench.places).known(), mcp::peers(&bench.places.program()));
        Self { bench, place, saved, looked: Instant::now(), titled: false, known, peers, told }
    }
    /// Looks at the other processes, and tells them the name of this one.
    fn look(&mut self) {
        self.known = List(&self.bench.places).known();
        self.peers = mcp::peers(&self.bench.places.program());
        let folder = std::env::current_dir().unwrap_or_default();
        let temporary = self.bench.folder().is_none();
        let text = json!({"name": self.bench.label(), "folder": folder, "temporary": temporary}).to_string();
        if text != self.told && write(&mcp::name_file(&self.bench.places.program(), std::process::id()), &text).is_ok()
        {
            self.told = text;
        }
    }
}

impl App {
    /// Takes the window and the files of the workbench, and keeps them there from now on.
    pub fn enter(&mut self, bench: Bench) {
        let v = bench.folder().and_then(|f| fs::read_to_string(f.join("window.json")).ok()).unwrap_or_default();
        let v: Value = serde_json::from_str(&v).unwrap_or(Value::Null);
        self.restore_layout(&v["layout"]);
        let file = bench.folder().unwrap_or(&bench.places.default).join("unsaved.json");
        if bench.folder().is_some() {
            self.keep_unsaved(file);
        } else {
            self.unsaved = Some(file);
        }
        let place = Place::from_json(&v["window"]);
        self.settle(Own::new(bench, place));
    }
    fn settle(&mut self, own: Own) {
        if let Some(Err(e)) = own.bench.name().map(|n| List(&own.bench.places).opened(&n)) {
            eprintln!("eigenkreide: the list of workbenches is not written: {e}");
        }
        self.own = Some(own);
    }
    /// Tells the other processes the name of this one now.
    pub fn announce(&mut self) {
        if let Some(own) = &mut self.own {
            own.look();
        }
    }
    pub fn place(&self) -> Option<Place> {
        self.own.as_ref()?.place
    }

    fn restore_layout(&mut self, v: &Value) {
        let mut docs = std::mem::take(&mut self.state.docs);
        let mut seen = Vec::new();
        let dock = layout::load(v, &mut |t| {
            let tab = match t.as_str() {
                Some("command") => Tab::Command,
                Some("workbench") => Tab::Workbench,
                Some("files") => Tab::Files,
                Some(_) => return None,
                None => match (t["variable"].as_str(), t["file"].as_str()) {
                    (Some(n), _) => Tab::Variable(n.to_owned()),
                    (_, Some(f)) if !seen.contains(t) => {
                        let doc = Doc::open(Path::new(f)).ok()?;
                        let id = docs.last_key_value().map_or(1, |(k, _)| k + 1);
                        docs.insert(id, doc.quiet());
                        Tab::Editor(id)
                    }
                    _ => return None,
                },
            };
            let first = !seen.contains(t);
            seen.push(t.clone());
            first.then_some(tab)
        });
        self.state.docs = docs;
        if let Some(d) = dock {
            self.dock = d;
        }
    }
    fn window_state(&self, own: &Own) -> String {
        let docs = &self.state.docs;
        let layout = layout::save(&self.dock, &|t| match t {
            Tab::Command => Some(json!("command")),
            Tab::Workbench => Some(json!("workbench")),
            Tab::Files => Some(json!("files")),
            Tab::Variable(n) => Some(json!({"variable": n})),
            Tab::Editor(id) => Some(json!({"file": docs.get(id)?.path.as_ref()?.to_str()?})),
            Tab::Figure(_) => None,
        });
        format!("{:#}\n", json!({"window": own.place.map(|p| p.json()), "layout": layout}))
    }
    pub(crate) fn save_window(&mut self) {
        let Some(mut own) = self.own.take() else { return };
        own.looked = Instant::now();
        if let Some(f) = own.bench.folder() {
            let text = self.window_state(&own);
            if text != own.saved {
                match write(&f.join("window.json"), &text) {
                    Ok(()) => own.saved = text,
                    Err(e) => eprintln!("eigenkreide: the layout is not saved: {}: {e}", f.display()),
                }
            }
        }
        self.own = Some(own);
    }
    /// Work for the workbench in each frame.
    pub(crate) fn tend(&mut self, ctx: &Context, window: Option<&winit::window::Window>) {
        let Some(own) = &mut self.own else { return };
        if !std::mem::replace(&mut own.titled, true) {
            ctx.send_viewport_cmd(ViewportCommand::Title(format!("{} - EigenKreide", own.bench.label())));
            #[cfg(target_os = "macos")]
            crate::mac::badge(
                own.bench.name().filter(|n| n != DEFAULT).is_some().then(|| own.bench.label()).as_deref(),
            );
            #[cfg(target_os = "macos")]
            if let Some(w) = window {
                crate::mac::title_folder(w, own.bench.folder());
            }
            own.look();
        }
        if let Some(w) = window {
            own.place = Place::of(w, own.place);
        }
        if own.looked.elapsed() >= SAVE_WINDOW {
            own.look();
            self.save_window();
        } else {
            ctx.request_repaint_after(SAVE_WINDOW);
        }
    }
    /// The end of the process.
    pub(crate) fn leave_bench(&mut self) {
        self.save_window();
        let Some(own) = &self.own else { return };
        if let Some(Err(e)) = own.bench.name().map(|n| List(&own.bench.places).closed(&n)) {
            eprintln!("eigenkreide: the list of workbenches is not written: {e}");
        }
    }

    /// The menu of a right-click on the bar.
    pub(crate) fn folder_menu(&self, bar: &Response) {
        if self.own.is_some() {
            bar.context_menu(|ui| paths::parents(ui, self.own_folder(), NO_FOLDER));
        }
    }
    pub(crate) fn own_folder(&self) -> Option<&Path> {
        self.own.as_ref().and_then(|o| o.bench.folder())
    }
    pub(crate) fn keep_button(&mut self, ui: &mut Ui) {
        if self.own.as_ref().is_some_and(|o| o.bench.folder().is_none()) {
            let text = "The variables of this workbench are not kept until it has a name";
            if ui.button("Keep as...").on_hover_text(text).clicked() {
                self.state.actions.push(Action::KeepAs);
            }
        }
    }

    fn start(&mut self, arguments: &[&str]) {
        let all: Vec<String> = arguments.iter().map(|a| a.to_string()).chain(self.launch_with.clone()).collect();
        if let Err(e) = (self.launcher)(&all) {
            self.question(&format!("The new window did not open: {e}"), &["OK"], Purpose::Tell);
        }
    }
    pub(crate) fn new_bench(&mut self) {
        let folder = std::env::current_dir().unwrap_or_default();
        self.start(&["--new", &folder.to_string_lossy()]);
    }
    pub(crate) fn open_bench(&mut self, name: &str) {
        let Some(own) = &self.own else { return };
        let text = match Bench::parse(&own.bench.places, name) {
            Err(e) => e,
            Ok(b) if b == own.bench => return,
            Ok(b) if b.owner().is_some() => {
                if b.show() {
                    return;
                }
                format!("The workbench {name} is open, but its window does not answer.")
            }
            Ok(_) => return self.start(&["--workbench", name]),
        };
        self.question(&text, &["OK"], Purpose::Tell);
    }
    pub(crate) fn select_bench(&mut self) {
        let ask = Ask {
            kind: AskKind::Folder,
            title: "Select the folder of a workbench".into(),
            path: std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned(),
            ..Ask::default()
        };
        self.open_dialog(ask, Purpose::OpenBench);
    }
    pub(crate) fn ask_name(&mut self) {
        let ask = Ask {
            kind: AskKind::Input,
            title: "Keep the workbench".into(),
            items: vec!["Name, or the full path of a folder:".into()],
            defaults: vec![String::new()],
            ..Ask::default()
        };
        self.show_own(ask, Purpose::KeepAs);
    }
    pub(crate) fn keep_as(&mut self, name: &str) {
        let Some(own) = &self.own else { return };
        let given = name.trim();
        let clear = !given.contains('/') || given.starts_with('/') || given.starts_with("~/");
        let kept = if clear { Bench::parse(&own.bench.places, name) } else { Err(NOT_FULL.into()) }.and_then(|b| {
            if b.exists() || b.kind == Kind::Default {
                return Err(format!("There is already a workbench {}.", name.trim()));
            }
            let state = State::open(b.folder().unwrap_or(&b.places.default), true).map_err(|e| e.to_string())?;
            if state.keeps() { Ok((b, state)) } else { Err(format!("The workbench {name} is open.")) }
        });
        match kept {
            Err(e) => self.question(&e, &["OK"], Purpose::Tell),
            Ok((bench, state)) => {
                self.state.engine.keep(state);
                self.unsaved = bench.folder().map(|f| f.join("unsaved.json"));
                let place = own.place;
                self.settle(Own::new(bench, place));
                self.save_window();
            }
        }
    }
    pub(crate) fn quit_all(&mut self) {
        let Some(own) = &self.own else { return };
        for p in mcp::others(&own.bench.places.program()) {
            let _ = mcp::signal(&own.bench.places.program(), p, "quit");
        }
        self.wake.send_viewport_cmd(ViewportCommand::Close);
    }
    /// The requests of other processes of this program.
    pub(crate) fn signal(&mut self, ctx: &Context, name: &str) {
        if name == "quit" {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else {
            self.fronting = Some(Instant::now());
        }
        ctx.request_repaint();
    }
    /// Asks again until the window has the keyboard, because a hidden or minimized window needs some time.
    pub(crate) fn come_to_front(&mut self, ctx: &Context) {
        let Some(begin) = self.fronting else { return };
        #[cfg(target_os = "macos")]
        crate::mac::unhide();
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        let later = begin.elapsed() > Duration::from_millis(200) && ctx.input(|i| i.viewport().focused) == Some(true);
        if later || begin.elapsed() > Duration::from_secs(2) {
            self.fronting = None;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    pub(crate) fn show_process(&mut self, pid: u32) {
        let Some(own) = &self.own else { return };
        if mcp::signal(&own.bench.places.program(), pid, "show").is_err() {
            self.question("The window of that workbench does not answer.", &["OK"], Purpose::Tell);
        }
    }
    /// A document with the same file takes the new text.
    pub(crate) fn add_or_replace(&mut self, doc: Doc) {
        let same = |d: &&mut Doc| d.path.is_some() && d.path == doc.path;
        match self.state.docs.values_mut().find(same) {
            Some(d) => *d = doc,
            None => drop(self.add_doc(doc)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let f =
            std::env::temp_dir().canonicalize().unwrap().join(format!("kreide-bench-{name}-{}", std::process::id()));
        fs::create_dir_all(&f).unwrap();
        f
    }

    #[test]
    fn names_and_paths() {
        let base = folder("names");
        let places = Places::under(&base);
        let parse = |t: &str| Bench::parse(&places, t);
        assert_eq!(parse(" default "), Ok(Bench::usual(&places)));
        let b = parse("my work").unwrap();
        assert_eq!(b.folder(), Some(base.join("workbenches/my work").as_path()));
        assert_eq!((b.name().as_deref(), b.exists(), b.owner()), (Some("my work"), false, None));
        for wrong in ["", " ", "..", ".x", "-x", "a\nb"] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        let far = base.join("far");
        let b = parse(far.to_str().unwrap()).unwrap();
        assert_eq!(b.name().as_deref(), far.to_str());
        assert_eq!(parse(&format!("{}/", places.default.display())), Ok(Bench::usual(&places)));
        fs::create_dir_all(&far).unwrap();
        fs::write(far.join("workspace.mat"), "").unwrap();
        assert!(parse(far.to_str().unwrap()).is_err(), "a file of the user");
        assert!(parse(far.join("workspace.mat").to_str().unwrap()).unwrap_err().contains("load"));
        fs::write(far.join("session"), "").unwrap();
        assert!(parse(far.to_str().unwrap()).unwrap().exists());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn open_ones_come_again() {
        let base = folder("list");
        let places = Places::under(&base);
        let list = List(&places);
        let make = |n: &str| State::open(Bench::parse(&places, n).unwrap().folder().unwrap(), true).unwrap();
        assert_eq!(last(&places), (Bench::usual(&places), vec![]), "the first start");
        let held: Vec<State> = ["default", "a", "b"]
            .map(|n| {
                let s = make(n);
                list.opened(n).unwrap();
                s
            })
            .into();
        assert!(list.last().unwrap().is_empty(), "they still run");
        assert_eq!(list.known(), ["b", "a", "default"]);
        list.closed("a").unwrap();
        drop(held);
        list.closed("default").unwrap();
        // b ended without a word.
        let (first, others) = last(&places);
        assert_eq!((first, others), (Bench::usual(&places), vec!["a".into(), "b".into()]));
        assert!(list.last().unwrap().is_empty(), "only one time");

        let entry = |n: &str, t| (n.to_owned(), Some(t));
        list.change(|open, _| *open = vec![entry("default", 100), entry("a", 500), entry("b", 505)]).unwrap();
        fs::remove_dir_all(base.join("workbenches/b")).unwrap();
        assert_eq!(list.last().unwrap(), ["a"], "default closed earlier, and b does not exist");
        assert_eq!(list.known(), ["a", "default"]);
        fs::remove_dir_all(base).unwrap();
    }
}
