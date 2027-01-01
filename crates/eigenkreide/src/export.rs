// SPDX-License-Identifier: MPL-2.0
//! Figures as files. The figure is drawn again for the file, so that the window does not matter.

use crate::{
    label,
    plot::{self, View},
    space::Gpu,
};
use base64::Engine as _;
use eframe::{
    egui::{
        self, Color32, Context, FontDefinitions, FontFamily, Pos2, Rect, Shape, StrokeKind, TextureId,
        epaint::{ClippedShape, ColorMode, TextShape, WHITE_UV},
        pos2, vec2,
    },
    egui_wgpu::{RenderState, Renderer, RendererOptions, ScreenDescriptor, wgpu},
};
use kreide_engine::Export;
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    io::Cursor,
    sync::Arc,
};
use ttf_parser::{Face, OutlineBuilder};

/// Free space around the content of a file that is cropped.
const MARGIN: f32 = 6.0;
/// The first frames measure the texts of the axes.
const FRAMES: usize = 4;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The resolution of 3-D axes in files with lines.
const LEAST_PICTURE_DENSITY: f32 = 300.0 / 96.0;

pub fn export(state: &RenderState, e: &Export) -> Result<(), String> {
    let kind = e.path.extension().and_then(|x| x.to_str()).unwrap_or_default().to_lowercase();
    let vector = match kind.as_str() {
        "svg" | "pdf" => true,
        "png" | "jpg" | "jpeg" => false,
        _ => return Err(format!("the format '{kind}' is not available; use png, jpg, svg or pdf")),
    };
    if e.dots_per_inch.is_nan() || e.dots_per_inch <= 0.0 {
        return Err("the resolution is not valid".into());
    }
    let density = e.dots_per_inch / 96.0;
    let density = if vector { density.max(LEAST_PICTURE_DENSITY) } else { density };
    let most = state.device.limits().max_texture_dimension_2d;
    let pixels = e.figure.size.map(|s| s * density);
    if pixels.iter().any(|p| *p > most as f32) {
        return Err(format!("the picture is larger than {most} pixels; use a lower resolution"));
    }

    // The textures of this picture need a renderer of their own.
    let renderer = Renderer::new(&state.device, FORMAT, RendererOptions::default());
    let state =
        RenderState { renderer: Arc::new(egui::mutex::RwLock::new(renderer)), target_format: FORMAT, ..state.clone() };
    let gpu = Gpu::new(state.clone());
    let ctx = Context::default();
    ctx.set_fonts(crate::settings::fonts());
    let whole = Rect::from_min_size(Pos2::ZERO, e.figure.size.into());
    let mut views: HashMap<usize, View> = HashMap::new();
    let mut shapes = vec![];
    for frame in 0..FRAMES {
        let mut input = egui::RawInput {
            screen_rect: Some(whole),
            time: Some(frame as f64 / 60.0),
            max_texture_side: Some(most as usize),
            ..Default::default()
        };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(density);
        let mut out = ctx.run_ui(input, |ui| plot::figure(ui, &e.figure, &mut views, Some(&gpu)));
        let mut r = state.renderer.write();
        for (id, all) in std::mem::take(&mut out.textures_delta.set) {
            all.iter().for_each(|d| r.update_texture(&state.device, &state.queue, id, d));
        }
        out.textures_delta.clear();
        shapes = std::mem::take(&mut out.shapes);
    }
    let area = if e.crop { content(&shapes, whole) } else { whole };
    let data = if vector {
        let svg = Svg { ctx: &ctx, views: &views, gpu: &gpu, area }.document(&shapes)?;
        if kind == "svg" { svg.into_bytes() } else { pdf(&svg)? }
    } else {
        picture(&state, &ctx, shapes, whole, area, density, kind == "png")?
    };
    std::fs::write(&e.path, data).map_err(|x| format!("{}: {x}", e.path.display()))
}

/// The part of the figure that is not empty.
fn content(shapes: &[ClippedShape], whole: Rect) -> Rect {
    let background = |s: &Shape| matches!(s, Shape::Rect(r) if r.rect.contains_rect(whole.shrink(1.0)));
    let used = shapes.iter().filter(|s| !background(&s.shape));
    let used = used.map(|s| s.shape.visual_bounding_rect().intersect(s.clip_rect)).filter(|r| r.is_positive());
    let r = used.fold(Rect::NOTHING, |a, b| a.union(b)).expand(MARGIN).intersect(whole);
    if r.is_positive() { r } else { whole }
}

fn picture(
    state: &RenderState,
    ctx: &Context,
    shapes: Vec<ClippedShape>,
    whole: Rect,
    area: Rect,
    density: f32,
    png: bool,
) -> Result<Vec<u8>, String> {
    let size = [whole.width(), whole.height()].map(|s| (s * density).round().max(1.0) as u32);
    let jobs = ctx.tessellate(shapes, density);
    let screen = ScreenDescriptor { size_in_pixels: size, pixels_per_point: density };
    let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };
    let texture = state.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("export"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let mut encoder = state.device.create_command_encoder(&Default::default());
    let mut r = state.renderer.write();
    let more = r.update_buffers(&state.device, &state.queue, &mut encoder, &jobs, &screen);
    {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("export"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        r.render(&mut pass.forget_lifetime(), &jobs, &screen);
    }
    state.queue.submit(more.into_iter().chain([encoder.finish()]));
    let data = kreide_plot::read(&state.device, &state.queue, &texture);
    let image = image::RgbaImage::from_raw(size[0], size[1], data).ok_or("the picture is not complete")?;
    let part = |x: f32, most: u32| ((x * density).round() as u32).min(most);
    let (x, y) = (part(area.left(), size[0] - 1), part(area.top(), size[1] - 1));
    let (w, h) = (part(area.right(), size[0]) - x, part(area.bottom(), size[1]) - y);
    let image = image::imageops::crop_imm(&image, x, y, w.max(1), h.max(1)).to_image();
    let image = image::DynamicImage::ImageRgba8(image).into_rgb8();
    let mut out = Cursor::new(Vec::new());
    let format = if png { image::ImageFormat::Png } else { image::ImageFormat::Jpeg };
    image.write_to(&mut out, format).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

fn pdf(svg: &str) -> Result<Vec<u8>, String> {
    let tree = svg2pdf::usvg::Tree::from_str(svg, &Default::default()).map_err(|e| e.to_string())?;
    svg2pdf::to_pdf(&tree, Default::default(), svg2pdf::PageOptions { dpi: 96.0 }).map_err(|e| e.to_string())
}

/// Writes the shapes of a frame as SVG. Characters become outlines, so that a file needs no fonts.
struct Svg<'a> {
    ctx: &'a Context,
    views: &'a HashMap<usize, View>,
    gpu: &'a Gpu,
    area: Rect,
}

impl Svg<'_> {
    fn document(&self, shapes: &[ClippedShape]) -> Result<String, String> {
        let fonts = crate::settings::fonts();
        let fonts = Fonts::new(&fonts);
        let a = self.area;
        let mut out = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{w}\" \
             height=\"{h}\" viewBox=\"{x} {y} {w} {h}\">\n",
            x = a.left(),
            y = a.top(),
            w = a.width(),
            h = a.height()
        );
        for (k, s) in shapes.iter().enumerate() {
            let mut body = String::new();
            self.shape(&mut body, &s.shape, &fonts)?;
            if body.is_empty() {
                continue;
            }
            let c = s.clip_rect.intersect(a);
            if !c.is_positive() {
                continue;
            }
            if c.contains_rect(s.shape.visual_bounding_rect()) {
                out += &body;
            } else {
                let (x, y, w, h) = (c.left(), c.top(), c.width(), c.height());
                let _ = writeln!(
                    out,
                    "<clipPath id=\"c{k}\"><rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\"/></clipPath>\n\
                     <g clip-path=\"url(#c{k})\">{body}</g>"
                );
            }
        }
        Ok(out + "</svg>\n")
    }

    fn shape(&self, out: &mut String, s: &Shape, fonts: &Fonts<'_>) -> Result<(), String> {
        let line = |s: &egui::Stroke| stroke(s.width, s.color);
        match s {
            Shape::Vec(all) => all.iter().try_for_each(|s| self.shape(out, s, fonts))?,
            Shape::Circle(c) => {
                let (x, y, r) = (c.center.x, c.center.y, c.radius);
                let _ = writeln!(out, "<circle cx=\"{x}\" cy=\"{y}\" r=\"{r}\"{}{}/>", fill(c.fill), line(&c.stroke));
            }
            Shape::LineSegment { points, stroke } => {
                polyline(out, points, false, &(fill(Color32::TRANSPARENT) + &line(stroke)))
            }
            Shape::Path(p) => {
                let color = match &p.stroke.color {
                    ColorMode::Solid(c) => *c,
                    ColorMode::UV(f) => f(Rect::from_points(&p.points), p.points.first().copied().unwrap_or_default()),
                };
                polyline(out, &p.points, p.closed, &(fill(p.fill) + &stroke(p.stroke.width, color)));
            }
            Shape::Rect(r) => {
                let half = r.stroke.width / 2.0;
                let b = match r.stroke_kind {
                    StrokeKind::Inside => r.rect.shrink(half),
                    StrokeKind::Middle => r.rect,
                    StrokeKind::Outside => r.rect.expand(half),
                };
                let (x, y, w, h) = (b.left(), b.top(), b.width(), b.height());
                let look = fill(r.fill) + &line(&r.stroke);
                let round = r.corner_radius.nw;
                let _ = writeln!(out, "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" rx=\"{round}\"{look}/>");
            }
            Shape::Text(t) => text(out, t, fonts),
            Shape::Mesh(m) if m.texture_id == TextureId::default() => {
                if let Some(rings) = border(m) {
                    let look = fill(m.vertices[0].color);
                    let _ = writeln!(out, "<path d=\"{}\" fill-rule=\"evenodd\"{look}/>", path(&rings));
                    return Ok(());
                }
                for t in m.indices.chunks(3) {
                    let corners: Vec<_> = t.iter().map(|k| m.vertices[*k as usize]).collect();
                    if corners.iter().all(|v| v.uv == WHITE_UV) {
                        let points: Vec<Pos2> = corners.iter().map(|v| v.pos).collect();
                        polyline(out, &points, true, &fill(corners[0].color));
                    }
                }
            }
            Shape::Mesh(m) => self.picture(out, m)?,
            Shape::Noop | Shape::Callback(_) | Shape::Clear(_) => {}
            other => return Err(format!("a shape cannot be written: {other:?}")),
        }
        Ok(())
    }

    /// A formula, or the picture of 3-D axes. The first three corners give its place.
    fn picture(&self, out: &mut String, m: &egui::Mesh) -> Result<(), String> {
        let find = |u: f32, v: f32| m.vertices.iter().find(|x| x.uv == pos2(u, v)).map(|x| x.pos);
        let (Some(o), Some(x), Some(y)) = (find(0.0, 0.0), find(1.0, 0.0), find(0.0, 1.0)) else {
            return Err("a picture has no corners".into());
        };
        let place = |w: f32, h: f32| {
            let (a, b) = ((x - o) / w, (y - o) / h);
            format!("transform=\"matrix({} {} {} {} {} {})\"", a.x, a.y, b.x, b.y, o.x, o.y)
        };
        if let Some((svg, size)) = label::vector(self.ctx, m.texture_id) {
            // The document gives its size in points, so its first tag is written again.
            let tag = svg.find("<svg").and_then(|k| svg[k..].split_once('>')).ok_or("a formula is not valid")?;
            let area = tag.0.split_once("viewBox=\"").and_then(|(_, r)| r.split_once('"')).ok_or("no viewBox")?.0;
            let (w, h) = (size.x, size.y);
            let place = place(w, h);
            let _ = writeln!(out, "<g {place}><svg width=\"{w}\" height=\"{h}\" viewBox=\"{area}\">{}</g>", tag.1);
            return Ok(());
        }
        let canvas = self.views.values().find_map(|v| v.picture(m.texture_id)).ok_or("a picture is missing")?;
        let [w, h] = canvas.size();
        let mut data = self.gpu.read(canvas);
        for p in data.chunks_mut(4).filter(|p| p[3] > 0) {
            let alpha = u32::from(p[3]);
            p[..3].iter_mut().for_each(|c| *c = (u32::from(*c) * 255 / alpha).min(255) as u8);
        }
        let image = image::RgbaImage::from_raw(w, h, data).ok_or("a picture is not complete")?;
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        let data = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
        let place = place(w as f32, h as f32);
        let _ =
            writeln!(out, "<image width=\"{w}\" height=\"{h}\" {place} xlink:href=\"data:image/png;base64,{data}\"/>");
        Ok(())
    }
}

fn paint(name: &str, c: Color32) -> String {
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    let opacity = if a < 255 { format!(" {name}-opacity=\"{:.3}\"", f32::from(a) / 255.0) } else { String::new() };
    format!(" {name}=\"#{r:02x}{g:02x}{b:02x}\"{opacity}")
}
/// The border of a mesh with one color: viewers show thin lines between separate triangles.
fn border(m: &egui::Mesh) -> Option<Vec<Vec<Pos2>>> {
    let first = m.vertices.first()?;
    if !m.vertices.iter().all(|v| v.uv == WHITE_UV && v.color == first.color) {
        return None;
    }
    let mut sides: BTreeMap<(u32, u32), usize> = BTreeMap::new();
    for t in m.indices.chunks(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            *sides.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut near: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (a, b) in sides.into_iter().filter(|s| s.1 == 1).map(|s| s.0) {
        near.entry(a).or_default().push(b);
        near.entry(b).or_default().push(a);
    }
    if near.values().any(|n| n.len() != 2) {
        return None;
    }
    let mut rings = Vec::new();
    while let Some((start, _)) = near.first_key_value() {
        let (mut ring, mut at) = (Vec::new(), *start);
        while let Some(next) = near.remove(&at) {
            ring.push(m.vertices[at as usize].pos);
            at = *next.iter().find(|n| near.contains_key(n)).unwrap_or(&at);
        }
        rings.push(ring);
    }
    Some(rings)
}
fn path(rings: &[Vec<Pos2>]) -> String {
    let point = |p: &Pos2| format!("{:.2} {:.2}", p.x, p.y);
    let ring = |r: &Vec<Pos2>| format!("M{}Z", r.iter().map(point).collect::<Vec<_>>().join("L"));
    rings.iter().map(ring).collect()
}
fn fill(c: Color32) -> String {
    if c.a() == 0 { " fill=\"none\"".into() } else { paint("fill", c) }
}
fn stroke(width: f32, c: Color32) -> String {
    if c.a() == 0 || width <= 0.0 {
        return String::new();
    }
    format!("{} stroke-width=\"{width}\" stroke-linejoin=\"round\"", paint("stroke", c))
}
fn polyline(out: &mut String, points: &[Pos2], closed: bool, look: &str) {
    let name = if closed { "polygon" } else { "polyline" };
    let _ = write!(out, "<{name} points=\"");
    for p in points {
        let _ = write!(out, "{:.2},{:.2} ", p.x, p.y);
    }
    let _ = writeln!(out, "\"{look}/>");
}

struct Fonts<'a>(HashMap<FontFamily, Vec<Face<'a>>>);

impl<'a> Fonts<'a> {
    fn new(all: &'a FontDefinitions) -> Self {
        let face = |n: &String| Face::parse(all.font_data.get(n)?.font.as_ref().as_ref(), 0).ok();
        Self(all.families.iter().map(|(f, names)| (f.clone(), names.iter().filter_map(face).collect())).collect())
    }
}

struct Outline {
    path: String,
    at: Pos2,
    scale: f32,
    slant: f32,
}
impl Outline {
    fn add(&mut self, command: &str, points: &[(f32, f32)]) {
        self.path += command;
        for (x, y) in points {
            let p = self.at + vec2(x + self.slant * y, -y) * self.scale;
            let _ = write!(self.path, "{:.3} {:.3} ", p.x, p.y);
        }
    }
}
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.add("M", &[(x, y)]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.add("L", &[(x, y)]);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.add("Q", &[(x1, y1), (x, y)]);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.add("C", &[(x1, y1), (x2, y2), (x, y)]);
    }
    fn close(&mut self) {
        self.path += "Z";
    }
}

fn text(out: &mut String, t: &TextShape, fonts: &Fonts<'_>) {
    let turn = t.angle.to_degrees();
    let _ = write!(out, "<g transform=\"translate({} {}) rotate({turn})\">", t.pos.x, t.pos.y);
    // The sections and the glyphs have the same order, and line ends have no glyph.
    let job = &t.galley.job;
    let mut characters = job.text.char_indices().filter(|(_, c)| *c != '\n');
    for row in &t.galley.rows {
        for g in &row.row.glyphs {
            let Some((at, _)) = characters.next() else { break };
            let section = job.sections.iter().find(|s| (s.byte_range.start.0..s.byte_range.end.0).contains(&at));
            let Some(format) = section.map(|s| &s.format) else { continue };
            let faces = fonts.0.get(&format.font_id.family).map_or(&[][..], |f| f);
            let Some((face, id)) = faces.iter().find_map(|f| Some((f, f.glyph_index(g.chr)?))) else { continue };
            let advance = face.glyph_hor_advance(id).filter(|a| *a > 0).map(f32::from);
            // The layout can change the size of a font, and the width of the glyph shows this.
            let scale = advance.map_or(0.0, |a| g.advance_width / a);
            let at = row.pos + g.pos.to_vec2();
            let mut o = Outline { path: String::new(), at, scale, slant: if format.italics { 0.2 } else { 0.0 } };
            face.outline_glyph(id, &mut o);
            if !o.path.is_empty() {
                let color = t.override_text_color.unwrap_or(format.color);
                let color = if color == Color32::PLACEHOLDER { t.fallback_color } else { color };
                let _ = write!(out, "<path d=\"{}\"{}/>", o.path, fill(color));
            }
        }
    }
    *out += "</g>\n";
}
