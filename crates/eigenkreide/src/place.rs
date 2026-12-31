// SPDX-License-Identifier: MPL-2.0
//! The place of the main window on the screens.

use serde_json::{Value, json};
use winit::{
    dpi::{LogicalPosition, LogicalSize, PhysicalPosition},
    window::Window,
};

/// macOS places windows in points, and other systems in pixels.
const POINTS: bool = cfg!(target_os = "macos");
const SMALLEST: [f64; 2] = [400.0, 300.0];

#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    at: [f64; 2],
    size: [f64; 2],
}

/// The window when it does not fill the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// None where the system does not tell it (Wayland).
    at: Option<[f64; 2]>,
    /// In points.
    size: [f64; 2],
    pub maximized: bool,
}

impl Place {
    /// The place now; a window that fills the screen keeps its earlier place.
    pub fn of(window: &Window, old: Option<Self>) -> Option<Self> {
        if window.is_minimized() == Some(true) {
            return old;
        }
        let maximized = window.is_maximized();
        if let Some(o) = old.filter(|_| maximized || window.fullscreen().is_some()) {
            return Some(Self { maximized, ..o });
        }
        let scale = window.scale_factor();
        let unit = if POINTS { scale } else { 1.0 };
        let at = window.outer_position().ok().map(|p| [f64::from(p.x) / unit, f64::from(p.y) / unit]);
        let size = window.inner_size().to_logical::<f64>(scale);
        // A window that is not shown yet can have no size.
        (size.width >= 1.0 && size.height >= 1.0).then_some(Self { at, size: [size.width, size.height], maximized })
    }
    pub fn json(&self) -> Value {
        json!({"at": self.at, "size": self.size, "maximized": self.maximized})
    }
    pub fn from_json(v: &Value) -> Option<Self> {
        let pair = |v: &Value| match v.as_array()?.as_slice() {
            [a, b] => Some([a.as_f64()?, b.as_f64()?]),
            _ => None,
        };
        let size = pair(&v["size"])?;
        Some(Self { at: pair(&v["at"]), size, maximized: v["maximized"] == true })
    }
    /// Moves the window there, or to the nearest place where all of it is on a screen.
    pub fn restore(&self, window: &Window) {
        let screens: Vec<(Area, f64)> = window
            .available_monitors()
            .map(|m| {
                let (p, s, scale) = (m.position(), m.size(), m.scale_factor());
                let unit = if POINTS { scale } else { 1.0 };
                let at = [f64::from(p.x) / unit, f64::from(p.y) / unit];
                (Area { at, size: [f64::from(s.width) / unit, f64::from(s.height) / unit] }, scale / unit)
            })
            .collect();
        let (at, size) = fit(self.at, self.size, &screens);
        let _ = window.request_inner_size(LogicalSize::new(size[0], size[1]));
        if let Some([x, y]) = at {
            if POINTS {
                window.set_outer_position(LogicalPosition::new(x, y));
            } else {
                window.set_outer_position(PhysicalPosition::new(x, y));
            }
        }
        if self.maximized {
            window.set_maximized(true);
        }
    }
}

/// Each screen has its scale from points to its unit. Without a position, the system selects one.
fn fit(at: Option<[f64; 2]>, size: [f64; 2], screens: &[(Area, f64)]) -> (Option<[f64; 2]>, [f64; 2]) {
    let least = [0, 1].map(|k| size[k].max(SMALLEST[k]));
    let overlap = |s: &(Area, f64)| {
        let Some(at) = at else { return 0.0 };
        let side = |k: usize| {
            let end = (at[k] + least[k] * s.1).min(s.0.at[k] + s.0.size[k]);
            (end - at[k].max(s.0.at[k])).max(0.0)
        };
        side(0) * side(1)
    };
    let best = screens.iter().max_by(|a, b| overlap(a).total_cmp(&overlap(b)));
    let Some(s) = best else { return (None, least) };
    let size = [0, 1].map(|k| least[k].min(s.0.size[k] / s.1));
    if overlap(s) == 0.0 {
        let largest = |k: usize| screens.iter().map(|s| s.0.size[k] / s.1).fold(f64::INFINITY, f64::min);
        return (None, [0, 1].map(|k| least[k].min(largest(k))));
    }
    let place = |at: [f64; 2]| [0, 1].map(|k| at[k].min(s.0.at[k] + s.0.size[k] - size[k] * s.1).max(s.0.at[k]));
    (at.map(place), size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_stay_on_a_screen() {
        let screen = |x: f64, y: f64, w: f64, h: f64, scale: f64| (Area { at: [x, y], size: [w, h] }, scale);
        let one = [screen(0.0, 0.0, 1500.0, 900.0, 1.0)];
        let two = [one[0], screen(1500.0, -200.0, 2000.0, 1200.0, 1.0)];
        let size = [800.0, 600.0];
        assert_eq!(fit(Some([100.0, 50.0]), size, &one), (Some([100.0, 50.0]), size));
        assert_eq!(fit(Some([1200.0, 700.0]), size, &one), (Some([700.0, 300.0]), size), "partly outside");
        assert_eq!(fit(Some([2000.0, -100.0]), size, &two), (Some([2000.0, -100.0]), size));
        assert_eq!(fit(Some([2000.0, 0.0]), size, &one), (None, size), "the second screen is gone");
        assert_eq!(fit(Some([-10.0, 0.0]), [3000.0, 3000.0], &one), (Some([0.0, 0.0]), [1500.0, 900.0]));
        assert_eq!(fit(None, size, &one), (None, size));
        assert_eq!(fit(Some([0.0, 0.0]), [1.0, 1.0], &one).1, SMALLEST);
        assert_eq!(fit(Some([0.0, 0.0]), size, &[]), (None, size));
        let fine = [screen(0.0, 0.0, 3000.0, 1800.0, 2.0)];
        assert_eq!(fit(Some([2000.0, 0.0]), size, &fine), (Some([1400.0, 0.0]), size), "pixels and points");
    }
    #[test]
    fn places_survive_the_file() {
        for at in [None, Some([1.5, -20.0])] {
            let p = Place { at, size: [900.0, 700.0], maximized: true };
            assert_eq!(Place::from_json(&p.json()), Some(p));
        }
        assert_eq!(Place::from_json(&json!({"size": [1]})), None);
    }
}
