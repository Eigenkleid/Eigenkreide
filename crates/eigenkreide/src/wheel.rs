// SPDX-License-Identifier: MPL-2.0
//! The mouse wheel zooms axes. Two fingers on a trackpad move 2-D axes, and a pinch zooms them.

use eframe::egui::{Context, Event, Id, MouseWheelSource, MouseWheelUnit, Pos2, Rect, TouchPhase, Vec2};

/// The points of the wheel for a zoom by the factor e; one step of a mouse has 40 points.
const POINTS: f64 = 300.0;

/// The turn of the wheel in a frame, for the axes of a figure.
#[derive(Default)]
pub struct Wheel {
    /// The pointer, when the axes can use the wheel.
    pub at: Option<Pos2>,
    /// The pointer is in the box of axes, and not on their numbers.
    pub inside: bool,
    delta: Vec2,
    alt: bool,
    fingers: bool,
}

/// The state of a trackpad between frames.
#[derive(Clone, Copy, Default)]
struct Pad {
    pass: u64,
    touched: bool,
    fingers: bool,
}

impl Pad {
    /// Only fingers have a start and give points; the wheel of a mouse gives lines, or points without a start.
    fn event(&mut self, unit: MouseWheelUnit, phase: TouchPhase, source: MouseWheelSource) {
        let points = unit == MouseWheelUnit::Point && source != MouseWheelSource::Wheel;
        match phase {
            TouchPhase::Start => (self.touched, self.fingers) = (points, points),
            TouchPhase::Move => self.fingers = points && (self.touched || source == MouseWheelSource::Momentum),
            TouchPhase::End | TouchPhase::Cancel => self.touched = false,
        }
    }
}

impl Wheel {
    pub fn read(ctx: &Context, at: Option<Pos2>) -> Self {
        let id = Id::unique(("trackpad", ctx.viewport_id()));
        let pass = ctx.cumulative_pass_nr();
        let mut pad: Pad = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
        if pad.pass != pass {
            pad.pass = pass;
            ctx.input(|i| {
                for e in &i.events {
                    if let Event::MouseWheel { unit, phase, source, .. } = e {
                        pad.event(*unit, *phase, *source);
                    }
                }
            });
            ctx.data_mut(|d| d.insert_temp(id, pad));
        }
        let (delta, alt) = ctx.input(|i| (i.smooth_scroll_delta(), i.modifiers.alt));
        Self { at, inside: false, delta, alt, fingers: pad.fingers }
    }
    /// The way of two fingers.
    pub fn pan(&self) -> Vec2 {
        if self.at.is_some() && self.fingers { self.delta } else { Vec2::ZERO }
    }
    /// The factor for a 3-D view.
    pub fn space(&self) -> f64 {
        if self.at.is_some() { (f64::from(self.delta.y) / POINTS).exp() } else { 1.0 }
    }
    /// The factors for x and y of 2-D axes with the box `frame` and the numbers in `outer`. Shift is for x only, Alt for
    /// y only, and on the numbers of an axis only this axis zooms.
    pub fn zoom(&self, frame: Rect, outer: Rect, equal: bool) -> [f64; 2] {
        let turn = if self.delta.y == 0.0 { self.delta.x } else { self.delta.y };
        let Some(p) = self.at.filter(|_| turn != 0.0 && !self.fingers) else { return [1.0; 2] };
        let on = if frame.contains(p) {
            [!self.alt, self.alt || self.delta.y != 0.0]
        } else if self.inside || !outer.contains(p) {
            [false; 2]
        } else {
            let (x, y) = (frame.x_range().contains(p.x), frame.y_range().contains(p.y));
            [x && p.y > frame.bottom(), y && p.x < frame.left()]
        };
        let on = if equal { [on[0] || on[1]; 2] } else { on };
        on.map(|on| if on { (f64::from(turn) / POINTS).exp() } else { 1.0 })
    }
}

/// Limits that numbers can still show; more zoom is not possible.
pub fn possible([a, b]: [f64; 2]) -> bool {
    a.is_finite() && b.is_finite() && b - a > 1e-10 * a.abs().max(b.abs()) && b - a < 1e300
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn fingers_and_wheels() {
        use MouseWheelSource::*;
        use MouseWheelUnit::*;
        use TouchPhase::*;
        let mut pad = Pad::default();
        let mut test = |unit, phase, source| {
            pad.event(unit, phase, source);
            pad.fingers
        };
        assert!(!test(Line, Move, Wheel));
        assert!(!test(Point, Move, Trackpad), "a mouse with small steps");
        assert!(test(Point, Start, Trackpad) && test(Point, Move, Trackpad));
        assert!(test(Point, End, Trackpad) && test(Point, Move, Momentum));
        assert!(!test(Line, Move, Wheel));
        assert!(test(Point, Start, Unknown) && test(Point, Move, Unknown), "Wayland");
        assert!(!test(Line, Start, Unknown) && !test(Line, Move, Unknown));
    }

    #[test]
    fn axes_that_zoom() {
        let frame = Rect::from_min_max(pos2(50.0, 0.0), pos2(150.0, 100.0));
        let outer = Rect::from_min_max(pos2(0.0, -20.0), pos2(150.0, 130.0));
        let on = |x, y, delta, alt, equal| {
            let w = Wheel { at: Some(pos2(x, y)), delta, alt, ..Default::default() };
            w.zoom(frame, outer, equal).map(|f| f > 1.0)
        };
        let turn = vec2(0.0, 40.0);
        assert_eq!(on(100.0, 50.0, turn, false, false), [true, true]);
        assert_eq!(on(100.0, 50.0, vec2(40.0, 0.0), false, false), [true, false], "Shift");
        assert_eq!(on(100.0, 50.0, turn, true, false), [false, true], "Alt");
        assert_eq!(on(100.0, 110.0, turn, false, false), [true, false]);
        assert_eq!(on(20.0, 50.0, turn, false, false), [false, true]);
        assert_eq!(on(20.0, 50.0, turn, false, true), [true, true]);
        assert_eq!(on(20.0, 110.0, turn, false, false), [false, false]);
        assert_eq!(on(100.0, 200.0, turn, false, false), [false, false]);
        assert!(possible([1.0, 1.001]) && !possible([1.0, 1.0 + 1e-12]) && !possible([0.0, f64::INFINITY]));
    }
}
