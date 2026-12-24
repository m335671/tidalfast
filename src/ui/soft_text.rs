//! Text blurred by a true Gaussian, for a glow under words or for words out
//! of focus, as a browser draws `text-shadow` and `filter: blur()`.
//!
//! An egui paint callback draws the letters from egui's font texture into a
//! texture of its own, blurs that with the passes of [`super::backdrop`], and
//! lays the result into the window. The result is kept, so text that only
//! moves or fades is not blurred again. Without OpenGL 3 (or GLES 3) there is
//! none.

use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::epaint::TextShape;
use egui::{Color32, Pos2, Rect};

use super::backdrop::{ContextCache, Gpu, QUAD_VS, plan, program, shader_header};

/// The most blurred texts kept: a view of lyrics, twice over.
const KEPT: usize = 32;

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
uniform sampler2D u_tex;
uniform vec2 u_src_size;
uniform vec4 u_region;
uniform float u_opacity;
out vec4 o_color;
void main() {
    vec2 q = (gl_FragCoord.xy - u_region.xy) * (u_src_size / u_region.zw);
    q = clamp(q, vec2(0.5), u_src_size - vec2(0.5));
    o_color = texture(u_tex, q / u_src_size) * u_opacity;
}
";

struct Programs {
    text: glow::Program,
    lay: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    blur: Gpu,
    kept: Vec<Kept>,
    /// Counts the draws, to tell which text was drawn longest ago.
    clock: u64,
}

/// A blurred text, as [`key`] tells it from others.
struct Kept {
    key: u64,
    texture: glow::Texture,
    size: [i32; 2],
    used: u64,
}

static GPU: Mutex<ContextCache<glow::Context, Option<Programs>>> = Mutex::new(ContextCache::new());

/// The letters of `text`, `zoom` times their size, as triangles.
fn letters(text: &TextShape, zoom: f32) -> Vec<Vertex> {
    let mut vertices = Vec::new();
    for row in &text.galley.rows {
        let mesh = &row.visuals.mesh;
        vertices.extend(mesh.indices.iter().map(|index| {
            let vertex = mesh.vertices[*index as usize];
            let pos = (vertex.pos.to_vec2() + row.pos.to_vec2()) * zoom;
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

/// Tells one blurred text from another: its words as laid out, their colour,
/// and the blur.
fn key(text: &TextShape, zoom: f32, sigma: f32) -> u64 {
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
    for part in [zoom, sigma, galley.pixels_per_point] {
        part.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

/// `text`, `zoom` times its size from its own place, blurred by a Gaussian of
/// `sigma` points, at `opacity` in place of its own. `None` where the window
/// cannot draw it, or nothing would show.
pub fn shape(text: &TextShape, zoom: f32, sigma: f32, opacity: f32) -> Option<egui::Shape> {
    let bounds = text.galley.mesh_bounds * zoom;
    if !super::backdrop::available() || opacity <= 0.0 || !bounds.is_positive() {
        return None;
    }
    let bounds = bounds.expand(sigma * 3.0 + 1.0);
    let rect = bounds.translate(text.pos.to_vec2());
    let text = text.clone();
    let callback = egui_glow::CallbackFn::new(move |info, painter| {
        // SAFETY: as for `backdrop::shape`: egui_glow's context is current,
        // and it sets again every state changed here but those put back.
        unsafe { draw(&info, painter, &text, bounds, zoom, sigma, opacity) };
    });
    Some(egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(callback),
    }))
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
            Some(Self {
                text,
                lay,
                vao,
                vbo,
                blur: Gpu::new(gl)?,
                kept: Vec::new(),
                clock: 0,
            })
        }
    }

    /// The blurred `text` kept under `key`, made now if there is none. `min`
    /// and `size` are its box: from the text's own place in points, and in
    /// pixels.
    unsafe fn blurred(
        &mut self,
        painter: &egui_glow::Painter,
        (text, zoom, sigma, scale): (&TextShape, f32, f32, f32),
        min: Pos2,
        size: [i32; 2],
    ) -> Option<(glow::Texture, [i32; 2])> {
        self.clock += 1;
        let key = key(text, zoom, sigma * scale);
        if let Some(kept) = self.kept.iter_mut().find(|kept| kept.key == key) {
            kept.used = self.clock;
            return Some((kept.texture, kept.size));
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
            gl.use_program(Some(self.text));
            let at = |name: &str| gl.get_uniform_location(self.text, name);
            gl.uniform_1_f32(at("u_scale").as_ref(), scale);
            gl.uniform_2_f32(at("u_min").as_ref(), min.x, min.y);
            gl.uniform_2_f32(at("u_size").as_ref(), size[0] as f32, size[1] as f32);
            gl.uniform_1_i32(at("u_font").as_ref(), 0);
            gl.bind_texture(glow::TEXTURE_2D, Some(font));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            let vertices = letters(text, zoom);
            let bytes: Vec<u8> = vertices
                .iter()
                .flatten()
                .flat_map(|part| part.to_ne_bytes())
                .collect();
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STREAM_DRAW);
            gl.draw_arrays(glow::TRIANGLES, 0, vertices.len() as i32);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);

            gl.disable(glow::BLEND);
            let (halvings, mut left_over) = plan(sigma * scale, size);
            if halvings > 0 {
                // Stretched back smoothly, it blurs by a sixth of a texel squared more.
                left_over = (left_over * left_over - 1.0 / 6.0).max(0.0).sqrt();
            }
            let (soft, soft_size) = self.blur.gaussian(gl, sharp, size, (halvings, left_over))?;

            // Kept in a texture of its own, the oldest one's when all are taken.
            let oldest = (self.kept.len() >= KEPT)
                .then(|| (0..self.kept.len()).min_by_key(|i| self.kept[*i].used))
                .flatten();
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
            gl.copy_tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8, 0, 0, width, height, 0);
            self.kept.push(Kept {
                key,
                texture,
                size: soft_size,
                used: self.clock,
            });
            Some((texture, soft_size))
        }
    }
}

unsafe fn draw(
    info: &egui::PaintCallbackInfo,
    painter: &egui_glow::Painter,
    text: &TextShape,
    bounds: Rect,
    zoom: f32,
    sigma: f32,
    opacity: f32,
) {
    let gl = painter.gl();
    let Ok(mut all) = GPU.lock() else {
        return;
    };
    let scale = info.pixels_per_point;
    let [screen_w, screen_h] = info.screen_size_px.map(|v| v as f32);
    let size = [bounds.width(), bounds.height()].map(|side| (side * scale).ceil() as i32 + 1);
    let [width, height] = size.map(|v| v as f32);
    // y up, as OpenGL counts, and whole pixels as egui puts text.
    let left = (info.viewport.left() * scale).round();
    let bottom = screen_h - (info.viewport.top() * scale).round() - height;
    unsafe {
        let Some(gpu) = all.get_or_insert_with(gl, || Programs::new(gl)).as_mut() else {
            return;
        };
        let soft = gpu.blurred(painter, (text, zoom, sigma, scale), bounds.min, size);
        let Some((texture, soft_size)) = soft else {
            return super::backdrop::restore(gl);
        };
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
        gl.use_program(Some(gpu.lay));
        gl.bind_vertex_array(Some(gpu.vao));
        gl.active_texture(glow::TEXTURE0);
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        let at = |name: &str| gl.get_uniform_location(gpu.lay, name);
        let x = |px: f32| px / screen_w * 2.0 - 1.0;
        let y = |px: f32| px / screen_h * 2.0 - 1.0;
        gl.uniform_4_f32(
            at("u_quad").as_ref(),
            x(left),
            y(bottom),
            x(left + width),
            y(bottom + height),
        );
        gl.uniform_1_i32(at("u_tex").as_ref(), 0);
        gl.uniform_2_f32(
            at("u_src_size").as_ref(),
            soft_size[0] as f32,
            soft_size[1] as f32,
        );
        gl.uniform_4_f32(at("u_region").as_ref(), left, bottom, width, height);
        gl.uniform_1_f32(at("u_opacity").as_ref(), opacity.min(1.0));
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
        let vertices = letters(&text, 2.0);
        assert_eq!(vertices.len() % 6, 0);
        assert!(vertices.len() >= 18, "two triangles a letter");
        assert_eq!(vertices[0][4..], [1.0, 0.0, 0.0, 1.0], "its own colour");
        let bounds = text.galley.mesh_bounds * 2.0;
        for vertex in &vertices {
            let pos = egui::pos2(vertex[0], vertex[1]);
            assert!(bounds.expand(0.01).contains(pos), "{pos}");
        }

        let _on = super::super::backdrop::force(true);
        let soft = shape(&text, 2.0, 5.0, 0.5).unwrap();
        let around = bounds.translate(text.pos.to_vec2()).expand(15.0);
        assert!(soft.visual_bounding_rect().contains_rect(around));
        assert!(shape(&text, 1.0, 5.0, 0.0).is_none());

        let mut moved = text.clone();
        moved.pos += egui::vec2(3.0, 40.0);
        assert_eq!(key(&text, 1.0, 5.0), key(&moved, 1.0, 5.0), "kept");
        moved.fallback_color = Color32::BLUE;
        assert_ne!(key(&text, 1.0, 5.0), key(&moved, 1.0, 5.0));
        assert_ne!(key(&text, 1.0, 5.0), key(&text, 1.0, 4.0));
        let _off = super::super::backdrop::force(false);
        assert!(shape(&text, 1.0, 5.0, 0.5).is_none());
    }
}
