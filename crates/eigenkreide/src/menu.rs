// SPDX-License-Identifier: MPL-2.0
//! The menus. One model is shown by macOS or drawn in the window.

use crate::{Action, App, Tab, command, editor, figure_title, figure_viewport, paths, settings::THEMES, title};
use eframe::egui::{self, Button, Context, Event, Key, KeyboardShortcut, Modifiers, Ui, ViewportCommand, ViewportId};
use std::time::Instant;

pub const NO_FOLDER: &str = "This workbench is temporary and has no folder.";

/// What an item does.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    About,
    Settings,
    Quit,
    QuitAll,
    NewBench,
    SelectBench,
    OpenBench(String),
    KeepAs,
    NewFile,
    OpenFile,
    Save,
    SaveAs,
    Folder,
    CloseTab,
    CloseWindow,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    FindNext,
    FindPrevious,
    Panel(usize),
    Theme(usize),
    /// Long lines of the output continue in the next row, or not.
    Wrap,
    /// Changes the size of the text; 0 is the usual size.
    TextSize(i8),
    RunFile,
    RunSelection,
    Stop,
    Minimize,
    Zoom,
    /// The keyboard goes to the next tab, or to the previous one.
    Turn(bool),
    MainWindow,
    FigureWindow(usize),
    /// The window of another process.
    Process(u32),
    Keys,
    /// The folder of the workbench.
    #[cfg_attr(not(target_os = "macos"), expect(dead_code))]
    CopyFolder,
    /// The folder of the workbench, or one above it.
    #[cfg_attr(not(target_os = "macos"), expect(dead_code))]
    ShowFolder(usize),
}

impl Do {
    /// The text fields do these keys themselves.
    fn is_edit(&self) -> bool {
        matches!(self, Do::Undo | Do::Redo | Do::Cut | Do::Copy | Do::Paste | Do::SelectAll)
    }
}

/// Items that macOS does without this program.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum System {
    Services,
    Hide,
    HideOthers,
    ShowAll,
    AllToFront,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub text: String,
    pub what: Do,
    pub keys: Option<KeyboardShortcut>,
    pub on: bool,
    pub check: Option<bool>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Line,
    System(System),
    Menu(Menu),
    Entry(Entry),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub title: String,
    pub items: Vec<Item>,
}

const PANELS: [Tab; 3] = [Tab::Command, Tab::Workbench, Tab::Files];
const NONE: Modifiers = Modifiers::NONE;
const CMD: Modifiers = Modifiers::COMMAND;
const SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
/// Second keys for some commands.
const MORE_KEYS: [(Modifiers, Key, Do); 4] = [
    (NONE, Key::F5, Do::RunFile),
    (CMD, Key::Enter, Do::RunFile),
    (NONE, Key::F9, Do::RunSelection),
    (CMD, Key::Plus, Do::TextSize(1)),
];

fn menu(title: &str, items: Vec<Item>) -> Menu {
    Menu { title: title.into(), items }
}
fn entry(text: impl Into<String>, what: Do) -> Entry {
    Entry { text: text.into(), what, keys: None, on: true, check: None }
}
fn item(text: impl Into<String>, what: Do) -> Item {
    Item::Entry(entry(text, what))
}
fn keyed(text: &str, what: Do, keys: (Modifiers, Key)) -> Item {
    Item::Entry(entry(text, what).keys(keys))
}
impl Entry {
    fn keys(mut self, (m, k): (Modifiers, Key)) -> Self {
        self.keys = Some(KeyboardShortcut::new(m, k));
        self
    }
    fn on(self, on: bool) -> Item {
        Item::Entry(Self { on, ..self })
    }
    fn check(self, on: bool) -> Item {
        Item::Entry(Self { check: Some(on), ..self })
    }
}

fn entries<'a>(menus: impl IntoIterator<Item = &'a Menu>) -> Vec<&'a Entry> {
    let mut all = Vec::new();
    for i in menus.into_iter().flat_map(|m| &m.items) {
        match i {
            Item::Entry(e) => all.push(e),
            Item::Menu(m) => all.extend(entries([m])),
            Item::Line | Item::System(_) => {}
        }
    }
    all
}

/// The window that has the keyboard.
fn focused_window(ctx: &Context) -> ViewportId {
    let focused = |i: &egui::InputState| i.raw.viewports.iter().find(|(_, v)| v.focused == Some(true)).map(|v| *v.0);
    ctx.input(focused).unwrap_or(ViewportId::ROOT)
}

impl App {
    /// The menus with the keys that act now; `native` is for the menu bar of macOS.
    pub(crate) fn menus(&self, ctx: &Context, native: bool) -> Vec<Menu> {
        let mut menus = self.all_menus(ctx, native);
        if self.at_prompt(ctx) {
            menus.iter_mut().for_each(|m| hide_taken(ctx, &mut m.items));
        }
        menus
    }
    /// The next key is for the prompt, also after the click on a menu.
    pub(crate) fn at_prompt(&self, ctx: &Context) -> bool {
        match ctx.memory(|m| m.focused()) {
            None => self.edits_prompt(ctx) && self.current_tab() == Some(Tab::Command),
            focus => focus == self.state.command.id,
        }
    }
    /// The menu Edit acts on the prompt.
    fn edits_prompt(&self, ctx: &Context) -> bool {
        let field = ctx.memory(|m| m.focused()).or(self.state.field.map(|f| f.0));
        focused_window(ctx) == ViewportId::ROOT && field.is_some() && field == self.state.command.id
    }
    fn all_menus(&self, ctx: &Context, native: bool) -> Vec<Menu> {
        use Item::{Line, System as Sys};
        let mac = ctx.os().is_mac();
        let settings = keyed("Settings...", Do::Settings, (CMD, Key::Comma));
        let quit = keyed("Quit EigenKreide", Do::Quit, (CMD, Key::Q));
        let quit_all = item("Quit All Workbenches", Do::QuitAll);
        let doc = self.current_doc().and_then(|id| self.state.docs.get(&id));
        let free = self.state.running.is_none();
        let running = !free || self.state.busy.is_some() || !self.state.ready;
        let mut all = Vec::new();
        if native {
            let mut items =
                vec![item("About EigenKreide", Do::About), Line, settings.clone(), Line, Sys(System::Services), Line];
            items.extend([Sys(System::Hide), Sys(System::HideOthers), Sys(System::ShowAll), Line]);
            items.extend([quit_all.clone(), quit.clone()]);
            all.push(menu("EigenKreide", items));
        }

        let known = self.own.as_ref().map(|o| o.known.as_slice()).unwrap_or_default();
        let own = self.own.as_ref().and_then(|o| o.bench.name());
        let others = known.iter().filter(|n| Some(*n) != own.as_ref());
        let recent = others.map(|n| item(n, Do::OpenBench(n.clone()))).collect();
        let named = self.own.as_ref().is_some_and(|o| o.bench.folder().is_some());
        let mut file = vec![
            keyed("New Workbench", Do::NewBench, (SHIFT, Key::N)),
            keyed("Open Workbench...", Do::SelectBench, (SHIFT, Key::O)),
            Item::Menu(menu("Open Recent Workbench", recent)),
            entry("Keep Workbench As...", Do::KeepAs).on(self.own.is_some() && !named),
            Line,
            keyed("New File", Do::NewFile, (CMD, Key::N)),
            keyed("Open File...", Do::OpenFile, (CMD, Key::O)),
            entry("Save", Do::Save).keys((CMD, Key::S)).on(doc.is_some_and(|d| d.is_changed() || d.path.is_none())),
            entry("Save As...", Do::SaveAs).keys((SHIFT, Key::S)).on(doc.is_some()),
            Line,
            entry("Change Current Folder...", Do::Folder).on(free),
            Line,
            entry("Close Tab", Do::CloseTab).keys((CMD, Key::W)).on(self.can_close(ctx)),
            keyed("Close Window", Do::CloseWindow, (SHIFT, Key::W)),
        ];
        if !native {
            file.extend([Line, quit_all, quit]);
        }
        all.push(menu("File", file));

        let mut edit = vec![
            keyed("Undo", Do::Undo, (CMD, Key::Z)),
            keyed("Redo", Do::Redo, (SHIFT, Key::Z)),
            Line,
            keyed("Cut", Do::Cut, (CMD, Key::X)),
            keyed("Copy", Do::Copy, (CMD, Key::C)),
            keyed("Paste", Do::Paste, (CMD, Key::V)),
            keyed("Select All", Do::SelectAll, (CMD, Key::A)),
            Line,
            keyed("Find...", Do::Find, (CMD, Key::F)),
            entry("Find Next", Do::FindNext).keys((CMD, Key::G)).on(self.finder.is_some()),
            entry("Find Previous", Do::FindPrevious).keys((SHIFT, Key::G)).on(self.finder.is_some()),
        ];
        if !native {
            edit.extend([Line, settings]);
        }
        all.push(menu("Edit", edit));

        let digits = [Key::Num1, Key::Num2, Key::Num3];
        let mut view: Vec<Item> = PANELS
            .iter()
            .enumerate()
            .map(|(k, t)| entry(title(t), Do::Panel(k)).keys((CMD, digits[k])).check(self.dock.find_tab(t).is_some()))
            .collect();
        let theme = self.settings.theme();
        let themes = THEMES.iter().enumerate().map(|(k, t)| entry(t.2, Do::Theme(k)).check(t.0 == theme)).collect();
        view.extend([
            Line,
            Item::Menu(menu("Theme", themes)),
            entry("Wrap Long Lines", Do::Wrap).check(self.settings.wraps()),
            keyed("Larger Text", Do::TextSize(1), (CMD, Key::Equals)),
            keyed("Smaller Text", Do::TextSize(-1), (CMD, Key::Minus)),
            keyed("Usual Text Size", Do::TextSize(0), (CMD, Key::Num0)),
        ]);
        all.push(menu("View", view));

        let (run, part) =
            if mac { ((CMD, Key::Enter), (SHIFT, Key::Enter)) } else { ((NONE, Key::F5), (NONE, Key::F9)) };
        let run = vec![
            entry("Run File", Do::RunFile).keys(run).on(doc.is_some() && free),
            entry("Run Selection", Do::RunSelection).keys(part).on(doc.is_some() && free),
            Line,
            entry("Stop", Do::Stop).keys((CMD, Key::Period)).on(running),
        ];
        all.push(menu("Run", run));
        all.push(menu("Window", self.window_menu(ctx, native)));

        let mut help = vec![item("Keyboard Shortcuts", Do::Keys)];
        if !native {
            help.push(item("About EigenKreide", Do::About));
        }
        all.push(menu("Help", help));
        all
    }

    /// The windows of this workbench, and the other workbenches.
    fn window_menu(&self, ctx: &Context, native: bool) -> Vec<Item> {
        let front = focused_window(ctx);
        let mut items = vec![keyed("Minimize", Do::Minimize, (CMD, Key::M)), item("Zoom", Do::Zoom)];
        if native {
            items.extend([Item::Line, Item::System(System::AllToFront)]);
        }
        items.extend([
            Item::Line,
            keyed("Next Tab", Do::Turn(true), (Modifiers::CTRL, Key::Tab)),
            keyed("Previous Tab", Do::Turn(false), (Modifiers::CTRL | Modifiers::SHIFT, Key::Tab)),
            Item::Line,
        ]);
        let own = self.own.as_ref();
        let name = own.map_or("EigenKreide".into(), |o| o.bench.label());
        items.push(entry(name, Do::MainWindow).check(front == ViewportId::ROOT));
        for f in self.state.figures.iter().filter(|f| self.windows.contains(&f.id)) {
            let check = front == figure_viewport(f.id);
            items.push(entry(figure_title(f), Do::FigureWindow(f.id)).check(check));
        }
        let peers = own.map(|o| o.peers.as_slice()).unwrap_or_default();
        if !peers.is_empty() {
            items.push(Item::Line);
        }
        items.extend(peers.iter().map(|p| entry(p.text(), Do::Process(p.pid)).check(false)));
        items
    }

    /// The tab with the keyboard is the active one, also after a click on a menu.
    pub(crate) fn follow_keyboard(&mut self, ctx: &Context) {
        let Some(focus) = ctx.memory(|m| m.focused()) else { return };
        let tab = if Some(focus) == self.state.command.id {
            Tab::Command
        } else if let Some(id) = self.state.docs.keys().find(|id| focus == editor::field(**id)) {
            Tab::Editor(*id)
        } else {
            return;
        };
        if let Some(path) = self.dock.find_tab(&tab) {
            self.dock.set_focused_node_and_surface(path.node_path());
        }
    }
    /// Ctrl+Tab goes to the next tab before the prompt, the editor or a figure can take it.
    pub(crate) fn turn_keys(&mut self, ctx: &Context) {
        // The keys with Shift first, because Ctrl+Tab accepts them too.
        for m in [Modifiers::CTRL | Modifiers::SHIFT, Modifiers::CTRL] {
            for _ in 0..ctx.input_mut(|i| i.count_and_consume_key(m, Key::Tab)) {
                self.turn(ctx, !m.shift);
            }
        }
    }
    /// The tabs of the main window in their visible order: from the left, then from the top.
    fn turn(&mut self, ctx: &Context, on: bool) {
        let mut leaves: Vec<_> = self.dock.iter_leaves().collect();
        leaves.sort_by_key(|(p, l)| (p.surface.0, l.rect.left().round() as i64, l.rect.top().round() as i64));
        let tabs: Vec<Tab> = leaves.iter().flat_map(|l| l.1.tabs.iter().cloned()).collect();
        if tabs.is_empty() {
            return;
        }
        let now = self.current_tab().and_then(|t| tabs.iter().position(|o| *o == t));
        let step = if on { 1 } else { tabs.len() - 1 };
        let tab = tabs[now.map_or(0, |k| (k + step) % tabs.len())].clone();
        if let Some(focus) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(focus));
        }
        self.state.grip.type_in(None);
        match tab {
            Tab::Command => self.state.command.take_keyboard(),
            Tab::Editor(id) => ctx.memory_mut(|m| m.request_focus(editor::field(id))),
            Tab::Figure(id) => self.state.grip.type_in(Some(id)),
            _ => {}
        }
        self.open(tab);
        ctx.request_repaint();
    }
    /// The usual name of the tab that the user works in.
    pub fn current_name(&self) -> String {
        self.current_tab().map_or(String::new(), |t| title(&t))
    }
    /// The tab that the user works in.
    fn current_tab(&self) -> Option<Tab> {
        let leaf = self.dock.leaf(self.dock.focused_leaf()?).ok()?;
        leaf.tabs.get(leaf.active.0).cloned()
    }
    /// The file for Save and Run: the one of the user, or one that is visible.
    fn current_doc(&self) -> Option<usize> {
        if let Some(Tab::Editor(id)) = self.current_tab() {
            return Some(id);
        }
        self.dock.iter_leaves().find_map(|(_, l)| match l.tabs.get(l.active.0) {
            Some(Tab::Editor(id)) => Some(*id),
            _ => None,
        })
    }
    fn can_close(&self, ctx: &Context) -> bool {
        let content = |t| matches!(t, Tab::Editor(_) | Tab::Variable(_) | Tab::Figure(_));
        focused_window(ctx) != ViewportId::ROOT || self.current_tab().is_some_and(content)
    }
    fn close_tab(&mut self, ctx: &Context) {
        let window = focused_window(ctx);
        if window != ViewportId::ROOT {
            return ctx.send_viewport_cmd_to(window, ViewportCommand::Close);
        }
        match self.current_tab() {
            Some(Tab::Editor(id)) => self.state.actions.push(Action::CloseDoc(id)),
            Some(Tab::Figure(id)) => self.state.actions.push(Action::Close(id)),
            Some(t @ Tab::Variable(_)) => self.dock.retain_tabs(|o| *o != t),
            _ => {}
        }
    }

    pub(crate) fn perform(&mut self, ctx: &Context, what: &Do) {
        let doc = self.current_doc();
        let prompt = self.edits_prompt(ctx);
        let actions = &mut self.state.actions;
        let window = focused_window(ctx);
        let to_front = |id| {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
        };
        let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        let mac = ctx.os().is_mac();
        let cmd = Modifiers { mac_cmd: mac, ctrl: !mac, ..CMD };
        match what {
            Do::About => {
                self.about_open = true;
                to_front(ViewportId::ROOT);
            }
            Do::Settings => {
                self.settings.open();
                to_front(ViewportId::ROOT);
            }
            Do::Quit => ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close),
            Do::QuitAll => actions.push(Action::QuitAll),
            Do::NewBench => actions.push(Action::NewBench),
            Do::SelectBench => actions.push(Action::SelectBench),
            Do::OpenBench(n) => actions.push(Action::OpenBench(n.clone())),
            Do::KeepAs => actions.push(Action::KeepAs),
            Do::NewFile => actions.push(Action::New),
            Do::OpenFile => self.select_file(),
            Do::Save => actions.extend(doc.map(Action::Save)),
            Do::SaveAs => actions.extend(doc.map(Action::SaveAs)),
            Do::Folder => self.select_folder(),
            Do::CloseTab => self.close_tab(ctx),
            Do::CloseWindow => ctx.send_viewport_cmd_to(window, ViewportCommand::Close),
            Do::Undo | Do::Redo if prompt => self.state.command.undo(*what == Do::Undo),
            Do::SelectAll if prompt => self.state.command.select_all(),
            Do::Undo => self.state.keys.push((window, key(Key::Z, cmd))),
            Do::Redo => self.state.keys.push((window, key(Key::Z, cmd | Modifiers::SHIFT))),
            Do::SelectAll => self.state.keys.push((window, key(Key::A, cmd))),
            Do::Cut | Do::Copy | Do::Paste => {
                self.state.return_keyboard(ctx);
                self.state.edit_comes = true;
                self.state.command.copies = (prompt && *what == Do::Copy).then(Instant::now);
                let command = match what {
                    Do::Cut => ViewportCommand::RequestCut,
                    Do::Copy => ViewportCommand::RequestCopy,
                    _ => ViewportCommand::RequestPaste,
                };
                ctx.send_viewport_cmd_to(window, command);
            }
            Do::Find => {
                let command = self.current_tab() == Some(Tab::Command);
                self.open_finder(ctx, doc.filter(|_| !command));
            }
            Do::FindNext => self.find(true),
            Do::FindPrevious => self.find(false),
            Do::Panel(k) => {
                let tab = &PANELS[*k];
                match self.dock.find_tab(tab) {
                    Some(path) => drop(self.dock.remove_tab(path)),
                    None => actions.push(Action::Open(tab.clone())),
                }
            }
            Do::Theme(k) => self.settings.set_theme(ctx, THEMES[*k].0),
            Do::Wrap => self.settings.turn_wrap(ctx),
            Do::TextSize(by) => self.settings.resize(ctx, *by),
            Do::RunFile => actions.extend(doc.map(Action::RunDoc)),
            Do::RunSelection => {
                self.state.return_keyboard(ctx);
                let code = doc.and_then(|id| Some(self.state.docs.get(&id)?.selection(ctx, id)));
                self.state.actions.extend(code.map(Action::Run));
            }
            Do::Stop => actions.push(Action::Interrupt),
            Do::Minimize => ctx.send_viewport_cmd_to(window, ViewportCommand::Minimized(true)),
            Do::Zoom => {
                let large = ctx.input(|i| i.raw.viewports.get(&window).and_then(|v| v.maximized)).unwrap_or(false);
                ctx.send_viewport_cmd_to(window, ViewportCommand::Maximized(!large));
            }
            Do::Turn(on) => self.turn(ctx, *on),
            Do::MainWindow => to_front(ViewportId::ROOT),
            Do::FigureWindow(id) => to_front(figure_viewport(*id)),
            Do::Process(pid) => self.show_process(*pid),
            Do::Keys => self.keys_open = true,
            Do::CopyFolder => paths::copy(ctx, self.own_folder()),
            Do::ShowFolder(k) => paths::show(self.own_folder().and_then(|f| f.ancestors().nth(*k))),
        }
        ctx.request_repaint();
    }

    /// Does the commands of the keys that the prompt did not take.
    pub(crate) fn menu_keys(&mut self, ctx: &Context) {
        let menus = self.menus(ctx, false);
        let mut keys: Vec<(KeyboardShortcut, Do)> = Vec::new();
        for e in entries(&menus).into_iter().filter(|e| e.on && !e.what.is_edit()) {
            keys.extend(e.keys.map(|k| (k, e.what.clone())));
            let more = MORE_KEYS.iter().filter(|m| m.2 == e.what);
            keys.extend(more.map(|m| (KeyboardShortcut::new(m.0, m.1), m.2.clone())));
        }
        // The longer shortcut first, because the shorter one accepts it too.
        keys.sort_by_key(|(k, _)| !k.modifiers.shift);
        for (k, what) in keys {
            if ctx.input_mut(|i| i.consume_shortcut(&k)) {
                self.perform(ctx, &what);
            }
        }
    }

    pub(crate) fn draw_menus(&mut self, ui: &mut Ui) {
        let mut chosen = None;
        for m in self.menus(ui.ctx(), false) {
            ui.menu_button(&m.title, |ui| draw(ui, &m.items, &mut chosen));
        }
        if let Some(what) = chosen {
            self.perform(ui.ctx(), &what);
        }
    }

    /// The window that lists the keys.
    pub(crate) fn keys_window(&mut self, ctx: &Context) {
        if !self.keys_open {
            return;
        }
        let menus = self.all_menus(ctx, false);
        egui::Window::new("Keyboard Shortcuts")
            .open(&mut self.keys_open)
            .default_pos([160.0, 60.0])
            .default_height(420.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    egui::Grid::new("keys").striped(true).num_columns(2).show(ui, |ui| {
                        for e in entries(&menus) {
                            let Some(k) = &e.keys else { continue };
                            ui.label(&e.text);
                            let not = if taken(ctx, e) { " (not at the prompt)" } else { "" };
                            ui.label(keys_text(ctx, k) + not);
                            ui.end_row();
                        }
                        for (text, keys) in PROMPT_KEYS {
                            ui.label(text);
                            ui.label(keys);
                            ui.end_row();
                        }
                    });
                });
            });
    }
}

/// The prompt has a different function for the keys of this item. On macOS the menus have Cmd and the prompt has Ctrl.
fn taken(ctx: &Context, e: &Entry) -> bool {
    let keys = e.keys.filter(|k| k.modifiers.command && !ctx.os().is_mac());
    keys.is_some_and(|k| command::takes(k.logical_key, k.modifiers.shift))
}

fn hide_taken(ctx: &Context, items: &mut [Item]) {
    for i in items {
        match i {
            Item::Entry(e) if taken(ctx, e) => e.keys = None,
            Item::Menu(m) => hide_taken(ctx, &mut m.items),
            _ => {}
        }
    }
}

/// The keys as on the keyboard: "Ctrl++" and not "Ctrl+Equals".
fn keys_text(ctx: &Context, k: &KeyboardShortcut) -> String {
    let text = ctx.format_shortcut(k);
    let sign = match k.logical_key {
        Key::Equals => "+",
        Key::Minus => "-",
        Key::Comma => ",",
        _ => return text,
    };
    let names = [k.logical_key.name(), k.logical_key.symbol_or_name()];
    names.iter().find_map(|n| text.strip_suffix(n)).map_or(text.clone(), |t| format!("{t}{sign}"))
}

/// Keys of the command window, which are not in the menus.
const PROMPT_KEYS: [(&str, &str); 9] = [
    ("Prompt: complete a name", "Tab"),
    ("Prompt: new line", "Shift+Enter"),
    ("Prompt: earlier and later commands", "Up, Down, Ctrl+P, Ctrl+N"),
    ("Prompt: search the history", "Ctrl+R, Ctrl+S"),
    ("Prompt: start and end of the line", "Ctrl+A, Ctrl+E"),
    ("Prompt: cut to the end or start, paste it", "Ctrl+K, Ctrl+U, Ctrl+Y"),
    ("Prompt: one word", "Alt+B, Alt+F, Alt+D"),
    ("Prompt: empty the window", "Ctrl+L"),
    ("Prompt: stop the command", "Ctrl+C"),
];

fn draw(ui: &mut Ui, items: &[Item], chosen: &mut Option<Do>) {
    for i in items {
        match i {
            Item::Line => drop(ui.separator()),
            Item::System(_) => {}
            Item::Menu(m) => drop(ui.menu_button(&m.title, |ui| draw(ui, &m.items, chosen))),
            Item::Entry(e) => {
                let mut b = Button::selectable(e.check == Some(true), &e.text);
                if let Some(k) = &e.keys {
                    b = b.shortcut_text(keys_text(ui.ctx(), k));
                }
                if ui.add_enabled(e.on, b).clicked() {
                    *chosen = Some(e.what.clone());
                    ui.close();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_the_signs_of_the_keyboard() {
        let ctx = Context::default();
        for (key, sign) in [(Key::Equals, "+"), (Key::Minus, "-"), (Key::Comma, ","), (Key::S, "S")] {
            let text = keys_text(&ctx, &KeyboardShortcut::new(Modifiers::CTRL, key));
            assert!(text.ends_with(sign) && text.chars().count() <= 6, "{text}");
        }
    }
}
