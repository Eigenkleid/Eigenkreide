// SPDX-License-Identifier: MPL-2.0
//! Texts of figures with the 'tex' and 'latex' markup.

use eframe::egui::{
    Align, Align2, Color32, ColorImage, Context, Galley, Id, Painter, Pos2, Rect, Shape, Stroke, StrokeKind,
    TextureHandle, TextureId, TextureOptions, Vec2, emath::Rot2, epaint, pos2, text::LayoutJob, vec2,
};
use kreide_engine::{Label, LineStyle, Markup};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

pub const UPRIGHT: f32 = -std::f32::consts::FRAC_PI_2;
/// Free space around a formula in points.
const ROOM: f32 = 1.0;
/// Formulas that stay in the memory.
const MAX_FORMULAS: usize = 500;

/// A formula as a picture for the window, and as an SVG document for files.
pub struct Formula {
    texture: TextureHandle,
    size: Vec2,
    svg: String,
}

type Key = (String, u32, u32, Color32);
type Formulas = Arc<Mutex<HashMap<Key, Option<Arc<Formula>>>>>;

fn formulas(ctx: &Context) -> Formulas {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Formulas>(Id::unique("formulas")).clone())
}

/// The SVG document and the size of the formula with this texture.
pub fn vector(ctx: &Context, id: TextureId) -> Option<(String, Vec2)> {
    let all = formulas(ctx);
    let all = all.lock().unwrap();
    all.values().flatten().find(|f| f.texture.id() == id).map(|f| (f.svg.clone(), f.size))
}

fn formula(ctx: &Context, latex: &str, size: f32, color: Color32) -> Option<Arc<Formula>> {
    let density = ctx.pixels_per_point();
    let key = (latex.to_owned(), size.to_bits(), density.to_bits(), color);
    let all = formulas(ctx);
    if let Some(f) = all.lock().unwrap().get(&key) {
        return f.clone();
    }
    let made = make(ctx, latex, size, density, color).map(Arc::new);
    let mut all = all.lock().unwrap();
    if all.len() >= MAX_FORMULAS {
        all.clear();
    }
    all.insert(key, made.clone());
    made
}

fn make(ctx: &Context, latex: &str, size: f32, density: f32, color: Color32) -> Option<Formula> {
    let part = |c: u8| f32::from(c) / 255.0;
    let color = ratex_types::Color { r: part(color.r()), g: part(color.g()), b: part(color.b()), a: 1.0 };
    let nodes = ratex_parser::parser::parse(latex).ok()?;
    let options = ratex_layout::LayoutOptions { color, ..Default::default() };
    let list = ratex_layout::to_display_list(&ratex_layout::layout(&nodes, &options));
    let options = ratex_render::RenderOptions {
        font_size: size,
        padding: ROOM,
        background_color: ratex_types::Color { r: 1.0, g: 1.0, b: 1.0, a: 0.0 },
        device_pixel_ratio: density,
        ..Default::default()
    };
    let png = ratex_render::render_to_png(&list, &options).ok()?;
    let image = image::load_from_memory(&png).ok()?.to_rgba8();
    let pixels = [image.width() as usize, image.height() as usize];
    let image = ColorImage::from_rgba_unmultiplied(pixels, &image);
    let options = ratex_svg::SvgOptions {
        font_size: size.into(),
        padding: ROOM.into(),
        stroke_width: f64::from(size) * 0.04,
        embed_glyphs: true,
        ..Default::default()
    };
    Some(Formula {
        texture: ctx.load_texture("formula", image, TextureOptions::LINEAR),
        size: vec2(pixels[0] as f32, pixels[1] as f32) / density,
        svg: ratex_svg::render_to_svg_with_color_syntax(&list, &options, ratex_svg::SvgColorSyntax::Rgb),
    })
}

/// Text with formulas between dollar signs, as one formula.
fn mathematics(s: &str) -> String {
    let mut out = String::new();
    for (k, part) in s.replace("$$", "$").split('$').enumerate().filter(|(_, p)| !p.is_empty()) {
        if k % 2 == 1 {
            out += part;
        } else {
            out += &format!("\\text{{{part}}}");
        }
    }
    out
}

/// A text that is ready to paint.
pub enum Laid {
    Text(Arc<Galley>),
    Formulas(Vec<Arc<Formula>>, Vec2),
}

pub fn lay(painter: &Painter, l: &Label, size: f32, color: Color32) -> Laid {
    if l.markup == Markup::Latex {
        let lines = l.text.lines().map(|s| formula(painter.ctx(), &mathematics(s), size, color));
        if let Some(f) = lines.collect::<Option<Vec<_>>>() {
            let width = f.iter().map(|f| f.size.x).fold(0.0, f32::max);
            let height = f.iter().map(|f| f.size.y).sum();
            return Laid::Formulas(f, vec2(width, height));
        }
    }
    let job = if l.markup == Markup::Tex { tex(&l.text, size, color) } else { plain(&l.text, size, color) };
    Laid::Text(painter.layout_job(job))
}

impl Laid {
    pub fn size(&self) -> Vec2 {
        match self {
            Laid::Text(g) => g.size(),
            Laid::Formulas(_, size) => *size,
        }
    }
    /// Paints the text with the anchor of its rectangle at a point, and turns it around this point.
    pub fn paint(&self, painter: &Painter, at: Pos2, anchor: Align2, angle: f32) {
        let r = anchor.anchor_size(at, self.size());
        let turn = Rot2::from_angle(angle);
        match self {
            Laid::Text(g) => {
                let start = at + turn * (r.min - at);
                painter.add(epaint::TextShape::new(start, g.clone(), Color32::BLACK).with_angle(angle));
            }
            Laid::Formulas(all, _) => {
                let mut top = r.top();
                for f in all {
                    let place = Rect::from_min_size(pos2(r.center().x - f.size.x / 2.0, top), f.size);
                    top += f.size.y;
                    let mut m = epaint::Mesh::with_texture(f.texture.id());
                    m.add_rect_with_uv(place, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                    m.rotate(turn, at);
                    painter.add(Shape::mesh(m));
                }
            }
        }
    }
}

/// Paints a text and gives its size.
pub fn paint(painter: &Painter, at: Pos2, anchor: Align2, l: &Label, size: f32, color: Color32) -> Vec2 {
    if l.text.is_empty() {
        return Vec2::ZERO;
    }
    let laid = lay(painter, l, size, color);
    laid.paint(painter, at, anchor, 0.0);
    laid.size()
}

/// A line of a legend.
pub struct Entry {
    pub name: Label,
    pub color: Color32,
    pub style: LineStyle,
    pub mark: bool,
}

/// A box in the upper right corner.
pub fn legend(painter: &Painter, rect: Rect, entries: &[Entry]) {
    const SAMPLE: f32 = 22.0;
    let ink = Color32::from_gray(38);
    let rows: Vec<Laid> = entries.iter().map(|e| lay(painter, &e.name, 12.0, ink)).collect();
    if rows.is_empty() {
        return;
    }
    let height = |r: &Laid| r.size().y.max(14.0) + 2.0;
    let width = rows.iter().map(|r| r.size().x).fold(0.0, f32::max) + SAMPLE + 16.0;
    let size = vec2(width, rows.iter().map(height).sum::<f32>() + 6.0);
    let b = Rect::from_min_size(pos2(rect.right() - width - 6.0, rect.top() + 6.0), size);
    painter.rect(b, 2.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(215)), StrokeKind::Inside);
    let mut y = b.top() + 3.0;
    for (row, e) in rows.iter().zip(entries) {
        let middle = y + height(row) / 2.0;
        let line = [pos2(b.left() + 5.0, middle), pos2(b.left() + 5.0 + SAMPLE, middle)];
        let stroke = Stroke::new(2.0, e.color);
        match e.style {
            LineStyle::None => {}
            LineStyle::Solid => drop(painter.line_segment(line, stroke)),
            LineStyle::Dotted => drop(painter.add(Shape::dashed_line(&line, stroke, 2.0, 3.0))),
            _ => drop(painter.add(Shape::dashed_line(&line, stroke, 5.0, 3.5))),
        }
        if e.mark {
            painter.circle_filled(pos2(b.left() + 5.0 + SAMPLE / 2.0, middle), 3.0, e.color);
        }
        row.paint(painter, pos2(b.left() + SAMPLE + 10.0, middle), Align2::LEFT_CENTER, 0.0);
        y += height(row);
    }
}

fn plain(s: &str, size: f32, color: Color32) -> LayoutJob {
    let mut job = LayoutJob::simple(s.to_owned(), crate::settings::figure_font(size), color, f32::INFINITY);
    job.halign = Align::LEFT;
    job
}

const SIGNS: &str = "alpha α beta β gamma γ delta δ epsilon ϵ zeta ζ eta η theta θ vartheta ϑ iota ι kappa κ \
    lambda λ mu μ nu ν xi ξ pi π rho ρ sigma σ varsigma ς tau τ upsilon υ phi φ chi χ psi ψ omega ω Gamma Γ Delta Δ \
    Theta Θ Lambda Λ Xi Ξ Pi Π Sigma Σ Upsilon Υ Phi Φ Psi Ψ Omega Ω infty ∞ pm ± times × div ÷ cdot · bullet • \
    leq ≤ geq ≥ neq ≠ approx ≈ equiv ≡ sim ∼ propto ∝ partial ∂ nabla ∇ int ∫ sum ∑ prod ∏ surd √ in ∈ forall ∀ \
    exists ∃ cap ∩ cup ∪ subset ⊂ rightarrow → leftarrow ← uparrow ↑ downarrow ↓ leftrightarrow ↔ circ ° ldots … \
    Re ℜ Im ℑ aleph ℵ perp ⊥ langle ⟨ rangle ⟩";
const COLORS: [(&str, Color32); 9] = [
    ("red", Color32::RED),
    ("green", Color32::GREEN),
    ("blue", Color32::BLUE),
    ("cyan", Color32::CYAN),
    ("magenta", Color32::MAGENTA),
    ("yellow", Color32::YELLOW),
    ("black", Color32::BLACK),
    ("white", Color32::WHITE),
    ("gray", Color32::GRAY),
];

#[derive(Clone, Copy)]
struct Look {
    size: f32,
    color: Color32,
    align: Align,
    italics: bool,
}

/// The 'tex' markup: signs, raised and lowered text, \it, \rm and \color.
fn tex(s: &str, size: f32, color: Color32) -> LayoutJob {
    let mut job = plain("", size, color);
    job.sections.clear();
    let signs: Vec<&str> = SIGNS.split_whitespace().collect();
    let mut looks = vec![Look { size, color, align: Align::BOTTOM, italics: false }];
    // The look after a single raised or lowered character.
    let mut once = None;
    let mut run = String::new();
    let mut c = s.chars().peekable();
    let flush = |job: &mut LayoutJob, run: &mut String, l: Look| {
        if !run.is_empty() {
            let font_id = crate::settings::figure_font(l.size);
            let format = epaint::text::TextFormat {
                font_id,
                color: l.color,
                valign: l.align,
                italics: l.italics,
                ..Default::default()
            };
            job.append(run, 0.0, format);
            run.clear();
        }
    };
    while let Some(x) = c.next() {
        let look = *looks.last().unwrap();
        let mut sign = None;
        match x {
            '\\' => {
                let mut w = String::new();
                while let Some(l) = c.next_if(char::is_ascii_alphabetic) {
                    w.push(l);
                }
                if let Some(p) = signs.chunks(2).find(|p| p[0] == w) {
                    sign = p[1].chars().next();
                } else {
                    let mut group =
                        || c.next_if_eq(&'{').map(|_| c.by_ref().take_while(|l| *l != '}').collect::<String>());
                    let new = match w.as_str() {
                        "" => {
                            sign = c.next();
                            None
                        }
                        "it" | "sl" => Some(Look { italics: true, ..look }),
                        "rm" | "bf" => Some(Look { italics: false, ..look }),
                        "fontname" | "fontsize" => {
                            group();
                            None
                        }
                        "color" => {
                            let name = group().unwrap_or_default();
                            COLORS.iter().find(|(n, _)| *n == name).map(|(_, color)| Look { color: *color, ..look })
                        }
                        _ => {
                            run += &format!("\\{w}");
                            None
                        }
                    };
                    if let Some(l) = new {
                        flush(&mut job, &mut run, look);
                        *looks.last_mut().unwrap() = l;
                        c.next_if_eq(&' ');
                    }
                }
            }
            '^' | '_' => {
                flush(&mut job, &mut run, look);
                let align = if x == '^' { Align::TOP } else { Align::BOTTOM };
                looks.push(Look { size: look.size * 0.7, align, ..look });
                if c.next_if_eq(&'{').is_none() {
                    once = Some(looks.len());
                }
                continue;
            }
            '{' => looks.push(look),
            '}' if looks.len() > 1 => {
                flush(&mut job, &mut run, look);
                looks.pop();
            }
            _ => sign = Some(x),
        }
        run.extend(sign);
        if once == Some(looks.len()) {
            once = None;
            flush(&mut job, &mut run, look);
            looks.pop();
        }
    }
    flush(&mut job, &mut run, *looks.last().unwrap());
    if job.sections.is_empty() {
        return plain("", size, color);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tex_markup() {
        let parts = |s: &str| {
            let j = tex(s, 10.0, Color32::BLACK);
            let part = |s: &epaint::text::LayoutSection| {
                (j.text[s.byte_range.start.0..s.byte_range.end.0].to_owned(), s.format.font_id.size)
            };
            j.sections.iter().map(part).collect::<Vec<_>>()
        };
        let text = |s: &str| (s.to_owned(), 10.0);
        let small = |s: &str| (s.to_owned(), 7.0);
        assert_eq!(parts("\\alpha^2 + x_{10}"), [text("α"), small("2"), text(" + x"), small("10")]);
        assert_eq!(parts("e^{-t/\\tau} s"), [text("e"), small("-t/τ"), text(" s")]);
        assert_eq!(parts("x_\\beta y"), [text("x"), small("β"), text(" y")]);
        assert_eq!(parts("\\color{red}a\\it b")[0], text("a"));
        assert_eq!(parts("50\\% \\unknown"), [text("50% \\unknown")]);
    }
    #[test]
    fn latex_with_text() {
        assert_eq!(mathematics("Decay $e^{-t}$ in s"), "\\text{Decay }e^{-t}\\text{ in s}");
        assert_eq!(mathematics("$$x$$"), "x");
    }
}
