// SIGV 0px Instanced Quad Shader (solid fills, 1px outlines, 2px blades, R8 glyphs,
// RGBA icons/images, and 128x128 static screen-space R8 mineral film grain).
// All coordinates are pre-snapped physical pixels (zero rounded-rect SDF required).

struct Globals {
    viewport_px: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> globals: Globals;

@group(0) @binding(1)
var atlas_sampler: sampler;

@group(0) @binding(2)
var mask_atlas: texture_2d<f32>;

@group(0) @binding(3)
var color_atlas: texture_2d<f32>;

@group(0) @binding(4)
var grain_tile: texture_2d<f32>;

@group(0) @binding(5)
var grain_sampler: sampler;

@group(0) @binding(6)
var backdrop_tex: texture_2d<f32>;

struct InstanceInput {
    @location(0) rect: vec4<f32>,  // x, y, w, h in physical pixels
    @location(1) uv: vec4<f32>,    // u0, v0, u1, v1
    @location(2) color: vec4<f32>, // sRGB RGBA (non-premultiplied)
    @location(3) mode: u32,        // 0 = solid, 1 = R8 glyph, 2 = RGBA atlas, 3 = grain, 4 = backdrop
};

struct VertexOutput {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) mode: u32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vid: u32,
    inst: InstanceInput,
) -> VertexOutput {
    // Triangle strip corners: (0,0), (1,0), (0,1), (1,1)
    let corner = vec2<f32>(f32(vid & 1u), f32((vid >> 1u) & 1u));
    let px = inst.rect.xy + corner * inst.rect.zw;

    // Convert physical pixel space (top-left origin) to NDC (-1..1, bottom-left origin)
    let ndc_x = (px.x / globals.viewport_px.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (px.y / globals.viewport_px.y) * 2.0;

    var out: VertexOutput;
    out.clip_pos = vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
    out.uv = mix(inst.uv.xy, inst.uv.zw, corner);
    out.color = inst.color;
    out.mode = inst.mode;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    if (in.mode == 0u) {
        // Solid / alpha quad (output premultiplied RGBA)
        return vec4<f32>(in.color.rgb * in.color.a, in.color.a);
    } else if (in.mode == 1u) {
        // R8 glyph alpha mask tinted by instance color
        let cov = textureSample(mask_atlas, atlas_sampler, in.uv).r;
        let a = in.color.a * cov;
        return vec4<f32>(in.color.rgb * a, a);
    } else if (in.mode == 2u) {
        // Full-color RGBA icon / image modulated by instance tint
        let tex = textureSample(color_atlas, atlas_sampler, in.uv);
        let a = tex.a * in.color.a;
        return vec4<f32>(tex.rgb * in.color.rgb * a, a);
    } else if (in.mode == 4u) {
        // Dedicated full-screen lock-screen backdrop texture (isolated from shared 2048x2048 atlas)
        let tex = textureSample(backdrop_tex, atlas_sampler, in.uv);
        let a = tex.a * in.color.a;
        return vec4<f32>(tex.rgb * in.color.rgb * a, a);
    } else {
        // Static 128x128 screen-space R8 mineral film grain (LANGUAGE_V2.md §3.2)
        let grain_uv = in.clip_pos.xy / 128.0;
        let g = textureSample(grain_tile, grain_sampler, grain_uv).r;
        let a = g * in.color.a;
        return vec4<f32>(in.color.rgb * a, a);
    }
}
