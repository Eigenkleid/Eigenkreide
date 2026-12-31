// SPDX-License-Identifier: MPL-2.0
//! The menu bar and the Dock of macOS.

use crate::{
    menu::{Do, Entry, Item, Menu, NO_FOLDER, System},
    paths,
};
use block2::RcBlock;
use eframe::egui::{Context, Key, KeyboardShortcut};
use muda::{
    CheckMenuItem, ContextMenu, IconMenuItem, IsMenuItem, MenuEvent, MenuItem, NativeIcon, PredefinedMenuItem, Submenu,
    accelerator::{Accelerator, Code, Modifiers},
};
use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSView};
use objc2_foundation::{MainThreadMarker, NSString};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The items of the menu on the title bar.
const COPY: &str = "title/copy";
const SHOW: &str = "title/show/";

pub struct Bar {
    bar: muda::Menu,
    menus: Vec<Submenu>,
    /// What the bar shows now.
    shown: Vec<Menu>,
    events: Receiver<String>,
}

impl Bar {
    pub fn new(ctx: &Context) -> Self {
        let (sender, events) = channel();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
            let _ = sender.send(e.id.0);
            ctx.request_repaint();
        })));
        Self { bar: muda::Menu::new(), menus: vec![], shown: vec![], events }
    }

    /// The commands that the user selected.
    pub fn chosen(&mut self) -> Vec<Do> {
        let ids: Vec<String> = self.events.try_iter().collect();
        let found = ids.iter().filter_map(|id| find(&self.shown, id)).collect();
        if !ids.is_empty() {
            // macOS changed the check mark of the item itself.
            for (m, s) in self.shown.iter().zip(&self.menus) {
                update(s, &m.items);
            }
        }
        found
    }

    /// Shows the model; only the changed parts are touched.
    pub fn sync(&mut self, model: Vec<Menu>) {
        if model == self.shown {
            return;
        }
        if self.menus.is_empty() {
            for m in &model {
                let s = Submenu::new(escape(&m.title), true);
                fill(&s, &m.items, &m.title);
                let _ = self.bar.append(&s);
                self.menus.push(s);
            }
            self.bar.init_for_nsapp();
            if let Some(help) = self.menus.last() {
                help.set_as_help_menu_for_nsapp();
            }
        } else {
            for ((new, old), s) in model.iter().zip(&self.shown).zip(&self.menus) {
                if new == old {
                    continue;
                }
                if same_shape(&new.items, &old.items) {
                    update(s, &new.items);
                } else {
                    while s.remove_at(0).is_some() {}
                    fill(s, &new.items, &new.title);
                }
            }
        }
        self.shown = model;
    }
}

/// The command of an item; its name is its place in the menus.
fn find(menus: &[Menu], id: &str) -> Option<Do> {
    if id == COPY {
        return Some(Do::CopyFolder);
    }
    if let Some(k) = id.strip_prefix(SHOW) {
        return k.parse().ok().map(Do::ShowFolder);
    }
    let (title, places) = id.split_once('/')?;
    let mut items = &menus.iter().find(|m| m.title == title)?.items;
    for k in places.split('/') {
        match items.get(k.parse::<usize>().ok()?)? {
            Item::Entry(e) => return Some(e.what.clone()),
            Item::Menu(m) => items = &m.items,
            _ => return None,
        }
    }
    None
}

/// The items have the same kinds and commands, so that only their state can be different.
fn same_shape(a: &[Item], b: &[Item]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|pair| match pair {
            (Item::Entry(a), Item::Entry(b)) => {
                a.what == b.what && a.keys == b.keys && a.check.is_some() == b.check.is_some()
            }
            (Item::Menu(a), Item::Menu(b)) => a.title == b.title && same_shape(&a.items, &b.items),
            (a, b) => a == b,
        })
}

fn update(s: &Submenu, items: &[Item]) {
    for (kind, i) in s.items().iter().zip(items) {
        match i {
            Item::Entry(e) => {
                if let Some(c) = kind.as_check_menuitem() {
                    c.set_text(escape(&e.text));
                    c.set_enabled(e.on);
                    c.set_checked(e.check == Some(true));
                } else if let Some(c) = kind.as_menuitem() {
                    c.set_text(escape(&e.text));
                    c.set_enabled(e.on);
                }
            }
            Item::Menu(m) => {
                if let Some(s) = kind.as_submenu() {
                    update(s, &m.items);
                }
            }
            _ => {}
        }
    }
}

fn fill(s: &Submenu, items: &[Item], place: &str) {
    for (k, i) in items.iter().enumerate() {
        let id = format!("{place}/{k}");
        let item: Box<dyn IsMenuItem> = match i {
            Item::Line => Box::new(PredefinedMenuItem::separator()),
            Item::System(x) => Box::new(system(*x)),
            Item::Menu(m) => {
                let sub = Submenu::new(escape(&m.title), !m.items.is_empty());
                fill(&sub, &m.items, &id);
                Box::new(sub)
            }
            Item::Entry(Entry { text, keys, on, check, .. }) => {
                let keys = keys.as_ref().and_then(accelerator);
                match check {
                    Some(c) => Box::new(CheckMenuItem::with_id(id, escape(text), *on, *c, keys)),
                    None => Box::new(MenuItem::with_id(id, escape(text), *on, keys)),
                }
            }
        };
        if let Err(e) = s.append(&*item) {
            eprintln!("eigenkreide: a menu item is missing: {e}");
        }
    }
}

fn system(s: System) -> PredefinedMenuItem {
    match s {
        System::Services => PredefinedMenuItem::services(None),
        System::Hide => PredefinedMenuItem::hide(Some("Hide EigenKreide")),
        System::HideOthers => PredefinedMenuItem::hide_others(None),
        System::ShowAll => PredefinedMenuItem::show_all(None),
        System::AllToFront => PredefinedMenuItem::bring_all_to_front(None),
    }
}

/// A single & marks a key in other systems.
fn escape(text: &str) -> String {
    text.replace('&', "&&")
}

fn accelerator(k: &KeyboardShortcut) -> Option<Accelerator> {
    let mut m = Modifiers::empty();
    m.set(Modifiers::META, k.modifiers.command || k.modifiers.mac_cmd);
    m.set(Modifiers::SHIFT, k.modifiers.shift);
    m.set(Modifiers::CONTROL, k.modifiers.ctrl);
    m.set(Modifiers::ALT, k.modifiers.alt);
    let name = match k.logical_key {
        Key::Comma => "Comma".to_owned(),
        Key::Period => "Period".to_owned(),
        Key::Equals => "Equal".to_owned(),
        Key::Minus => "Minus".to_owned(),
        Key::Enter => "Enter".to_owned(),
        key => match key.name() {
            n if n.len() == 1 && n.starts_with(|c: char| c.is_ascii_digit()) => format!("Digit{n}"),
            n if n.len() == 1 => format!("Key{n}"),
            n => n.to_owned(),
        },
    };
    Some(Accelerator::new(m, name.parse::<Code>().ok()?))
}

thread_local! {
    /// The number of the main window and the folder of its workbench.
    static TITLE: RefCell<(isize, Option<PathBuf>)> = const { RefCell::new((0, None)) };
}

/// A right-click on the title bar shows a menu with the folder.
pub fn title_folder(window: &winit::window::Window, folder: Option<&Path>) {
    let Ok(handle) = window.window_handle() else { return };
    let (RawWindowHandle::AppKit(h), Some(_)) = (handle.as_raw(), MainThreadMarker::new()) else { return };
    // The view lives as long as the window of winit.
    let view: &NSView = unsafe { h.ns_view.cast().as_ref() };
    let Some(w) = view.window() else { return };
    let first = TITLE.replace((w.windowNumber(), folder.map(Path::to_owned))).0 == 0;
    if first {
        let watch = RcBlock::new(
            |e: NonNull<NSEvent>| {
                if title_menu(unsafe { e.as_ref() }) { std::ptr::null_mut() } else { e.as_ptr() }
            },
        );
        // The program watches until its end.
        std::mem::forget(unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::RightMouseDown | NSEventMask::LeftMouseDown,
                &watch,
            )
        });
    }
}

fn title_menu(e: &NSEvent) -> bool {
    if e.r#type() == NSEventType::LeftMouseDown && !e.modifierFlags().contains(NSEventModifierFlags::Control) {
        return false;
    }
    let (number, folder) = TITLE.with_borrow(Clone::clone);
    let Some(w) = MainThreadMarker::new().and_then(|main| e.window(main)) else { return false };
    let content = w.contentLayoutRect();
    let (true, Some(view)) = (w.windowNumber() == number, w.contentView()) else { return false };
    if e.locationInWindow().y < content.origin.y + content.size.height {
        return false;
    }
    let menu = muda::Menu::new();
    let item = |id: &str, text: &str, on| MenuItem::with_id(id, escape(text), on, None);
    if let Some(f) = &folder {
        for (k, text) in paths::chain(f).iter().enumerate() {
            let icon = Some(NativeIcon::Folder);
            let id = format!("{SHOW}{k}");
            let _ = menu.append(&IconMenuItem::with_id_and_native_icon(id, escape(text), true, icon, None));
        }
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&item(COPY, paths::COPY, true));
    } else {
        let _ = menu.append(&item("title/none", NO_FOLDER, false));
    }
    unsafe { menu.show_context_menu_for_nsview((&raw const *view).cast(), None) };
    true
}

/// The name on the icon in the Dock.
pub fn badge(name: Option<&str>) {
    let Some(main) = MainThreadMarker::new() else { return };
    let tile = NSApplication::sharedApplication(main).dockTile();
    tile.setBadgeLabel(name.map(NSString::from_str).as_deref());
}

/// Shows the windows after "Hide".
pub fn unhide() {
    let Some(main) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(main);
    if app.isHidden() {
        app.unhide(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Modifiers as M;

    #[test]
    fn keys_have_a_native_form() {
        let all = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".chars().map(|c| Key::from_name(&c.to_string()).unwrap());
        for key in all.chain([Key::Comma, Key::Period, Key::Equals, Key::Minus, Key::Enter, Key::F5]) {
            assert!(accelerator(&KeyboardShortcut::new(M::COMMAND, key)).is_some(), "{key:?}");
        }
    }
}
