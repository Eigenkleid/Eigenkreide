// SPDX-License-Identifier: MPL-2.0
use kreide_engine::Space;

/// How the data goes to the picture. The box of the axes is the cube from -1 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub limits: [[f64; 2]; 3],
    pub log: [bool; 3],
    pub reverse: [bool; 3],
    /// Azimuth and elevation in degrees.
    pub angles: [f64; 2],
    /// Half of the size of the box.
    pub half: [f64; 3],
    /// Pixels for one unit of the box.
    pub scale: f64,
    /// Size of the picture in pixels.
    pub size: [f64; 2],
}

impl View {
    /// A view of the whole box, with the given limits and angles, in a picture of the given size.
    pub fn fit(space: &Space, limits: [[f64; 2]; 3], angles: [f64; 2], size: [f64; 2]) -> Self {
        let mut v =
            Self { limits, log: space.log, reverse: space.reverse, angles, half: [1.0, 1.0, 0.8], scale: 1.0, size };
        if let Some(a) = space.aspect {
            let h = [0, 1, 2].map(|k| (v.at(limits[k][1], k) - v.at(limits[k][0], k)) / a[k]);
            let most = h.iter().copied().fold(0.0, f64::max);
            v.half = h.map(|h| h / most);
        } else if v.is_flat() {
            v.half = [size[0] / size[1], 1.0, 1.0];
        }
        let corners = (0..8).map(|c| [0, 1, 2].map(|k| if c >> k & 1 == 1 { 1.0 } else { -1.0 }));
        let far = corners.map(|c| v.turn(c)).fold([0.0f64; 2], |m, p| [m[0].max(p[0].abs()), m[1].max(p[1].abs())]);
        v.scale = (size[0] / 2.0 / far[0]).min(size[1] / 2.0 / far[1]);
        v
    }
    /// True when the view is from above, so that the picture is a usual 2-D plot.
    pub fn is_flat(&self) -> bool {
        self.angles == [0.0, 90.0]
    }

    fn at(&self, x: f64, k: usize) -> f64 {
        if self.log[k] { x.log10() } else { x }
    }
    /// A point of the data in the box.
    pub fn normalize(&self, p: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| {
            let [a, b] = self.limits[k].map(|x| self.at(x, k));
            let n = 2.0 * (self.at(p[k], k) - a) / (b - a) - 1.0;
            if self.reverse[k] { -n } else { n }
        })
    }
    /// Right, up, and the direction to the camera.
    pub fn directions(&self) -> [[f64; 3]; 3] {
        let ((sa, ca), (se, ce)) = (self.angles[0].to_radians().sin_cos(), self.angles[1].to_radians().sin_cos());
        [[ca, sa, 0.0], [-se * sa, se * ca, ce], [sa * ce, -ca * ce, se]]
    }
    fn turn(&self, n: [f64; 3]) -> [f64; 3] {
        self.directions().map(|d| (0..3).map(|k| d[k] * n[k] * self.half[k]).sum())
    }
    /// The pixel of a point in the box, from the upper left corner, and its nearness.
    pub fn project(&self, n: [f64; 3]) -> [f64; 3] {
        let p = self.turn(n);
        [self.size[0] / 2.0 + self.scale * p[0], self.size[1] / 2.0 - self.scale * p[1], p[2]]
    }

    /// The data x and y at a pixel, when the view is from above.
    pub fn data_at(&self, pixel: [f64; 2]) -> Option<[f64; 2]> {
        let (a, b) = (self.project([-1.0; 3]), self.project([1.0; 3]));
        self.is_flat().then(|| {
            [0, 1].map(|k| {
                let part = (pixel[k] - a[k]) / (b[k] - a[k]);
                let part = if self.reverse[k] { 1.0 - part } else { part };
                let [low, high] = self.limits[k].map(|x| self.at(x, k));
                let x = low + part * (high - low);
                if self.log[k] { 10f64.powf(x) } else { x }
            })
        })
    }

    pub(crate) fn matrix(&self) -> [[f32; 4]; 4] {
        let d = self.directions();
        let radius = 1.01 * self.half.iter().map(|h| h * h).sum::<f64>().sqrt();
        let row = [2.0 * self.scale / self.size[0], 2.0 * self.scale / self.size[1], -0.5 / radius];
        let mut m = [[0.0; 4]; 4];
        for c in 0..3 {
            for r in 0..3 {
                m[c][r] = (row[r] * d[r][c] * self.half[c]) as f32;
            }
        }
        m[3] = [0.0, 0.0, 0.5, 1.0];
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(angles: [f64; 2]) -> View {
        View {
            limits: [[0.0, 10.0]; 3],
            log: [false; 3],
            reverse: [false; 3],
            angles,
            half: [1.0; 3],
            scale: 50.0,
            size: [200.0, 200.0],
        }
    }
    fn close(a: [f64; 3], b: [f64; 3]) {
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9), "{a:?} {b:?}");
    }

    #[test]
    fn directions_of_views() {
        close(view([0.0, 90.0]).project([1.0, 1.0, 0.0]), [150.0, 50.0, 0.0]);
        close(view([0.0, 0.0]).project([1.0, -1.0, 1.0]), [150.0, 50.0, 1.0]);
        close(view([90.0, 0.0]).project([1.0, 1.0, -1.0]), [150.0, 150.0, 1.0]);
    }
    #[test]
    fn limits_and_directions_of_axes() {
        let mut v = view([0.0, 90.0]);
        close(v.normalize([0.0, 5.0, 10.0]), [-1.0, 0.0, 1.0]);
        v.reverse[1] = true;
        v.log[0] = true;
        v.limits[0] = [1.0, 100.0];
        close(v.normalize([10.0, 0.0, 0.0]), [0.0, 1.0, -1.0]);
        let p = v.project(v.normalize([20.0, 3.0, 0.0]));
        let [x, y] = v.data_at([p[0], p[1]]).unwrap();
        close([x, y, 0.0], [20.0, 3.0, 0.0]);
    }
}
