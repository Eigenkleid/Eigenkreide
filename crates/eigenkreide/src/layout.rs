// SPDX-License-Identifier: MPL-2.0
//! The layout of the docked tabs as JSON.

use crate::Tab;
use eframe::egui::{pos2, vec2};
use egui_dock::{DockState, Node, NodeIndex, Split, Surface, Tree};
use serde_json::{Value, json};

/// The tree of egui_dock needs two times the memory for each level.
const MAX_DEPTH: usize = 10;

/// `name` gives None for a tab that is left out.
pub fn save(dock: &DockState<Tab>, name: &dyn Fn(&Tab) -> Option<Value>) -> Value {
    let floats = dock.iter_surfaces().filter_map(|s| {
        let Surface::Window(tree, state) = s else { return None };
        let r = state.rect();
        let node = node(tree, NodeIndex::root(), name)?;
        Some(json!({"rect": r.is_finite().then(|| [r.min.x, r.min.y, r.width(), r.height()]), "node": node}))
    });
    json!({"main": node(dock.main_surface(), NodeIndex::root(), name), "floats": floats.collect::<Vec<_>>()})
}

fn node(tree: &Tree<Tab>, at: NodeIndex, name: &dyn Fn(&Tab) -> Option<Value>) -> Option<Value> {
    if at.0 >= tree.len() {
        return None;
    }
    let (split, s) = match &tree[at] {
        Node::Empty => return None,
        Node::Leaf(leaf) => {
            let tabs: Vec<_> = leaf.tabs.iter().enumerate().filter_map(|(k, t)| Some((k, name(t)?))).collect();
            let active = tabs.iter().position(|t| t.0 == leaf.active.0).unwrap_or(0);
            let tabs: Vec<_> = tabs.into_iter().map(|t| t.1).collect();
            return (!tabs.is_empty()).then(|| json!({"tabs": tabs, "active": active}));
        }
        Node::Vertical(s) => ("below", s),
        Node::Horizontal(s) => ("right", s),
    };
    match (node(tree, at.left(), name), node(tree, at.right(), name)) {
        (Some(a), Some(b)) => Some(json!({"split": split, "at": s.fraction, "parts": [a, b]})),
        (a, b) => a.or(b),
    }
}

enum Plan {
    Leaf(Vec<Tab>, usize),
    Split(Split, f32, Box<[Plan; 2]>),
}

/// `tab` gives None for a tab that does not exist now. The result is None when nothing is left.
pub fn load(v: &Value, tab: &mut dyn FnMut(&Value) -> Option<Tab>) -> Option<DockState<Tab>> {
    let main = plan(&v["main"], 0, tab)?;
    let mut dock = DockState::new(vec![Tab::Command]);
    build(dock.main_surface_mut(), NodeIndex::root(), main);
    for f in v["floats"].as_array().into_iter().flatten() {
        let Some(p) = plan(&f["node"], 0, tab) else { continue };
        let surface = dock.add_window(vec![Tab::Command]);
        build(&mut dock[surface], NodeIndex::root(), p);
        let rect: Vec<f32> = f["rect"].as_array().into_iter().flatten().filter_map(number).collect();
        if let (&[x, y, w, h], Some(state)) = (rect.as_slice(), dock.get_window_state_mut(surface)) {
            state.set_position(pos2(x, y)).set_size(vec2(w, h));
        }
    }
    Some(dock)
}

fn number(v: &Value) -> Option<f32> {
    v.as_f64().map(|n| n as f32).filter(|n| n.is_finite())
}

fn plan(v: &Value, depth: usize, tab: &mut dyn FnMut(&Value) -> Option<Tab>) -> Option<Plan> {
    if depth > MAX_DEPTH {
        return None;
    }
    if let Some([a, b]) = v["parts"].as_array().map(Vec::as_slice) {
        let split = if v["split"] == "below" { Split::Below } else { Split::Right };
        let at = number(&v["at"]).unwrap_or(0.5).clamp(0.05, 0.95);
        return match (plan(a, depth + 1, tab), plan(b, depth + 1, tab)) {
            (Some(a), Some(b)) => Some(Plan::Split(split, at, Box::new([a, b]))),
            (a, b) => a.or(b),
        };
    }
    let (mut tabs, mut active) = (Vec::new(), 0);
    for (k, t) in v["tabs"].as_array()?.iter().enumerate() {
        if let Some(t) = tab(t) {
            if v["active"] == k {
                active = tabs.len();
            }
            tabs.push(t);
        }
    }
    (!tabs.is_empty()).then_some(Plan::Leaf(tabs, active))
}

fn build(tree: &mut Tree<Tab>, at: NodeIndex, plan: Plan) {
    match plan {
        Plan::Leaf(tabs, active) => {
            if let Ok(leaf) = tree.leaf_mut(at) {
                leaf.tabs = tabs;
                let _ = leaf.set_active_tab(active);
            }
        }
        Plan::Split(split, fraction, parts) => {
            let [a, b] = tree.split(at, split, fraction, Node::leaf(Tab::Command));
            let [first, second] = *parts;
            build(tree, a, first);
            build(tree, b, second);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(t: &Tab) -> Option<Value> {
        match t {
            Tab::Command => Some(json!("command")),
            Tab::Files => Some(json!("files")),
            Tab::Variable(n) => Some(json!({"variable": n})),
            _ => None,
        }
    }
    fn tab(v: &Value) -> Option<Tab> {
        match v.as_str() {
            Some("command") => Some(Tab::Command),
            Some("files") => Some(Tab::Files),
            Some(_) => None,
            None => Some(Tab::Variable(v["variable"].as_str()?.into())),
        }
    }

    #[test]
    fn layouts_survive() {
        let variable = |n: &str| Tab::Variable(n.into());
        let mut dock = DockState::new(vec![Tab::Command]);
        let tree = dock.main_surface_mut();
        let [left, right] = tree.split_right(NodeIndex::root(), 0.7, vec![Tab::Figure(3)]);
        tree.split_above(left, 0.6, vec![variable("a"), Tab::Figure(1), variable("b"), variable("c")]);
        tree.split_below(right, 0.25, vec![Tab::Files]);
        let path = dock.find_tab(&variable("b")).unwrap();
        dock.set_active_tab(path).unwrap();
        let float = dock.add_window(vec![variable("d")]);
        dock.get_window_state_mut(float).unwrap().set_position(pos2(5.0, 6.0));
        let saved = save(&dock, &name);
        let again = load(&serde_json::from_str(&saved.to_string()).unwrap(), &mut tab).unwrap();
        assert_eq!(save(&again, &name), saved);
        assert_eq!(saved["main"]["parts"][1], json!({"tabs": ["files"], "active": 0}), "the figure is left out");
        assert_eq!(saved["main"]["parts"][0]["parts"][0]["active"], 1);
        let mut less = |v: &Value| tab(v).filter(|t| *t != variable("a") && *t != Tab::Files);
        let again = save(&load(&saved, &mut less).unwrap(), &name);
        assert_eq!(again["main"]["parts"][0], json!({"tabs": [{"variable": "b"}, {"variable": "c"}], "active": 0}));
        assert_eq!(again["floats"][0]["node"]["tabs"][0]["variable"], "d");
    }
    #[test]
    fn wrong_layouts_are_refused() {
        let mut deep = json!({"tabs": ["command"]});
        for _ in 0..40 {
            deep = json!({"split": "right", "at": 0.5, "parts": [deep, {"tabs": ["files"]}]});
        }
        assert!(load(&json!({"main": deep}), &mut tab).is_some());
        for v in [json!(null), json!({"main": {"tabs": []}}), json!({"main": {"tabs": ["x"], "active": 9}})] {
            assert!(load(&v, &mut tab).is_none());
        }
        assert!(load(&json!({"main": {"tabs": ["files"], "active": 9}}), &mut tab).is_some());
    }
}
