// SPDX-License-Identifier: MPL-2.0
use kreide_engine::{LineStyle, Mark, Mesh, Path, Placed, Placement, Space};
use kreide_plot::{Renderer, View};
use std::sync::Arc;

fn renderer() -> Renderer {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
    Renderer::new(&device, &queue)
}
fn space() -> Space {
    Space {
        view: [0.0, 90.0],
        limits: [[0.0, 1.0]; 3],
        ticks: Default::default(),
        log: [false; 3],
        reverse: [false; 3],
        grid: [false; 3],
        z_label: Default::default(),
        aspect: None,
        meshes: vec![],
        paths: vec![],
        texts: vec![],
        light: None,
        color_bar: None,
    }
}
/// A horizontal square at height z.
fn square(z: f64, size: f64, color: [u8; 4]) -> Placed {
    let mesh = Arc::new(Mesh {
        points: vec![[0.0, 0.0, z], [size, 0.0, z], [size, size, z], [0.0, size, z]],
        triangles: vec![[0, 1, 2], [0, 2, 3]],
        colors: vec![color; 4],
        flat: true,
        edges: vec![],
        edge_colors: vec![],
        edge_width: 1.0,
    });
    Placed { name: String::new(), mesh, place: Placement::default() }
}
/// The pixel at x and y as parts of the picture, from the lower left corner.
fn pixel(r: &Renderer, s: &Arc<Space>, angles: [f64; 2], x: f64, y: f64) -> [u8; 4] {
    let mut c = r.canvas([100, 100]);
    r.draw(&mut c, s, &View::fit(s, s.limits, angles, [100.0; 2]), 1.0);
    let k = 4 * ((x * 100.0) as usize + 100 * ((1.0 - y) * 100.0) as usize);
    r.read(&c)[k..k + 4].try_into().unwrap()
}

#[test]
fn depth_transparency_clipping_and_marks() {
    let r = renderer();
    let mut s = space();
    s.meshes = vec![square(0.8, 0.5, [255, 0, 0, 255]), square(0.2, 1.0, [0, 0, 255, 255])];
    let both = Arc::new(s.clone());
    assert_eq!(pixel(&r, &both, [0.0, 90.0], 0.25, 0.25), [255, 0, 0, 255], "the high square is in front");
    assert_eq!(pixel(&r, &both, [0.0, 90.0], 0.75, 0.75), [0, 0, 255, 255]);
    assert_eq!(pixel(&r, &both, [0.0, -90.0], 0.25, 0.75), [0, 0, 255, 255], "from below, the low one is");

    s.meshes = vec![square(0.8, 1.0, [255, 0, 0, 128]), square(0.2, 1.0, [0, 0, 255, 255])];
    let c = pixel(&r, &Arc::new(s.clone()), [0.0, 90.0], 0.5, 0.5);
    assert!((126..=130).contains(&c[0]) && (125..=129).contains(&c[2]) && c[3] == 255, "{c:?}");

    // The same mesh in the same picture, moved to the upper right quarter and then back.
    let mut m = square(0.5, 0.5, [255, 0, 0, 255]);
    let mut c = r.canvas([100, 100]);
    for (shift, inside) in [(0.0, false), (0.5, true), (0.0, false)] {
        let mut place = std::array::from_fn(|k| f64::from(u8::from(k % 5 == 0)));
        (place[12], place[13]) = (shift, shift);
        m.place = Placement::new(place);
        s.meshes = vec![m.clone()];
        let s = Arc::new(s.clone());
        r.draw(&mut c, &s, &View::fit(&s, s.limits, [0.0, 90.0], [100.0; 2]), 1.0);
        assert_eq!(r.read(&c)[4 * (75 + 100 * 25) + 3] == 255, inside);
    }

    s.meshes = vec![square(1.5, 1.0, [255, 0, 0, 255])];
    assert_eq!(pixel(&r, &Arc::new(s.clone()), [0.0, 90.0], 0.5, 0.5), [0; 4], "outside of the limits");

    s.meshes.clear();
    s.paths = vec![Path {
        name: String::new(),
        points: vec![[0.0, 0.5, 0.5], [1.0, 0.5, 0.5]],
        colors: vec![[0, 128, 0, 255]],
        pairs: false,
        style: LineStyle::Solid,
        width: 4.0,
        mark: Some(Mark { kind: 's', sizes: vec![20.0], filled: true }),
    }];
    let s = Arc::new(s);
    assert_eq!(pixel(&r, &s, [0.0, 90.0], 0.5, 0.5), [0, 128, 0, 255], "line");
    assert_eq!(pixel(&r, &s, [0.0, 90.0], 0.5, 0.55), [0; 4], "next to the line");
    assert_eq!(pixel(&r, &s, [0.0, 90.0], 0.05, 0.55), [0, 128, 0, 255], "mark");
}
