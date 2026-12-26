//! Draws a native mod's shaders (`crate::mods`) in the now-playing view, in
//! egui paint callbacks.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use egui::{Pos2, Rect, Vec2};

use super::backdrop::{ContextCache, program, shader_header};
use crate::mods::{Hook, SettingKind};

/// The names after `u_` that [`PRELUDE`] and [`VERTEX`] take.
pub const RESERVED: [&str; 10] = [
    "cover",
    "previous",
    "cover_fit",
    "previous_fit",
    "mix",
    "time",
    "size",
    "corners",
    "radius",
    "seed",
];

/// The box, or where its tilt puts its corners, each with its perspective
/// divisor so that what is drawn leans right.
const VERTEX: &str = r"
uniform vec3 u_corners[4];
out vec2 v_uv;
void main() {
    vec3 at = u_corners[gl_VertexID];
    v_uv = vec2(float(gl_VertexID & 1), float((gl_VertexID >> 1) & 1));
    gl_Position = vec4(at.xy * at.z, 0.0, at.z);
}
";

/// Goes before every mod's shader. `#line 1` makes the driver's messages
/// count the mod's own lines.
const PRELUDE: &str = r"
uniform sampler2D u_cover;
uniform sampler2D u_previous;
uniform float u_mix;
uniform float u_time;
uniform vec2 u_size;
uniform float u_seed;
uniform float u_radius;
uniform vec2 u_cover_fit;
uniform vec2 u_previous_fit;
in vec2 v_uv;
out vec4 o_color;
vec2 mod_uv() { return v_uv; }
vec3 mod_cover(vec2 uv) { return texture(u_cover, (uv - 0.5) * u_cover_fit + 0.5).rgb; }
vec3 mod_previous(vec2 uv) { return texture(u_previous, (uv - 0.5) * u_previous_fit + 0.5).rgb; }
";

/// Goes after it: rounds the corners of a box that has them.
const EPILOGUE: &str = r"
#undef main
void main() {
    mod_main();
    if (u_radius > 0.0) {
        vec2 q = abs(v_uv - 0.5) * u_size - (u_size * 0.5 - u_radius);
        float edge = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - u_radius;
        o_color *= smoothstep(0.75, -0.75, edge);
    }
}
";

/// What a shader is told for one frame.
pub struct Frame {
    pub cover: egui::TextureId,
    /// The cover fading out; the current one again when none is.
    pub previous: egui::TextureId,
    /// The part of each, `cover` first, that shows in the box.
    pub fit: [Vec2; 2],
    /// The box's corners, in points.
    pub radius: f32,
    /// 0 to 1, always the same for one cover.
    pub seed: f32,
    /// How far `cover` has come in, 0 to 1 at a steady pace.
    pub mix: f32,
    /// The hook's clock, in seconds.
    pub time: f32,
    /// Since when it runs on by itself, where the shape is painted again
    /// without being made anew.
    pub since: Option<Instant>,
    /// The mod's settings, in its manifest's order.
    pub values: Vec<f32>,
}

/// The programs made last, one for each part a mod can draw, by their
/// shaders' serials; `None` for one that did not compile.
struct Gpu {
    vao: glow::VertexArray,
    programs: Vec<(u64, Option<Made>)>,
}

/// A program, and where its uniforms are: [`NAMES`], then the settings.
struct Made {
    program: glow::Program,
    at: Vec<Option<glow::UniformLocation>>,
}

/// The uniforms [`draw`] sets itself.
const NAMES: [&str; 10] = [
    "u_cover",
    "u_previous",
    "u_cover_fit",
    "u_previous_fit",
    "u_corners",
    "u_size",
    "u_mix",
    "u_radius",
    "u_seed",
    "u_time",
];

/// The backdrop and the cover.
const PARTS: usize = 2;

static GPU: Mutex<ContextCache<glow::Context, Option<Gpu>>> = Mutex::new(ContextCache::new());

/// The shape that draws `hook` over `rect`, or over where `tilted` puts its
/// corners (`cover_tilt::projected`).
pub fn shape(
    rect: Rect,
    tilted: Option<[(Pos2, f32); 4]>,
    hook: Arc<Hook>,
    frame: Frame,
) -> egui::Shape {
    let area = tilted.map_or(rect, |c| Rect::from_points(&c.map(|(at, _)| at)));
    let corners = tilted.unwrap_or_else(|| {
        [
            rect.left_top(),
            rect.right_top(),
            rect.right_bottom(),
            rect.left_bottom(),
        ]
        .map(|at| (at, 1.0))
    });
    let [left_top, right_top, right_bottom, left_bottom] = corners.map(|(at, w)| {
        let part = (at - area.min) / area.size();
        [part.x * 2.0 - 1.0, 1.0 - part.y * 2.0, w]
    });
    let strip = [left_top, right_top, left_bottom, right_bottom].concat();
    let callback = egui_glow::CallbackFn::new(move |info, painter| {
        // SAFETY: the callback runs inside egui_glow's paint, with its
        // context current; egui_glow sets again every state it changes.
        unsafe {
            let size = rect.size() * info.pixels_per_point;
            let radius = frame.radius * info.pixels_per_point;
            draw(painter, &hook, &frame, &strip, size, radius);
        };
    });
    egui::Shape::Callback(egui::PaintCallback {
        rect: area,
        callback: Arc::new(callback),
    })
}

fn source(hook: &Hook) -> String {
    let settings: String = hook
        .uniforms
        .iter()
        .map(|(name, kind)| match kind {
            SettingKind::Color => format!("uniform vec3 {name};\n"),
            _ => format!("uniform float {name};\n"),
        })
        .collect();
    format!(
        "{PRELUDE}{settings}#define main mod_main\n#line 1\n{}\n{EPILOGUE}",
        hook.shader.source
    )
}

unsafe fn draw(
    painter: &egui_glow::Painter,
    hook: &Hook,
    frame: &Frame,
    corners: &[f32],
    size: Vec2,
    radius: f32,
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
                    programs: Vec::new(),
                })
            })
            .as_mut()
        else {
            return;
        };
        let serial = hook.shader.serial;
        if gpu.programs.iter().all(|(held, _)| *held != serial) {
            if gpu.programs.len() == PARTS
                && let (_, Some(old)) = gpu.programs.remove(0)
            {
                gl.delete_program(old.program);
            }
            let made = shader_header(gl)
                .ok_or_else(|| "needs OpenGL 3 or OpenGL ES 3".to_owned())
                .and_then(|header| program(gl, header, VERTEX, &source(hook)))
                .map(|program| {
                    let settings = hook.uniforms.iter().map(|(name, _)| name.as_str());
                    let names = NAMES.into_iter().chain(settings);
                    let at = names.map(|name| gl.get_uniform_location(program, name));
                    Made {
                        at: at.collect(),
                        program,
                    }
                });
            gpu.programs.push((
                serial,
                made.map_err(|error| {
                    log::warn!("mod shader: {error}");
                    let _ = hook.shader.error.set(error);
                })
                .ok(),
            ));
        }
        let made = gpu.programs.iter().find(|(held, _)| *held == serial);
        let Some(Made { program, at }) = made.and_then(|(_, made)| made.as_ref()) else {
            return;
        };
        let (own, settings) = at.split_at(NAMES.len());
        let [
            cover_at,
            previous_at,
            cover_fit,
            previous_fit,
            corners_at,
            size_at,
            mix,
            radius_at,
            seed,
            time,
        ] = own
        else {
            return;
        };
        gl.use_program(Some(*program));
        gl.bind_vertex_array(Some(gpu.vao));
        for (unit, at, texture) in [(0, cover_at, cover), (1, previous_at, previous)] {
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            gl.uniform_1_i32(at.as_ref(), unit as i32);
        }
        gl.active_texture(glow::TEXTURE0);
        // egui_glow's viewport is the callback's rect, which the corners are
        // measured in.
        gl.uniform_3_f32_slice(corners_at.as_ref(), corners);
        gl.uniform_2_f32(size_at.as_ref(), size.x, size.y);
        for (at, fit) in [cover_fit, previous_fit].into_iter().zip(frame.fit) {
            gl.uniform_2_f32(at.as_ref(), fit.x, fit.y);
        }
        gl.uniform_1_f32(mix.as_ref(), frame.mix);
        gl.uniform_1_f32(radius_at.as_ref(), radius);
        gl.uniform_1_f32(seed.as_ref(), frame.seed);
        let run = frame
            .since
            .map_or(0.0, |since| since.elapsed().as_secs_f32());
        gl.uniform_1_f32(time.as_ref(), frame.time + run);
        for (((_, kind), at), value) in hook.uniforms.iter().zip(settings).zip(&frame.values) {
            if *kind == SettingKind::Color {
                let [r, g, b] = crate::mods::rgb(*value).map(|part| f32::from(part) / 255.0);
                gl.uniform_3_f32(at.as_ref(), r, g, b);
            } else {
                gl.uniform_1_f32(at.as_ref(), *value);
            }
        }
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        gl.bind_vertex_array(None);
    }
}
