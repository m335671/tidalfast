//! Text blurred by a true Gaussian, for a glow under words or for words out
//! of focus, as a browser draws `text-shadow` and `filter: blur()`.
//!
//! An egui paint callback draws the letters from egui's font texture into a
//! texture of its own, blurs that with the passes of [`super::backdrop`], and
//! lays the result into the window. The result is kept, so text that only
//! moves, fades or changes size is not blurred again. A blur that changes runs
//! through a few kept ones, each two mixed. Without OpenGL 3 (or GLES 3) there
//! is none.

use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::Color32;
use egui::epaint::TextShape;

use super::backdrop::{ContextCache, Gpu, QUAD_VS, plan, program, shader_header};

/// The most blurred texts kept however many a frame draws.
const KEPT: usize = 160;

/// Position in points from the text's own, place in the font texture in texels, and colour.
type Vertex = [f32; 8];

const TEXT_VS: &str = r"
uniform float u_scale;
uniform vec2 u_min;
uniform vec2 u_size;
in vec4 a_place;
in vec4 a_color;
out vec2 v_texel;
out vec4 v_color;
void main() {
    vec2 at = (a_place.xy - u_min) * u_scale;
    at.y = u_size.y - at.y;
    gl_Position = vec4(at / u_size * 2.0 - 1.0, 0.0, 1.0);
    v_texel = a_place.zw;
    v_color = a_color;
}
";

const TEXT_FS: &str = r"
uniform sampler2D u_font;
in vec2 v_texel;
in vec4 v_color;
out vec4 o_color;
void main() {
    o_color = v_color * texture(u_font, v_texel / vec2(textureSize(u_font, 0)));
}
";

const LAY_FS: &str = r"
uniform sampler2D u_less;
uniform sampler2D u_more;
uniform float u_part;
uniform vec4 u_fit;
uniform vec4 u_region;
uniform float u_opacity;
uniform vec4 u_tone;
out vec4 o_color;
vec4 at(sampler2D tex, vec2 uv) {
    vec2 edge = 0.5 / vec2(textureSize(tex, 0));
    return texture(tex, clamp(uv, edge, 1.0 - edge));
}
void main() {
    vec2 uv = (gl_FragCoord.xy - u_region.xy) / u_region.zw;
    vec4 soft = mix(at(u_less, uv * u_fit.xy - u_fit.zw), at(u_more, uv), u_part);
    o_color = (u_tone.a > 0.0 ? soft.r * u_tone : soft) * u_opacity;
}
";

struct Programs {
    text: glow::Program,
    /// Where `u_scale`, `u_min`, `u_size` and `u_font` are.
    text_at: [Option<glow::UniformLocation>; 4],
    lay: glow::Program,
    /// Where `u_quad`, `u_less`, `u_more`, `u_part`, `u_fit`, `u_region`,
    /// `u_opacity` and `u_tone` are.
    lay_at: [Option<glow::UniformLocation>; 8],
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    blur: Gpu,
    kept: Vec<Kept>,
}

/// A blurred text, as [`key`] tells it from others.
struct Kept {
    key: u64,
    texture: glow::Texture,
    /// The one colour of its letters, of which the texture then holds only how
    /// much there is, in a quarter of the memory.
    tone: Option<[f32; 4]>,
    /// The frame it was drawn in last.
    used: u64,
}

static GPU: Mutex<ContextCache<glow::Context, Option<Programs>>> = Mutex::new(ContextCache::new());

/// The blurs kept that `sigma` pixels lies between, and how far it is from the
/// first to the second. Each spreads twice as much as the one before, counted
/// in variance, by which two Gaussians mix into the look of one between them.
fn between(sigma: f32) -> ([f32; 2], f32) {
    let variance = sigma * sigma;
    let less = variance.log2().floor().exp2();
    ([less, less * 2.0].map(f32::sqrt), variance / less - 1.0)
}

/// The letters of `text` as triangles.
fn letters(text: &TextShape) -> Vec<Vertex> {
    let mut vertices = Vec::new();
    for row in &text.galley.rows {
        let mesh = &row.visuals.mesh;
        // An emoji's place is held by a letter without colour.
        let shown = |index: &&u32| mesh.vertices[**index as usize].color != Color32::TRANSPARENT;
        vertices.extend(mesh.indices.iter().filter(shown).map(|index| {
            let vertex = mesh.vertices[*index as usize];
            let pos = vertex.pos.to_vec2() + row.pos.to_vec2();
            let color = match vertex.color {
                Color32::PLACEHOLDER => text.fallback_color,
                color => color,
            };
            let [r, g, b, a] = color.to_array().map(|part| f32::from(part) / 255.0);
            [pos.x, pos.y, vertex.uv.x, vertex.uv.y, r, g, b, a]
        }));
    }
    vertices
}

/// The colour of `letters` when they all have the same.
fn tone(letters: &[Vertex]) -> Option<[f32; 4]> {
    let color = |vertex: &Vertex| [vertex[4], vertex[5], vertex[6], vertex[7]];
    let first = color(letters.first()?);
    (first[3] > 0.0 && letters.iter().all(|vertex| color(vertex) == first)).then_some(first)
}

/// Tells one blurred text from another: its words as laid out, their colour,
/// and the blur.
fn key(text: &TextShape, sigma: f32) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    let galley = &text.galley;
    galley.job.hash(&mut hasher);
    galley.num_vertices.hash(&mut hasher);
    text.fallback_color.hash(&mut hasher);
    let bounds = galley.mesh_bounds;
    for part in [bounds.min.x, bounds.min.y, bounds.max.x, bounds.max.y] {
        part.to_bits().hash(&mut hasher);
    }
    for part in [sigma, galley.pixels_per_point] {
        part.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

/// `text`, `zoom` times its size from its own place, blurred by a Gaussian of
/// `sigma` points at its full size, at `opacity` in place of its own. `None`
/// where the window cannot draw it, or nothing would show. `frame` counts the
/// window's frames.
pub fn shape(
    text: &TextShape,
    zoom: f32,
    sigma: f32,
    opacity: f32,
    frame: u64,
) -> Option<egui::Shape> {
    let bounds = text.galley.mesh_bounds;
    let seen = opacity > 0.0 && sigma > 0.0 && zoom > 0.0;
    if !super::backdrop::available() || !seen || !bounds.is_positive() {
        return None;
    }
    // Room for the wider of the two blurs it is mixed of, in whole pixels.
    let bounds = bounds.expand(sigma * std::f32::consts::SQRT_2 * 3.0 + 3.0);
    let rect = (bounds * zoom).translate(text.pos.to_vec2());
    let text = text.clone();
    let callback = egui_glow::CallbackFn::new(move |info, painter| {
        // SAFETY: as for `backdrop::shape`: egui_glow's context is current,
        // and it sets again every state changed here but those put back.
        unsafe { draw(&info, painter, &text, zoom, (sigma, opacity), frame) };
    });
    Some(egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(callback),
    }))
}

/// `text`, `zoom` times its size from its own place, at `opacity` in place of
/// its own: sharp, with its edges as smooth as the font texture has them.
/// egui makes those of light text heavier, as Chromium does on Windows, which
/// large letters show as steps. `None` where the window cannot draw it.
pub fn sharp(text: &TextShape, zoom: f32, opacity: f32) -> Option<egui::Shape> {
    let bounds = text.galley.mesh_bounds;
    if !super::backdrop::available() || opacity <= 0.0 || !bounds.is_positive() {
        return None;
    }
    let rect = (bounds * zoom).translate(text.pos.to_vec2());
    let text = text.clone();
    let callback = egui_glow::CallbackFn::new(move |info, painter| {
        // SAFETY: as for [`shape`].
        unsafe { draw_sharp(&info, painter, &text, zoom, opacity) };
    });
    Some(egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(callback),
    }))
}

/// The box a blur of `sigma` pixels has around `text`: where it starts from the
/// text's own place, and its size, both in whole pixels. It goes by the blur
/// alone, as the picture kept of it does.
fn room(text: &TextShape, sigma: f32, scale: f32) -> ([i32; 2], [i32; 2]) {
    let bounds = text.galley.mesh_bounds;
    let around = (sigma * 3.0).ceil() as i32 + 1;
    let start = [bounds.min.x, bounds.min.y].map(|at| (at * scale).floor() as i32 - around);
    let end = [bounds.max.x, bounds.max.y].map(|at| (at * scale).ceil() as i32 + around);
    (start, [end[0] - start[0], end[1] - start[1]])
}

impl Programs {
    unsafe fn new(gl: &glow::Context) -> Option<Self> {
        let header = shader_header(gl)?;
        unsafe {
            let made = |vs, fs| {
                program(gl, header, vs, fs)
                    .map_err(|error| log::warn!("soft text shader: {error}"))
                    .ok()
            };
            let text = made(TEXT_VS, TEXT_FS)?;
            let lay = made(QUAD_VS, LAY_FS)?;
            let vao = gl.create_vertex_array().ok()?;
            let vbo = gl.create_buffer().ok()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            for (name, offset) in [("a_place", 0), ("a_color", 16)] {
                let at = gl.get_attrib_location(text, name)?;
                gl.enable_vertex_attrib_array(at);
                gl.vertex_attrib_pointer_f32(
                    at,
                    4,
                    glow::FLOAT,
                    false,
                    size_of::<Vertex>() as i32,
                    offset,
                );
            }
            let text_at = ["u_scale", "u_min", "u_size", "u_font"]
                .map(|name| gl.get_uniform_location(text, name));
            let lay_at = [
                "u_quad",
                "u_less",
                "u_more",
                "u_part",
                "u_fit",
                "u_region",
                "u_opacity",
                "u_tone",
            ]
            .map(|name| gl.get_uniform_location(lay, name));
            Some(Self {
                text,
                text_at,
                lay,
                lay_at,
                vao,
                vbo,
                blur: Gpu::new(gl)?,
                kept: Vec::new(),
            })
        }
    }

    /// Draws `letters` into the bound target of `size` pixels, whose corner is
    /// at `min` in their points, at `scale` pixels a point.
    unsafe fn put(
        &self,
        gl: &glow::Context,
        font: glow::Texture,
        letters: &[Vertex],
        (min, scale): ([f32; 2], f32),
        size: [f32; 2],
    ) {
        unsafe {
            gl.use_program(Some(self.text));
            let [scale_at, min_at, size_at, font_at] = &self.text_at;
            gl.uniform_1_f32(scale_at.as_ref(), scale);
            gl.uniform_2_f32(min_at.as_ref(), min[0], min[1]);
            gl.uniform_2_f32(size_at.as_ref(), size[0], size[1]);
            gl.uniform_1_i32(font_at.as_ref(), 0);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(font));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            let parts = letters.iter().flatten();
            let bytes: Vec<u8> = parts.flat_map(|part| part.to_ne_bytes()).collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STREAM_DRAW);
            gl.draw_arrays(glow::TRIANGLES, 0, letters.len() as i32);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
    }

    /// `text` blurred by `sigma` pixels in its [`room`], kept or made now, and
    /// its [`tone`].
    unsafe fn blurred(
        &mut self,
        painter: &egui_glow::Painter,
        (text, sigma, scale): (&TextShape, f32, f32),
        (min, size): ([i32; 2], [i32; 2]),
        frame: u64,
    ) -> Option<(glow::Texture, Option<[f32; 4]>)> {
        let key = key(text, sigma);
        if let Some(kept) = self.kept.iter_mut().find(|kept| kept.key == key) {
            kept.used = frame;
            return Some((kept.texture, kept.tone));
        }
        let gl = painter.gl();
        let font = painter.texture(egui::TextureId::default())?;
        unsafe {
            let sharp = self.blur.level(gl, 0, size)?;
            gl.disable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.active_texture(glow::TEXTURE0);

            // The letters, sharp and at full strength.
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(sharp.fbo));
            gl.viewport(0, 0, size[0], size[1]);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            let mut vertices = letters(text);
            let tone = tone(&vertices);
            if tone.is_some() {
                for vertex in &mut vertices {
                    vertex[4..].fill(1.0);
                }
            }
            let min = min.map(|at| at as f32 / scale);
            self.put(
                gl,
                font,
                &vertices,
                (min, scale),
                size.map(|side| side as f32),
            );

            gl.disable(glow::BLEND);
            let (halvings, mut left_over) = plan(sigma, size);
            if halvings > 0 {
                // Stretched back smoothly, it blurs by a sixth of a texel squared more.
                left_over = (left_over * left_over - 1.0 / 6.0).max(0.0).sqrt();
            }
            let (soft, soft_size) = self.blur.gaussian(gl, sharp, size, (halvings, left_over))?;

            // Kept in the texture of one no longer drawn, or in one of its own:
            // the driver sets memory aside for each, however small.
            let oldest = (0..self.kept.len())
                .min_by_key(|i| self.kept[*i].used)
                .filter(|i| self.kept[*i].used + 1 < frame || self.kept.len() >= KEPT);
            let texture = match oldest {
                Some(at) => self.kept.swap_remove(at).texture,
                None => gl.create_texture().ok()?,
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(soft.fbo));
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            let [width, height] = soft_size;
            let holds = if tone.is_some() {
                glow::R8
            } else {
                glow::RGBA8
            };
            gl.copy_tex_image_2d(glow::TEXTURE_2D, 0, holds, 0, 0, width, height, 0);
            self.kept.push(Kept {
                key,
                texture,
                tone,
                used: frame,
            });
            Some((texture, tone))
        }
    }
}

/// Sets the window as the target, within the callback's clip, blended over.
unsafe fn over_window(gl: &glow::Context, info: &egui::PaintCallbackInfo) {
    let [screen_w, screen_h] = info.screen_size_px;
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        gl.viewport(0, 0, screen_w as i32, screen_h as i32);
        gl.enable(glow::SCISSOR_TEST);
        let clip = info.clip_rect_in_pixels();
        gl.scissor(
            clip.left_px,
            clip.from_bottom_px,
            clip.width_px,
            clip.height_px,
        );
        gl.enable(glow::BLEND);
        gl.blend_equation(glow::FUNC_ADD);
        gl.blend_func_separate(
            glow::ONE,
            glow::ONE_MINUS_SRC_ALPHA,
            glow::ONE_MINUS_DST_ALPHA,
            glow::ONE,
        );
    }
}

unsafe fn draw_sharp(
    info: &egui::PaintCallbackInfo,
    painter: &egui_glow::Painter,
    text: &TextShape,
    zoom: f32,
    opacity: f32,
) {
    let gl = painter.gl();
    let Ok(mut all) = GPU.lock() else {
        return;
    };
    let Some(font) = painter.texture(egui::TextureId::default()) else {
        return;
    };
    let mut vertices = letters(text);
    for part in vertices.iter_mut().flat_map(|vertex| &mut vertex[4..]) {
        *part *= opacity.min(1.0);
    }
    let min = [text.pos.x, text.pos.y].map(|at| -at / zoom);
    let size = info.screen_size_px.map(|side| side as f32);
    unsafe {
        if let Some(gpu) = all.get_or_insert_with(gl, || Programs::new(gl)).as_mut() {
            over_window(gl, info);
            let scale = info.pixels_per_point * zoom;
            gpu.put(gl, font, &vertices, (min, scale), size);
        }
        super::backdrop::restore(gl);
    }
}

unsafe fn draw(
    info: &egui::PaintCallbackInfo,
    painter: &egui_glow::Painter,
    text: &TextShape,
    zoom: f32,
    (sigma, opacity): (f32, f32),
    frame: u64,
) {
    let gl = painter.gl();
    let Ok(mut all) = GPU.lock() else {
        return;
    };
    let scale = info.pixels_per_point;
    let [screen_w, screen_h] = info.screen_size_px.map(|v| v as f32);
    let (blurs, part) = between(sigma * scale);
    let boxes = blurs.map(|blur| room(text, blur, scale));
    let [(less_min, less_size), (min, size)] = boxes;
    // The smaller box in parts of the larger, y up: its room is as much smaller
    // on every side.
    let inset = (less_min[0] - min[0]) as f32;
    let [less_w, less_h] = less_size.map(|v| v as f32);
    let fit = [
        size[0] as f32 / less_w,
        size[1] as f32 / less_h,
        inset / less_w,
        inset / less_h,
    ];
    let [width, height] = size.map(|v| v as f32 * zoom);
    // y up, as OpenGL counts, and the text from a whole pixel as egui puts it.
    let left = (text.pos.x * scale).round() + min[0] as f32 * zoom;
    let bottom = screen_h - (text.pos.y * scale).round() - min[1] as f32 * zoom - height;
    unsafe {
        let Some(gpu) = all.get_or_insert_with(gl, || Programs::new(gl)).as_mut() else {
            return;
        };
        let mut soft = |i: usize| gpu.blurred(painter, (text, blurs[i], scale), boxes[i], frame);
        let (Some((less, _)), Some((more, tone))) = (soft(0), soft(1)) else {
            return super::backdrop::restore(gl);
        };
        over_window(gl, info);
        gl.use_program(Some(gpu.lay));
        gl.bind_vertex_array(Some(gpu.vao));
        let [
            quad_at,
            less_at,
            more_at,
            part_at,
            fit_at,
            region_at,
            opacity_at,
            tone_at,
        ] = &gpu.lay_at;
        for (unit, at, texture) in [(1, more_at, more), (0, less_at, less)] {
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.uniform_1_i32(at.as_ref(), unit as i32);
        }
        let x = |px: f32| px / screen_w * 2.0 - 1.0;
        let y = |px: f32| px / screen_h * 2.0 - 1.0;
        gl.uniform_4_f32(
            quad_at.as_ref(),
            x(left),
            y(bottom),
            x(left + width),
            y(bottom + height),
        );
        gl.uniform_1_f32(part_at.as_ref(), part);
        gl.uniform_4_f32(fit_at.as_ref(), fit[0], fit[1], fit[2], fit[3]);
        gl.uniform_4_f32(region_at.as_ref(), left, bottom, width, height);
        gl.uniform_1_f32(opacity_at.as_ref(), opacity.min(1.0));
        let [r, g, b, a] = tone.unwrap_or_default();
        gl.uniform_4_f32(tone_at.as_ref(), r, g, b, a);
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        super::backdrop::restore(gl);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_text_covers_its_letters_and_their_blur() {
        let ctx = egui::Context::default();
        let mut text = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            let galley = ui.painter().layout_no_wrap(
                "ab c".into(),
                egui::FontId::default(),
                Color32::PLACEHOLDER,
            );
            text = Some(TextShape::new(egui::pos2(50.0, 20.0), galley, Color32::RED));
        });
        output.textures_delta.clear();
        let text = text.unwrap();
        let vertices = letters(&text);
        assert_eq!(vertices.len() % 6, 0);
        assert!(vertices.len() >= 18, "two triangles a letter");
        assert_eq!(vertices[0][4..], [1.0, 0.0, 0.0, 1.0], "its own colour");
        assert_eq!(tone(&vertices), Some([1.0, 0.0, 0.0, 1.0]));
        let mut two = vertices.clone();
        two[3][5] = 0.5;
        assert_eq!(tone(&two), None, "each letter keeps its colour");
        let bounds = text.galley.mesh_bounds;
        for vertex in &vertices {
            let pos = egui::pos2(vertex[0], vertex[1]);
            assert!(bounds.expand(0.01).contains(pos), "{pos}");
        }

        let _on = super::super::backdrop::force(true);
        let soft = shape(&text, 2.0, 5.0, 0.5, 1).unwrap();
        let around = (bounds.expand(15.0) * 2.0).translate(text.pos.to_vec2());
        assert!(soft.visual_bounding_rect().contains_rect(around));
        assert!(shape(&text, 1.0, 5.0, 0.0, 1).is_none());

        let (less, more) = (room(&text, 2.0, 1.5), room(&text, 2.8, 1.5));
        for side in 0..2 {
            let inset = less.0[side] - more.0[side];
            assert!(inset > 0, "each blur has its own room");
            assert_eq!(more.1[side] - less.1[side], 2 * inset, "on every side");
        }

        let mut moved = text.clone();
        moved.pos += egui::vec2(3.0, 40.0);
        assert_eq!(key(&text, 5.0), key(&moved, 5.0), "kept");
        moved.fallback_color = Color32::BLUE;
        assert_ne!(key(&text, 5.0), key(&moved, 5.0));
        assert_ne!(key(&text, 5.0), key(&text, 4.0));
        let _off = super::super::backdrop::force(false);
        assert!(shape(&text, 1.0, 5.0, 0.5, 1).is_none());
    }
    #[test]
    fn a_changing_blur_runs_through_few_kept_ones() {
        let mut kept = std::collections::BTreeSet::new();
        for step in 1..=300 {
            let sigma = step as f32 * 0.01;
            let (blurs, part) = between(sigma);
            assert!((0.0..=1.0).contains(&part), "{sigma}: {part}");
            let [less, more] = blurs.map(|blur| blur * blur);
            assert!((less + (more - less) * part - sigma * sigma).abs() < 1e-4);
            assert!(blurs[1] <= sigma * std::f32::consts::SQRT_2 * 1.0001);
            if sigma >= 0.5 {
                kept.extend(blurs.map(f32::to_bits));
            }
        }
        assert!(kept.len() <= 7, "{}", kept.len());
    }
}
