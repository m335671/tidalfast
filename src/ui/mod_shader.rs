//! Draws a native mod's backdrop shader (`crate::mods`) over the now-playing
//! view, in an egui paint callback.

use std::sync::{Arc, Mutex};

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::Rect;

use super::backdrop::{ContextCache, program, shader_header};
use crate::mods::Backdrop;

/// The names after `u_` that [`PRELUDE`] takes.
pub const RESERVED: [&str; 7] = ["cover", "previous", "mix", "time", "size", "rect", "quad"];

/// Goes before every mod's shader. `#line 1` makes the driver's messages
/// count the mod's own lines.
const PRELUDE: &str = r"
uniform sampler2D u_cover;
uniform sampler2D u_previous;
uniform float u_mix;
uniform float u_time;
uniform vec2 u_size;
uniform vec4 u_rect;
out vec4 o_color;
vec2 mod_uv() {
    vec2 uv = (gl_FragCoord.xy - u_rect.xy) / u_rect.zw;
    return vec2(uv.x, 1.0 - uv.y);
}
";

/// What a backdrop shader is told for one frame.
pub struct Frame {
    pub cover: egui::TextureId,
    /// The cover fading out; the current one again when none is.
    pub previous: egui::TextureId,
    /// How far `cover` has come in, 0 to 1 at a steady pace.
    pub mix: f32,
    /// Seconds of play, slowing to a stop on pause.
    pub time: f32,
    /// The mod's settings, in its manifest's order.
    pub values: Vec<f32>,
}

/// The program of the shader drawn last; `None` when it did not compile.
struct Gpu {
    vao: glow::VertexArray,
    current: Option<(u64, Option<glow::Program>)>,
}

static GPU: Mutex<ContextCache<glow::Context, Option<Gpu>>> = Mutex::new(ContextCache::new());

/// The shape that draws `backdrop` over `rect`.
pub fn shape(rect: Rect, backdrop: Arc<Backdrop>, frame: Frame) -> egui::Shape {
    let callback = egui_glow::CallbackFn::new(move |info, painter| {
        // SAFETY: the callback runs inside egui_glow's paint, with its
        // context current; egui_glow sets again every state it changes.
        unsafe { draw(&info, painter, &backdrop, &frame) };
    });
    egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(callback),
    })
}

fn source(backdrop: &Backdrop) -> String {
    let settings: String = backdrop
        .uniforms
        .iter()
        .map(|name| format!("uniform float {name};\n"))
        .collect();
    format!("{PRELUDE}{settings}#line 1\n{}", backdrop.shader.source)
}

unsafe fn draw(
    info: &egui::PaintCallbackInfo,
    painter: &egui_glow::Painter,
    backdrop: &Backdrop,
    frame: &Frame,
) {
    let gl = painter.gl();
    let (Some(cover), Some(previous)) = (
        painter.texture(frame.cover),
        painter.texture(frame.previous),
    ) else {
        return;
    };
    let Ok(mut all) = GPU.lock() else {
        return;
    };
    unsafe {
        let Some(gpu) = all
            .get_or_insert_with(gl, || {
                Some(Gpu {
                    vao: gl.create_vertex_array().ok()?,
                    current: None,
                })
            })
            .as_mut()
        else {
            return;
        };
        let serial = backdrop.shader.serial;
        if gpu.current.is_none_or(|(held, _)| held != serial) {
            if let Some((_, Some(old))) = gpu.current.take() {
                gl.delete_program(old);
            }
            let made = shader_header(gl)
                .ok_or_else(|| "needs OpenGL 3 or OpenGL ES 3".to_owned())
                .and_then(|header| program(gl, header, &source(backdrop)));
            gpu.current = Some((
                serial,
                made.map_err(|error| {
                    log::warn!("mod backdrop shader: {error}");
                    let _ = backdrop.shader.error.set(error);
                })
                .ok(),
            ));
        }
        let Some((_, Some(program))) = gpu.current else {
            return;
        };
        let view = info.viewport_in_pixels();
        let at = |name: &str| gl.get_uniform_location(program, name);
        gl.use_program(Some(program));
        gl.bind_vertex_array(Some(gpu.vao));
        for (unit, name, texture) in [(0, "u_cover", cover), (1, "u_previous", previous)] {
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.uniform_1_i32(at(name).as_ref(), unit as i32);
        }
        gl.active_texture(glow::TEXTURE0);
        // egui_glow's viewport is the callback's rect: the quad fills it.
        gl.uniform_4_f32(at("u_quad").as_ref(), -1.0, -1.0, 1.0, 1.0);
        let [x, y, w, h] = [
            view.left_px,
            view.from_bottom_px,
            view.width_px,
            view.height_px,
        ]
        .map(|v| v as f32);
        gl.uniform_4_f32(at("u_rect").as_ref(), x, y, w, h);
        gl.uniform_2_f32(at("u_size").as_ref(), w, h);
        gl.uniform_1_f32(at("u_mix").as_ref(), frame.mix);
        gl.uniform_1_f32(at("u_time").as_ref(), frame.time);
        for (name, value) in backdrop.uniforms.iter().zip(&frame.values) {
            gl.uniform_1_f32(at(name).as_ref(), *value);
        }
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        gl.bind_vertex_array(None);
    }
}
