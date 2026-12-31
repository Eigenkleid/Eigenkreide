// SPDX-License-Identifier: MPL-2.0
use crate::{
    figure::{LineStyle, Object},
    space::{Color, Colors, Mesh, Path, SpaceText},
    value::Value,
};

/// The places that a label can take on its line.
const PLACES: usize = 8;

/// A point of the plane with its height.
type Corner = [f64; 3];

/// The filled bands, and the lines with their labels.
pub(crate) fn contour(o: &Object, colors: &Colors<'_>) -> Option<(Mesh, Vec<Path>, Vec<SpaceText>)> {
    let z = o.get("ZData").filter(Value::is_number)?;
    let d = z.dims();
    let (m, n, z) = (d[0], d[1], z.reals());
    let (x, y) = (o.numbers("XData"), o.numbers("YData"));
    if z.len() != m * n || !(x.len() == m * n || x.len() == n) || !(y.len() == m * n || y.len() == m) {
        return None;
    }
    let levels = o.numbers("LevelList");
    let fill = o.is("Fill", "on");
    let high = o.is("ZLocation", "levels");
    let color = |level: f64| colors.at(level, false).unwrap_or([128, 128, 128, 255]);
    let mut mesh = Mesh {
        points: vec![],
        triangles: vec![],
        colors: vec![],
        flat: true,
        edges: vec![],
        edge_colors: vec![],
        edge_width: 0.5,
    };
    if fill {
        let at = |i: usize, j: usize| {
            let k = i + j * m;
            [if x.len() == m * n { x[k] } else { x[j] }, if y.len() == m * n { y[k] } else { y[i] }, z[k]]
        };
        let mut bands: Vec<[f64; 2]> = levels.windows(2).map(|w| [w[0], w[1]]).collect();
        bands.extend(levels.last().map(|l| [*l, f64::INFINITY]));
        if o.is("LevelListMode", "auto") {
            bands.extend(levels.first().map(|l| [f64::NEG_INFINITY, *l]));
        }
        for j in 0..n.saturating_sub(1) {
            for i in 0..m.saturating_sub(1) {
                cell(&mut mesh, [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)], &bands, &color);
            }
        }
    }
    let own = ["LineColor", "Color", "EdgeColor"].iter().find_map(|p| o.color(p));
    let own = own.or(fill.then_some([0, 0, 0])).map(|[r, g, b]| [r, g, b, 255]);
    let hidden = o.style() == LineStyle::None || o.is("LineColor", "none") || o.is("EdgeColor", "none");
    let (mut paths, mut texts) = (vec![], vec![]);
    let matrix = o.numbers("ContourMatrix");
    let mut rest = &matrix[..];
    while let [level, count, more @ ..] = rest {
        let (level, line) = (*level, more.get(..2 * *count as usize)?);
        rest = &more[line.len()..];
        let height = if high { level } else { 0.0 };
        let points: Vec<_> = line.chunks(2).map(|p| [p[0], p[1], height]).collect();
        if o.is("ShowText", "on") && points.len() > 5 {
            let text = crate::Label { text: short(level), ..Default::default() };
            let place = |k: usize| points[(2 * k + 1) * points.len() / (2 * PLACES)];
            let places = (0..PLACES).map(|k| place((k + texts.len()) % PLACES)).collect();
            texts.push(SpaceText { at: place(0), text, color: [0; 3], places });
        }
        if !hidden {
            paths.push(Path {
                name: String::new(),
                points,
                colors: vec![own.unwrap_or_else(|| color(level))],
                pairs: false,
                style: o.style(),
                width: o.number("LineWidth", 0.5) as f32,
                mark: None,
            });
        }
    }
    Some((mesh, paths, texts))
}

/// A number with four digits at most.
fn short(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    let digits = (3.0 - x.abs().log10().floor()).clamp(0.0, 12.0) as usize;
    let s = format!("{x:.digits$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s }
}

/// Adds the bands of a grid cell. The borders are the same straight lines as in the contour matrix.
fn cell(mesh: &mut Mesh, c: [Corner; 4], bands: &[[f64; 2]], color: &dyn Fn(f64) -> Color) {
    let z = c.map(|p| p[2]);
    if z.iter().any(|z| !z.is_finite()) {
        return;
    }
    let (low, high) = z.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), z| (a.min(*z), b.max(*z)));
    let saddle = (z[0] > z[1]) == (z[1] < z[2]) && (z[1] < z[2]) == (z[2] > z[3]) && (z[2] > z[3]) == (z[3] < z[0]);
    for band in bands.iter().filter(|b| b[0] <= high && b[1] > low) {
        let color = color(if band[0].is_finite() { band[0] } else { f64::MIN });
        if saddle {
            let middle = [0, 1, 2].map(|k| c.iter().map(|p| p[k]).sum::<f64>() / 4.0);
            for k in 0..4 {
                polygon(mesh, &clip(&[c[k], c[(k + 1) % 4], middle], *band), color);
            }
        } else {
            polygon(mesh, &clip(&c, *band), color);
        }
    }
}

/// The part of a polygon with heights in the band.
fn clip(p: &[Corner], [low, high]: [f64; 2]) -> Vec<Corner> {
    let mut out = Vec::with_capacity(8);
    for (k, a) in p.iter().enumerate() {
        let b = &p[(k + 1) % p.len()];
        if (low..=high).contains(&a[2]) {
            out.push(*a);
        }
        let mut cuts = [low, high];
        if a[2] > b[2] {
            cuts.reverse();
        }
        for cut in cuts.into_iter().filter(|c| (a[2] < *c && *c < b[2]) || (b[2] < *c && *c < a[2])) {
            let t = (cut - a[2]) / (b[2] - a[2]);
            out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), cut]);
        }
    }
    out
}

fn polygon(mesh: &mut Mesh, p: &[Corner], color: Color) {
    if p.len() < 3 {
        return;
    }
    let first = mesh.points.len() as u32;
    mesh.points.extend(p.iter().map(|p| [p[0], p[1], 0.0]));
    mesh.colors.extend(p.iter().map(|_| color));
    mesh.triangles.extend((1..p.len() as u32 - 1).map(|k| [first, first + k, first + k + 1]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_texts() {
        assert_eq!([1.0, -0.020738011, 6.483426, 1500.0].map(short), ["1", "-0.02074", "6.483", "1500"]);
    }
    #[test]
    fn bands_cover_a_cell_once() {
        for z in [[0.0, 1.0, 2.0, 1.0], [0.0, 3.0, 0.5, 2.5], [1.0; 4]] {
            let c = [[0.0, 0.0, z[0]], [0.0, 1.0, z[1]], [1.0, 1.0, z[2]], [1.0, 0.0, z[3]]];
            let parts = if z[1] > 2.0 { 4 } else { 1 };
            let bands = [[f64::NEG_INFINITY, 0.7], [0.7, 1.3], [1.3, f64::INFINITY]];
            let area = |p: &[Corner]| {
                let turn = |k: usize| p[k][0] * p[(k + 1) % p.len()][1] - p[(k + 1) % p.len()][0] * p[k][1];
                (0..p.len()).map(turn).sum::<f64>().abs() / 2.0
            };
            let middle = [0.5, 0.5, z.iter().sum::<f64>() / 4.0];
            let pieces = |k: usize| if parts == 1 { c.to_vec() } else { vec![c[k], c[(k + 1) % 4], middle] };
            let sum: f64 = (0..parts).flat_map(|k| bands.map(|b| area(&clip(&pieces(k), b)))).sum();
            assert!((sum - 1.0).abs() < 1e-12, "{z:?}: {sum}");
        }
    }
}
