// SPDX-License-Identifier: MPL-2.0
//! The ticks that a picture shows.

use kreide_engine::Ticks;

pub struct Tick {
    /// The value; on a logarithmic axis its logarithm.
    pub at: f64,
    /// Empty for the lines between powers of ten.
    pub text: String,
    /// The distance to the nearest neighbor.
    pub gap: f64,
}

pub fn scale(x: f64, log: bool) -> f64 {
    if !log {
        x
    } else if x > 0.0 {
        x.log10()
    } else {
        f64::NAN
    }
}
pub fn unscale(x: f64, log: bool) -> f64 {
    if log { 10f64.powf(x) } else { x }
}

/// At most `most` ticks with texts: those that the program set, or the automatic ones of the library.
pub fn values(own: &Ticks, limits: [f64; 2], log: bool, most: usize) -> Vec<(f64, String)> {
    let part = 1e-9 * (limits[1] - limits[0]);
    let inside = |t: f64| (limits[0] - part..=limits[1] + part).contains(&t);
    let all: Vec<_> = if own.fixed {
        own.all.iter().filter(|(t, _)| inside(*t)).cloned().collect()
    } else {
        let few = [5.0, 4.0, 3.0, 2.0, 1.0].map(|parts| kreide_engine::ticks(limits, log, parts));
        let few = few.into_iter().reduce(|a, b| if a.len() > most { b } else { a }).unwrap_or_default();
        let step = few.windows(2).map(|w| w[1] - w[0]).reduce(f64::min).unwrap_or(limits[1] - limits[0]);
        let power = |t: f64| Some(t.log10()).filter(|k| log && (k - k.round()).abs() < 1e-9);
        few.into_iter().map(|t| (t, power(t).map_or_else(|| number(t, step), |k| format!("1e{k:.0}")))).collect()
    };
    let stride = all.len().div_ceil(most.max(1)).max(1);
    if most == 0 { vec![] } else { all.into_iter().step_by(stride).collect() }
}

/// The ticks between bounds after the logarithm, with the lines between powers of ten.
pub fn marks(own: &Ticks, bounds: [f64; 2], log: bool, most: usize) -> Vec<Tick> {
    let [a, b] = bounds;
    if !(a.is_finite() && b.is_finite() && a < b) {
        return vec![];
    }
    let all = values(own, bounds.map(|x| unscale(x, log)), log, most);
    let mut marks: Vec<Tick> = all
        .into_iter()
        .map(|(t, text)| Tick { at: scale(t, log), text, gap: b - a })
        .filter(|m| !m.at.is_nan())
        .collect();
    for k in 1..marks.len() {
        let gap = (marks[k].at - marks[k - 1].at).abs();
        marks[k - 1].gap = marks[k - 1].gap.min(gap);
        marks[k].gap = gap;
    }
    let powers = marks.iter().all(|m| (m.at - m.at.round()).abs() < 1e-9 && m.gap > 0.5);
    if log && !own.fixed && powers && b - a < 6.0 {
        let lines =
            (a.floor() as i64..=b.floor() as i64).flat_map(|k| (2..10).map(move |n| k as f64 + f64::from(n).log10()));
        let lines = lines.filter(|x| (a..=b).contains(x));
        marks.extend(lines.map(|at| Tick { at, text: String::new(), gap: 0.1 }));
    }
    marks
}

/// A tick value with the digits that its step needs.
pub fn number(x: f64, step: f64) -> String {
    let step = step.abs();
    if x.abs() < step * 1e-6 {
        return "0".into();
    }
    if x.abs() >= 1e6 || step < 1e-4 {
        let digits = (x.abs().log10().floor() - step.log10().floor()).max(0.0) as usize;
        return format!("{x:.digits$e}");
    }
    format!("{x:.*}", (-(step * 1.000001).log10().floor()).max(0.0) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tick_texts() {
        let t = [(0.30000000000000004, 0.1), (20.0, 5.0), (1e-17, 0.1), (2.5e7, 5e6), (0.00002, 0.00001)];
        assert_eq!(t.map(|(x, s)| number(x, s)), ["0.3", "20", "0", "2.5e7", "2e-5"]);
    }
    #[test]
    fn ticks_of_axes() {
        let texts =
            |t: &Ticks, l, log, most| -> Vec<String> { values(t, l, log, most).into_iter().map(|t| t.1).collect() };
        let auto = Ticks::default();
        assert_eq!(texts(&auto, [0.0, 10.0], false, 6), ["0", "2", "4", "6", "8", "10"]);
        assert_eq!(texts(&auto, [0.0, 10.0], false, 3), ["0", "5", "10"]);
        assert_eq!(texts(&auto, [-0.3, 0.3], false, 9), ["-0.3", "-0.2", "-0.1", "0", "0.1", "0.2", "0.3"]);
        assert_eq!(texts(&auto, [1.0, 1000.0], true, 9), ["1e0", "1e1", "1e2", "1e3"]);
        assert_eq!(texts(&auto, [2.0, 3.0], true, 9), ["2.0", "2.2", "2.4", "2.6", "2.8", "3.0"]);
        assert!(texts(&auto, [1.0, 1.0], false, 5).is_empty() && texts(&auto, [0.0, 1.0], false, 0).is_empty());
        let all = ["a", "b", "c", "d"].into_iter().zip([1.0, 2.0, 7.0, 20.0]).map(|(s, t)| (t, s.to_owned())).collect();
        let own = Ticks { fixed: true, all };
        assert_eq!(texts(&own, [1.0, 10.0], false, 9), ["a", "b", "c"]);
        assert_eq!(texts(&own, [1.0, 10.0], false, 2), ["a", "c"]);
        let m = marks(&auto, [0.0, 2.0], true, 9);
        assert_eq!(m.iter().filter(|m| m.text.is_empty()).count(), 16);
        assert!(m.iter().any(|m| m.at == 2.0 && m.text == "1e2"));
    }
}
