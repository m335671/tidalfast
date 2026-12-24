//! Text blurred by a true Gaussian, for a glow under words or for words out
//! of focus, as a browser draws `text-shadow` and `filter: blur()`.
//!
//! An egui paint callback draws the letters from egui's font texture into a
//! texture of its own, blurs that with the passes of [`super::backdrop`], and
//! lays the result into the window. Without OpenGL 3 (or GLES 3) there is none.

use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::epaint::TextShape;
use egui::{Color32, Rect};

use super::backdrop::{ContextCache, Gpu, QUAD_VS, plan, program, shader_header};

/// Position in points, place in the font texture in texels, and colour.
type Vertex = [f32; 8];

const TEXT_VS: &str = r"
uniform float u_scale;
uniform vec3 u_origin;
uniform vec2 u_size;
in vec4 a_place;
in vec4 a_color;
out vec2 v_texel;
out vec4 v_color;
void main() {
    vec2 at = vec2(a_place.x * u_scale - u_origin.x, u_origin.z - a_place.y * u_scale - u_origin.y);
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
uniform vec2 u_tex_size;
uniform vec2 u_src_size;
uniform vec4 u_region;
uniform float u_opacity;
out vec4 o_color;
void main() {
    vec2 q = (gl_FragCoord.xy - u_region.xy) * (u_src_size / u_region.zw);
    q = clamp(q, vec2(0.5), u_src_size - vec2(0.5));
    o_color = texture(u_tex, q / u_tex_size) * u_opacity;
}
";

struct Programs {
    text: glow::Program,
    lay: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    blur: Gpu,
}

static GPU: Mutex<ContextCache<glow::Context, Option<Programs>>> = Mutex::new(ContextCache::new());

/// The letters of `text` as triangles, and the box they fill.
fn letters(text: &TextShape) -> (Vec<Vertex>, Rect) {
    let mut vertices = Vec::new();
    let mut bounds = Rect::NOTHING;
    for row in &text.galley.rows {
        let mesh = &row.visuals.mesh;
        let at = text.pos.to_vec2() + row.pos.to_vec2();
        vertices.extend(mesh.indices.iter().map(|index| {
            let vertex = mesh.vertices[*index as usize];
            let pos = vertex.pos + at;
            bounds.extend_with(pos);
            let color = match vertex.color {
                Color32::PLACEHOLDER => text.fallback_color,
                color => color,
            };
            let [r, g, b, a] = color.to_array().map(|part| f32::from(part) / 255.0);
            [pos.x, pos.y, vertex.uv.x, vertex.uv.y, r, g, b, a]
        }));
    }
    (vertices, bounds)
}

/// `text` blurred by a Gaussian of `sigma` points, at `opacity` in place of
/// its own. `None` where the window cannot draw it, or nothing would show.
pub fn shape(text: &TextShape, sigma: f32, opacity: f32) -> Option<egui::Shape> {
    if !super::backdrop::available() || opacity <= 0.0 {
        return None;
    }
    let (vertices, bounds) = letters(text);
    if !bounds.is_positive() {
        return None;
    }
    let rect = bounds.expand(sigma * 3.0 + 1.0);
    let callback = egui_glow::CallbackFn::new(move |info, painter| {
        // SAFETY: as for `backdrop::shape`: egui_glow's context is current,
        // and it sets again every state changed here but those put back.
        unsafe { draw(&info, painter, &vertices, sigma, opacity) };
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
            })
        }
    }
}

unsafe fn draw(
    info: &egui::PaintCallbackInfo,
    painter: &egui_glow::Painter,
    vertices: &[Vertex],
    sigma: f32,
    opacity: f32,
) {
    let gl = painter.gl();
    let Some(font) = painter.texture(egui::TextureId::default()) else {
        return;
    };
    let Ok(mut all) = GPU.lock() else {
        return;
    };
    let scale = info.pixels_per_point;
    let [screen_w, screen_h] = info.screen_size_px.map(|v| v as f32);
    // Whole pixels, y up as OpenGL counts.
    let left = (info.viewport.left() * scale).floor();
    let bottom = (screen_h - info.viewport.bottom() * scale).floor();
    let size = [
        (info.viewport.width() * scale).ceil() as i32 + 1,
        (info.viewport.height() * scale).ceil() as i32 + 1,
    ];
    let [width, height] = size.map(|v| v as f32);
    unsafe {
        let Some(gpu) = all.get_or_insert_with(gl, || Programs::new(gl)).as_mut() else {
            return;
        };
        let Some(sharp) = gpu.blur.level(gl, 0, size) else {
            return super::backdrop::restore(gl);
        };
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
        gl.use_program(Some(gpu.text));
        let at = |name: &str| gl.get_uniform_location(gpu.text, name);
        gl.uniform_1_f32(at("u_scale").as_ref(), scale);
        gl.uniform_3_f32(at("u_origin").as_ref(), left, bottom, screen_h);
        gl.uniform_2_f32(at("u_size").as_ref(), width, height);
        gl.uniform_1_i32(at("u_font").as_ref(), 0);
        gl.bind_texture(glow::TEXTURE_2D, Some(font));
        gl.bind_vertex_array(Some(gpu.vao));
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(gpu.vbo));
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
        let blurred = gpu.blur.gaussian(gl, sharp, size, (halvings, left_over));
        let Some((soft, soft_size)) = blurred else {
            return super::backdrop::restore(gl);
        };

        // Into the window.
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
        gl.blend_func_separate(
            glow::ONE,
            glow::ONE_MINUS_SRC_ALPHA,
            glow::ONE_MINUS_DST_ALPHA,
            glow::ONE,
        );
        gl.use_program(Some(gpu.lay));
        gl.bind_texture(glow::TEXTURE_2D, Some(soft.texture));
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
            at("u_tex_size").as_ref(),
            soft.size[0] as f32,
            soft.size[1] as f32,
        );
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
        let (vertices, bounds) = letters(&text);
        assert_eq!(vertices.len() % 6, 0);
        assert!(vertices.len() >= 18, "two triangles a letter");
        assert!(
            text.visual_bounding_rect()
                .expand(1.0)
                .contains_rect(bounds)
        );
        assert_eq!(vertices[0][4..], [1.0, 0.0, 0.0, 1.0], "its own colour");

        let _on = super::super::backdrop::force(true);
        let soft = shape(&text, 5.0, 0.5).unwrap();
        assert!(
            soft.visual_bounding_rect()
                .contains_rect(bounds.expand(15.0))
        );
        assert!(shape(&text, 5.0, 0.0).is_none());
        let _off = super::super::backdrop::force(false);
        assert!(shape(&text, 5.0, 0.5).is_none());
    }
}
