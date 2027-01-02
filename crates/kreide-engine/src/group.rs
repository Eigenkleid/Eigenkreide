// SPDX-License-Identifier: MPL-2.0
//! The objects of axes, also those in groups (hggroup), transforms (hgtransform) and plots of graphs (graphplot).
use crate::figure::Object;

/// Moves the points of an object, for example turns them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement(
    /// Four rows and columns, column after column. None leaves the points where they are.
    Option<[f64; 16]>,
);

impl Placement {
    pub fn new(m: [f64; 16]) -> Self {
        let unit = (0..16).all(|k| m[k] == f64::from(u8::from(k % 5 == 0)));
        Self((!unit).then_some(m))
    }
    pub fn is_unit(&self) -> bool {
        self.0.is_none()
    }
    /// The inner placement first, and then this one.
    pub fn after(&self, inner: &Self) -> Self {
        let (Some(a), Some(b)) = (&self.0, &inner.0) else { return Self(self.0.or(inner.0)) };
        Self::new(std::array::from_fn(|k| (0..4).map(|i| a[k % 4 + 4 * i] * b[i + k / 4 * 4]).sum()))
    }
    pub fn apply(&self, p: [f64; 3]) -> [f64; 3] {
        let Some(m) = &self.0 else { return p };
        [0, 1, 2].map(|r| m[r] * p[0] + m[r + 4] * p[1] + m[r + 8] * p[2] + m[r + 12])
    }
    pub fn flat(&self, p: [f64; 2]) -> [f64; 2] {
        let [x, y, _] = self.apply([p[0], p[1], 0.0]);
        [x, y]
    }
}

pub(crate) struct Part {
    pub object: Object,
    pub kind: String,
    pub place: Placement,
    /// The name in the legend.
    pub name: String,
    /// The side of yyaxis, see kreide_object_side.
    pub side: i32,
}

/// The visible objects of the axes. A group with a name gives it to its first object.
pub(crate) fn parts(a: &Object) -> Vec<Part> {
    let labels = ["Title", "XLabel", "YLabel", "ZLabel"].map(|p| a.object(p).map(|o| o.id()));
    let mut all = Vec::new();
    let other = a.other_label().map(|o| o.id());
    for c in a.children().filter(|c| !labels.contains(&Some(c.id())) && other != Some(c.id())) {
        let (side, first) = (c.side(), all.len());
        collect(c, Placement::default(), None, &mut all);
        all[first..].iter_mut().for_each(|p| p.side = side);
    }
    all
}

fn collect(o: Object, place: Placement, group: Option<&mut String>, all: &mut Vec<Part>) {
    if o.is("Visible", "off") {
        return;
    }
    let kind = o.kind();
    let own = || if o.is("HandleVisibility", "off") { String::new() } else { o.string("DisplayName") };
    if !matches!(kind.as_str(), "hggroup" | "hgtransform" | "graphplot") {
        let name = match group {
            Some(_) if matches!(kind.as_str(), "text" | "light") => String::new(),
            Some(g) => std::mem::take(g),
            None => own(),
        };
        return all.push(Part { object: o, kind, place, name, side: 0 });
    }
    let place = match <[f64; 16]>::try_from(if kind == "hgtransform" { o.numbers("Matrix") } else { vec![] }) {
        Ok(m) => place.after(&Placement::new(m)),
        Err(_) => place,
    };
    let mut name = if group.is_none() { own() } else { String::new() };
    let name = group.unwrap_or(&mut name);
    for c in o.children() {
        collect(c, place, Some(&mut *name), all);
    }
}

#[cfg(test)]
mod tests {
    use super::Placement;

    #[test]
    fn placements_combine() {
        let mut turn = [0.0; 16];
        (turn[1], turn[4], turn[10], turn[15]) = (1.0, -1.0, 1.0, 1.0);
        let mut shift = std::array::from_fn(|k| f64::from(u8::from(k % 5 == 0)));
        assert!(Placement::new(shift).is_unit());
        shift[12] = 10.0;
        let (turn, shift) = (Placement::new(turn), Placement::new(shift));
        assert_eq!(shift.after(&turn).apply([1.0, 2.0, 3.0]), [8.0, 1.0, 3.0]);
        assert_eq!(turn.after(&shift).flat([1.0, 2.0]), [-2.0, 11.0]);
        assert_eq!(Placement::default().after(&turn), turn);
    }
}
