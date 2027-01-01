// SPDX-License-Identifier: MPL-2.0
//! Triangles for the faces of patches, which can have any shape.

use crate::{space::Color, value::Value};
use eigenkleid_sys::kreide_triangles;
use std::collections::HashMap;

type Point = [f64; 3];

/// The sum of the areas as a vector in the direction of the normal; parts that turn the other way count as positive.
fn normal(points: &[Point], f: &[u32]) -> Point {
    let side = |k: u32| [0, 1, 2].map(|i| points[k as usize][i] - points[f[0] as usize][i]);
    let mut n = [0.0; 3];
    for w in f[1..].windows(2) {
        let (a, b) = (side(w[0]), side(w[1]));
        let t = [0, 1, 2].map(|i| (a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3]) / 2.0);
        let sign = if (0..3).map(|i| n[i] * t[i]).sum::<f64>() < 0.0 { -1.0 } else { 1.0 };
        (0..3).for_each(|i| n[i] += sign * t[i]);
    }
    n
}

/// The two axes of the plane in which a face is the largest.
fn plane(n: Point) -> [usize; 2] {
    let large = (0..3).fold(2, |m, i| if n[i].abs() > n[m].abs() { i } else { m });
    [(large + 1) % 3, (large + 2) % 3]
}

/// A face that goes once around, with all turns in one direction.
pub fn is_convex(points: &[Point], f: &[u32]) -> bool {
    if f.len() < 4 {
        return true;
    }
    let [i, j] = plane(normal(points, f));
    let at = |k: usize| points[f[k % f.len()] as usize];
    let side = |k: usize| [at(k + 1)[i] - at(k)[i], at(k + 1)[j] - at(k)[j]];
    let sides: Vec<[f64; 2]> = (0..f.len()).map(side).filter(|s| *s != [0.0; 2]).collect();
    let (mut left, mut right, mut round) = (false, false, 0.0);
    for (k, a) in sides.iter().enumerate() {
        let b = sides[(k + 1) % sides.len()];
        let (cross, dot) = (a[0] * b[1] - a[1] * b[0], a[0] * b[0] + a[1] * b[1]);
        left |= cross > 0.0;
        right |= cross < 0.0;
        round += cross.atan2(dot).abs();
    }
    !(left && right) && round < 3.0 * std::f64::consts::PI
}

/// Points for the triangles, behind those of the mesh.
pub struct Extra {
    first: u32,
    pub points: Vec<Point>,
    pub colors: Vec<Color>,
}

impl Extra {
    pub fn new(first: usize) -> Self {
        Self { first: first as u32, points: Vec::new(), colors: Vec::new() }
    }

    /// Covers the points that are inside of an odd number of parts.
    pub fn add(&mut self, points: &[Point], parts: &[Vec<u32>], color: &dyn Fn(u32) -> Color, out: &mut Vec<[u32; 3]>) {
        let size = |n: &Point| n.iter().map(|x| x * x).sum::<f64>();
        let all = parts.iter().map(|p| normal(points, p));
        let [i, j] = plane(all.max_by(|a, b| size(a).total_cmp(&size(b))).unwrap_or_default());
        let flat = |k: u32| [points[k as usize][i], points[k as usize][j]];
        let mut pairs: Vec<[f64; 2]> = Vec::new();
        let mut known = HashMap::new();
        // -0.0 and 0.0 are one place.
        let key = |q: [f64; 2]| q.map(|x| (x + 0.0).to_bits());
        for p in parts {
            pairs.extend(p.iter().map(|k| flat(*k)));
            pairs.push([f64::NAN; 2]);
            for k in p {
                known.entry(key(flat(*k))).or_insert((points[*k as usize], color(*k)));
            }
        }
        let Some(v) = Value::new(unsafe { kreide_triangles(pairs.as_ptr().cast(), pairs.len()) }) else { return };
        let mut places = HashMap::new();
        for t in v.reals().as_chunks::<6>().0 {
            out.push([0, 1, 2].map(|c| {
                let q = [t[2 * c], t[2 * c + 1]];
                *places.entry(key(q)).or_insert_with(|| {
                    let (p, c) =
                        known.get(&key(q)).copied().unwrap_or_else(|| between(points, parts, color, q, [i, j]));
                    self.points.push(p);
                    self.colors.push(c);
                    self.first + self.points.len() as u32 - 1
                })
            }));
        }
    }
}

/// The point and the color where sides cross, from the nearest side.
fn between(
    points: &[Point],
    parts: &[Vec<u32>],
    color: &dyn Fn(u32) -> Color,
    q: [f64; 2],
    [i, j]: [usize; 2],
) -> (Point, Color) {
    let mut best = (f64::INFINITY, 0.0, [parts[0][0]; 2]);
    for p in parts {
        for (k, a) in p.iter().enumerate() {
            let ends = [*a, p[(k + 1) % p.len()]];
            let [a, b] = ends.map(|k| [points[k as usize][i], points[k as usize][j]]);
            let (d, e) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
            let length = d[0] * d[0] + d[1] * d[1];
            let t = if length > 0.0 { ((d[0] * e[0] + d[1] * e[1]) / length).clamp(0.0, 1.0) } else { 0.0 };
            let far = (e[0] - t * d[0]).hypot(e[1] - t * d[1]);
            if far < best.0 {
                best = (far, t, ends);
            }
        }
    }
    let (_, t, [a, b]) = best;
    let (p, r) = (points[a as usize], points[b as usize]);
    let mut point = [0, 1, 2].map(|k| p[k] + t * (r[k] - p[k]));
    (point[i], point[j]) = (q[0], q[1]);
    let (c, d) = (color(a), color(b));
    let mix = |k: usize| (f64::from(c[k]) + t * (f64::from(d[k]) - f64::from(c[k]))).round() as u8;
    (point, [0, 1, 2, 3].map(mix))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The area of the triangles, and the places and colors of their corners.
    fn cover(loops: &[&[Point]]) -> (f64, Extra) {
        let points: Vec<Point> = loops.iter().flat_map(|l| l.to_vec()).collect();
        let mut first = 0;
        let parts: Vec<Vec<u32>> = loops
            .iter()
            .map(|l| {
                first += l.len() as u32;
                (first - l.len() as u32..first).collect()
            })
            .collect();
        let (mut more, mut out) = (Extra::new(0), Vec::new());
        more.add(&points, &parts, &|k| [(10 * k) as u8, 0, 0, 255], &mut out);
        let area = |t: &[u32; 3]| normal(&more.points, t).iter().map(|x| x * x).sum::<f64>().sqrt();
        (out.iter().map(area).sum(), more)
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9 * b.abs().max(1.0), "{a} and not {b}");
    }

    #[test]
    fn areas_are_exact() {
        let notch: &[Point] = &[[0., 0., 0.], [4., 0., 0.], [4., 3., 0.], [2., 1., 0.], [0., 3., 0.]];
        near(cover(&[notch]).0, 8.0);
        let square = |a: f64, b: f64| [[a, a, 0.], [b, a, 0.], [b, b, 0.], [a, b, 0.]];
        near(cover(&[&square(0., 4.), &square(1., 3.)]).0, 12.0);
        near(cover(&[&square(0., 1.), &square(2., 4.)]).0, 5.0);
        // In the plane x = y.
        let upright: Vec<Point> = notch.iter().map(|p| [p[0], p[0], p[1]]).collect();
        near(cover(&[&upright]).0, 8.0 * 2f64.sqrt());
        let wave: Vec<Point> = (0..400).map(|k| [k as f64 / 40.0, (k as f64 / 8.0).sin(), 0.0]).collect();
        let mut whole = wave.clone();
        whole.extend([[wave[399][0], -3.0, 0.0], [0.0, -3.0, 0.0]]);
        let exact: f64 = wave.windows(2).map(|w| (w[1][0] - w[0][0]) * ((w[0][1] + w[1][1]) / 2.0 + 3.0)).sum();
        near(cover(&[&whole]).0, exact);
    }
    #[test]
    fn crossing_sides_get_a_point_between() {
        let (area, more) = cover(&[&[[0., 0., 0.], [2., 2., 4.], [2., 0., 0.], [0., 2., 4.]]]);
        let k = more.points.iter().position(|p| (p[0] - 1.0).abs() < 1e-12).unwrap();
        assert_eq!((more.points[k][1], more.points[k][2]), (1.0, 2.0));
        assert!([5, 25].contains(&more.colors[k][0]), "{:?}", more.colors[k]);
        near(area, 2.0 * 5f64.sqrt());
    }
    #[test]
    fn convex_faces() {
        let p = [[0., 0., 0.], [2., 0., 0.], [2., 2., 0.], [0., 2., 0.], [1., 0.5, 0.]];
        assert!(is_convex(&p, &[0, 1, 2, 3]) && is_convex(&p, &[3, 2, 1, 0]));
        assert!(!is_convex(&p, &[0, 2, 1, 3]) && !is_convex(&p, &[0, 4, 1, 2]));
        let star: Vec<Point> = (0..5).map(|k| f64::from(k) * 2.513274).map(|a| [a.cos(), a.sin(), 0.0]).collect();
        assert!(!is_convex(&star, &[0, 1, 2, 3, 4]));
    }
}
