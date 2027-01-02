// SPDX-License-Identifier: MPL-2.0
//! Draws the content of 3-D axes into a texture. Grid, ticks and texts are the work of the caller.

mod view;

pub use view::View;

use bytemuck::{Pod, Zeroable, bytes_of, cast_slice};
use kreide_engine::{LineStyle, Path, Placed, Space};
use std::{mem::size_of, sync::Arc};
use wgpu::{util::DeviceExt, vertex_attr_array};

pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    matrix: [[f32; 4]; 4],
    half: [f32; 4],
    light: [f32; 4],
    toward: [f32; 4],
    size: [f32; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    at: [f32; 3],
    color: [u8; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Segment {
    a: [f32; 3],
    b: [f32; 3],
    colors: [[u8; 4]; 2],
    along: [f32; 2],
    width: f32,
    dash: f32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Dot {
    at: [f32; 3],
    color: [u8; 4],
    size: f32,
    shape: u32,
}

/// Pipelines for one device.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    /// Flat and smooth; the second pair is for transparent faces.
    faces: [wgpu::RenderPipeline; 4],
    lines: wgpu::RenderPipeline,
    points: wgpu::RenderPipeline,
}

type Buffers = Vec<(wgpu::Buffer, u32)>;

struct Uploaded {
    placed: Placed,
    vertices: Option<wgpu::Buffer>,
    triangles: Buffers,
    edges: Buffers,
    transparent: bool,
}

/// One picture and the data on the GPU for it.
pub struct Canvas {
    texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    colors: wgpu::TextureView,
    depth: wgpu::TextureView,
    size: [u32; 2],
    globals: wgpu::Buffer,
    group: wgpu::BindGroup,
    meshes: Vec<Uploaded>,
    lines: Buffers,
    points: Buffers,
    space: Option<Arc<Space>>,
    drawn: Option<(View, f32)>,
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("kreide-plot"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("kreide-plot"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let make = |vertex: &str, fragment: &str, buffer: wgpu::VertexBufferLayout<'_>, strip: bool, write: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(fragment),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vertex),
                    buffers: &[Some(buffer)],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: if strip {
                        wgpu::PrimitiveTopology::TriangleStrip
                    } else {
                        wgpu::PrimitiveTopology::TriangleList
                    },
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState { count: SAMPLES, ..Default::default() },
                multiview_mask: None,
                cache: None,
            })
        };
        let vertex = wgpu::VertexBufferLayout {
            array_stride: size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vertex_attr_array![0 => Float32x3, 1 => Unorm8x4],
        };
        let segment = wgpu::VertexBufferLayout {
            array_stride: size_of::<Segment>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4, 3 => Unorm8x4,
                4 => Float32x2, 5 => Float32, 6 => Float32],
        };
        let dot = wgpu::VertexBufferLayout {
            array_stride: size_of::<Dot>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Float32, 3 => Uint32],
        };
        let face = |fragment, write| make("face_vertex", fragment, vertex.clone(), false, write);
        Self {
            faces: [
                face("face_flat", true),
                face("face_smooth", true),
                face("face_flat", false),
                face("face_smooth", false),
            ],
            lines: make("line_vertex", "line_fragment", segment, true, true),
            points: make("point_vertex", "point_fragment", dot, true, true),
            device: device.clone(),
            queue: queue.clone(),
            layout,
        }
    }

    pub fn canvas(&self, size: [u32; 2]) -> Canvas {
        let most = self.device.limits().max_texture_dimension_2d;
        let size = size.map(|s| s.clamp(1, most));
        let texture = |format, samples, usage| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("kreide-plot"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: usage | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
        };
        let none = wgpu::TextureUsages::empty();
        let result = texture(FORMAT, 1, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
        let globals = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("kreide-plot"),
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("kreide-plot"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
        });
        Canvas {
            view: result.create_view(&Default::default()),
            texture: result,
            colors: texture(FORMAT, SAMPLES, none).create_view(&Default::default()),
            depth: texture(DEPTH, SAMPLES, none).create_view(&Default::default()),
            size,
            globals,
            group,
            meshes: vec![],
            lines: vec![],
            points: vec![],
            space: None,
            drawn: None,
        }
    }

    fn buffers<T: Pod>(&self, data: &[T], usage: wgpu::BufferUsages) -> Buffers {
        // Whole triangles stay together, because each T is one triangle, line or point.
        let most = (self.device.limits().max_buffer_size.min(1 << 28) as usize / size_of::<T>()).max(1);
        let make = |c: &[T]| {
            let label = Some("kreide-plot");
            self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label, contents: cast_slice(c), usage })
        };
        data.chunks(most).map(|c| (make(c), c.len() as u32)).collect()
    }

    /// `known` can have the triangles of the same mesh in a different place.
    fn upload(&self, placed: &Placed, view: &View, known: Option<Uploaded>) -> Uploaded {
        let mesh = &placed.mesh;
        let at = |k: usize| view.normalize(placed.place.apply(mesh.points[k])).map(|x| x as f32);
        let vertex = |(k, color): (usize, &[u8; 4])| Vertex { at: at(k), color: *color };
        let vertices: Vec<Vertex> = mesh.colors.iter().enumerate().map(vertex).collect();
        let edges: Vec<Segment> = mesh
            .edges
            .iter()
            .map(|[a, b]| (*a as usize, *b as usize))
            .map(|(a, b)| Segment {
                a: at(a),
                b: at(b),
                // Without interpolation, an edge has the color of its first point.
                colors: [mesh.edge_colors[a], mesh.edge_colors[if mesh.flat { a } else { b }]],
                along: [0.0; 2],
                width: mesh.edge_width,
                dash: 0.0,
            })
            .collect();
        // More vertices than one buffer can hold are not drawn.
        let vertices = self.buffers(&vertices, wgpu::BufferUsages::VERTEX);
        let vertices = if vertices.len() == 1 { vertices.into_iter().next().map(|v| v.0) } else { None };
        Uploaded {
            triangles: known
                .map(|u| u.triangles)
                .unwrap_or_else(|| self.buffers(&mesh.triangles, wgpu::BufferUsages::INDEX)),
            edges: self.buffers(&edges, wgpu::BufferUsages::VERTEX),
            transparent: mesh.colors.iter().any(|c| c[3] != 0 && c[3] != 255),
            placed: placed.clone(),
            vertices,
        }
    }

    /// Draws again only when something changed. `density` is the number of pixels for one point.
    pub fn draw(&self, canvas: &mut Canvas, space: &Arc<Space>, view: &View, density: f32) {
        let same_space = canvas.space.as_ref().is_some_and(|s| Arc::ptr_eq(s, space));
        if same_space && canvas.drawn == Some((*view, density)) {
            return;
        }
        let placed = |v: &View| (v.limits, v.log, v.reverse);
        let same_place = canvas.drawn.is_some_and(|(v, _)| placed(&v) == placed(view));
        if !same_space || !same_place {
            let mut old = std::mem::take(&mut canvas.meshes);
            for m in &space.meshes {
                let known = old.iter().position(|u| Arc::ptr_eq(&u.placed.mesh, &m.mesh)).map(|k| old.swap_remove(k));
                canvas.meshes.push(match known {
                    Some(u) if same_place && u.placed.place == m.place => u,
                    known => self.upload(m, view, known),
                });
            }
            let lines: Vec<Segment> = space.paths.iter().flat_map(|p| segments(p, view)).collect();
            let points: Vec<Dot> = space.paths.iter().flat_map(|p| dots(p, view)).collect();
            canvas.lines = self.buffers(&lines, wgpu::BufferUsages::VERTEX);
            canvas.points = self.buffers(&points, wgpu::BufferUsages::VERTEX);
            canvas.space = Some(space.clone());
        }
        canvas.drawn = Some((*view, density));

        let four = |v: [f64; 3], w: f64| [v[0] as f32, v[1] as f32, v[2] as f32, w as f32];
        let light = space.light.filter(|l| l.iter().any(|x| *x != 0.0));
        let globals = Globals {
            matrix: view.matrix(),
            half: four(view.half, 0.0),
            light: four(light.unwrap_or_default(), if light.is_some() { 1.0 } else { 0.0 }),
            toward: four(view.directions()[2], 0.0),
            size: [canvas.size[0] as f32, canvas.size[1] as f32, density, view.scale as f32],
        };
        self.queue.write_buffer(&canvas.globals, 0, bytes_of(&globals));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("kreide-plot"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &canvas.colors,
                    depth_slice: None,
                    resolve_target: Some(&canvas.view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &canvas.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &canvas.group, &[]);
            let faces = |pass: &mut wgpu::RenderPass<'_>, transparent: bool| {
                for m in canvas.meshes.iter().filter(|m| m.transparent == transparent) {
                    let Some(v) = &m.vertices else { continue };
                    pass.set_pipeline(&self.faces[usize::from(!m.placed.mesh.flat) + 2 * usize::from(transparent)]);
                    pass.set_vertex_buffer(0, v.slice(..));
                    for (b, n) in &m.triangles {
                        pass.set_index_buffer(b.slice(..), wgpu::IndexFormat::Uint32);
                        pass.draw_indexed(0..3 * n, 0, 0..1);
                    }
                }
            };
            let strips = |pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline, all: &Buffers| {
                pass.set_pipeline(pipeline);
                for (b, n) in all {
                    pass.set_vertex_buffer(0, b.slice(..));
                    pass.draw(0..4, 0..*n);
                }
            };
            faces(&mut pass, false);
            for m in &canvas.meshes {
                strips(&mut pass, &self.lines, &m.edges);
            }
            strips(&mut pass, &self.lines, &canvas.lines);
            strips(&mut pass, &self.points, &canvas.points);
            faces(&mut pass, true);
        }
        self.queue.submit([encoder.finish()]);
    }

    /// The pixels of the picture, four bytes each with multiplied alpha. Waits for the GPU.
    pub fn read(&self, canvas: &Canvas) -> Vec<u8> {
        read(&self.device, &self.queue, &canvas.texture)
    }
}

/// The pixels of a texture with four bytes each. Waits for the GPU.
pub fn read(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Vec<u8> {
    let [w, h] = [texture.width(), texture.height()];
    let row = (4 * w).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("kreide-plot"),
        size: u64::from(row) * u64::from(h),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("the picture must be readable"));
    device.poll(wgpu::PollType::wait_indefinitely()).expect("the GPU must finish");
    let data = buffer.slice(..).get_mapped_range().expect("the buffer is mapped");
    data.chunks(row as usize).flat_map(|r| &r[..4 * w as usize]).copied().collect()
}

impl Canvas {
    pub fn size(&self) -> [u32; 2] {
        self.size
    }
}

fn segments(p: &Path, view: &View) -> Vec<Segment> {
    if p.style == LineStyle::None {
        return vec![];
    }
    let color = |k: usize| p.colors[k.min(p.colors.len() - 1)];
    let dash = match p.style {
        LineStyle::Dashed => 1.0,
        LineStyle::Dotted => 2.0,
        LineStyle::DashDot => 3.0,
        _ => 0.0,
    };
    let mut from = 0.0;
    let step = if p.pairs { 2 } else { 1 };
    let mut out = Vec::with_capacity(p.points.len());
    for k in (1..p.points.len()).step_by(step) {
        let (a, b) = (view.normalize(p.points[k - 1]), view.normalize(p.points[k]));
        if !a.iter().chain(&b).all(|x| x.is_finite()) {
            continue;
        }
        let length = (0..3).map(|i| ((b[i] - a[i]) * view.half[i]).powi(2)).sum::<f64>().sqrt();
        let to = from + length;
        out.push(Segment {
            a: a.map(|x| x as f32),
            b: b.map(|x| x as f32),
            colors: [color(k - 1), color(k)],
            along: [from as f32, to as f32],
            width: p.width,
            dash,
        });
        from = if p.pairs { 0.0 } else { to };
    }
    out
}

fn dots(p: &Path, view: &View) -> Vec<Dot> {
    let Some(m) = &p.mark else { return vec![] };
    let shape = match m.kind {
        's' => 1,
        'd' => 2,
        '^' => 3,
        'v' => 4,
        '>' => 5,
        '<' => 6,
        '+' => 7,
        'x' => 8,
        '*' | 'p' | 'h' => 9,
        _ => 0,
    };
    let dot = m.kind == '.';
    let shape = shape | if m.filled || dot { 16 } else { 0 };
    let size = |k: usize| m.sizes[k.min(m.sizes.len() - 1)] / if dot { 3.0 } else { 1.0 };
    let color = |k: usize| p.colors[k.min(p.colors.len() - 1)];
    let points = p.points.iter().map(|q| view.normalize(*q)).enumerate();
    let points = points.filter(|(k, n)| n.iter().all(|x| x.is_finite()) && color(*k)[3] > 0);
    points.map(|(k, n)| Dot { at: n.map(|x| x as f32), color: color(k), size: size(k), shape }).collect()
}
