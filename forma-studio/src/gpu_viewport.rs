//! Hardware Z-buffered 3D Metal viewport renderer with Studio Blinn-Phong + PBR shading,
//! per-part OpenSCAD `color(...)` / 8-color `AUTO_PALETTE`, anti-aliased 3D floor grid,
//! and Red X / Green Y / Blue Z coordinate axes matching the Web 3D viewport.

use crate::{model::Model, viewport};
use forma::gpu_runtime as wgpu;
use std::{
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
};

const MESH_SHADER: &str = r#"
struct Uniforms {
  rot0: vec4<f32>,
  rot1: vec4<f32>,
  rot2: vec4<f32>,
  view: vec4<f32>,   // center_x, center_y, view_size (160/zoom), depth_range
  screen: vec4<f32>, // viewport_w, viewport_h, is_srgb_target, unused
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct VertexOut {
  @builtin(position) position: vec4<f32>,
  @location(0) normal: vec3<f32>,
  @location(1) selected: f32,
  @location(2) color: vec3<f32>,
  @location(3) material: vec2<f32>,
  @location(4) opacity: f32,
};

fn rotate_vec(v: vec3<f32>) -> vec3<f32> {
  return u.rot0.xyz * v.x + u.rot1.xyz * v.y + u.rot2.xyz * v.z;
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
  return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

@vertex
fn vs(
  @location(0) pos: vec3<f32>,
  @location(1) nrm: vec3<f32>,
  @location(2) selected: f32,
  @location(3) color: vec3<f32>,
  @location(4) material: vec2<f32>,
  @location(5) opacity: f32,
) -> VertexOut {
  let p = rotate_vec(pos);
  let scale = min(u.screen.x, u.screen.y) / u.view.z;
  let sx = u.screen.x * 0.5 + (p.x - u.view.x) * scale;
  let sy = u.screen.y * 0.5 + (p.y - u.view.y) * scale;
  let z_ndc = clamp(0.5 - p.z / u.view.w, 0.0001, 0.9999);
  var out: VertexOut;
  out.position = vec4<f32>(
    sx / u.screen.x * 2.0 - 1.0,
    1.0 - sy / u.screen.y * 2.0,
    z_ndc,
    1.0,
  );
  out.normal = rotate_vec(nrm);
  out.selected = selected;
  out.color = color;
  out.material = material;
  out.opacity = opacity;
  return out;
}

@fragment
fn fs(in: VertexOut) -> @location(0) vec4<f32> {
  var n = normalize(in.normal);
  if (n.z < 0.0) {
    n = -n;
  }

  let sel_tint = vec3<f32>(0.68, 0.50, 1.0);
  let base_srgb = mix(in.color, sel_tint, clamp(in.selected, 0.0, 1.0) * 0.44);

  if (in.material.y >= 0.0) {
    let base = srgb_to_linear(base_srgb);
    let metallic = clamp(in.material.x, 0.0, 1.0);
    let rough = clamp(in.material.y, 0.04, 1.0);
    let v = vec3<f32>(0.0, 0.0, 1.0);
    let l = normalize(vec3<f32>(-0.4, -0.6, 1.0));
    let h = normalize(v + l);
    let nv = max(dot(n, v), 0.001);
    let nl = max(dot(n, l), 0.0);
    let nh = max(dot(n, h), 0.0);
    let a2 = pow(rough, 4.0);
    let denom = nh * nh * (a2 - 1.0) + 1.0;
    let distribution = a2 / max(3.14159265 * denom * denom, 0.000001);
    let k = (rough + 1.0) * (rough + 1.0) / 8.0;
    let geometry = (nv / (nv * (1.0 - k) + k)) * (nl / (nl * (1.0 - k) + k));
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - max(dot(h, v), 0.0), 5.0);
    let specular = distribution * geometry * fresnel / max(4.0 * nv * nl, 0.0001);
    let diffuse = (vec3<f32>(1.0) - fresnel) * (1.0 - metallic) * base / 3.14159265;
    let linear = (diffuse + specular) * nl * 2.5 + base * 0.14;
    let mapped = linear / (vec3<f32>(1.0) + linear);
    let encoded_pbr = pow(max(mapped, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    let out_rgb = select(encoded_pbr, srgb_to_linear(encoded_pbr), u.screen.z > 0.5);
    return vec4<f32>(out_rgb * in.opacity, in.opacity);
  }

  // Studio Blinn-Phong + hemisphere fill + specular highlight matching raster-core/shaders/mesh.wgsl
  let key_l = normalize(vec3<f32>(-0.36, -0.52, 0.77));
  let fill_l = normalize(vec3<f32>(0.48, 0.36, 0.28));
  let view_v = vec3<f32>(0.0, 0.0, 1.0);
  let half_h = normalize(key_l + view_v);
  let diff = max(dot(n, key_l), 0.0);
  let fill = max(dot(n, fill_l), 0.0) * 0.18;
  let rim = pow(1.0 - max(n.z, 0.0), 3.0) * 0.07;
  let spec = pow(max(dot(n, half_h), 0.0), 38.0) * 0.24;
  let emissive = vec3<f32>(0.04, 0.025, 0.075) * clamp(in.selected, 0.0, 1.0);
  let encoded = clamp(
    base_srgb * (0.28 + 0.68 * diff + fill + rim) + vec3<f32>(spec) + emissive,
    vec3<f32>(0.0),
    vec3<f32>(1.0),
  );
  let out_rgb = select(encoded, srgb_to_linear(encoded), u.screen.z > 0.5);
  return vec4<f32>(out_rgb * in.opacity, in.opacity);
}
"#;

const GRID_PLANE_SHADER: &str = r#"
struct Uniforms {
  rot0: vec4<f32>,
  rot1: vec4<f32>,
  rot2: vec4<f32>,
  view: vec4<f32>,
  screen: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct GridOut {
  @builtin(position) position: vec4<f32>,
  @location(0) screen_pt: vec2<f32>,
};

struct GridFrag {
  @location(0) color: vec4<f32>,
  @builtin(frag_depth) depth: f32,
};

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
  return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

fn line_mask(coord: vec2<f32>, width: vec2<f32>) -> f32 {
  let g = abs(fract(coord - 0.5) - 0.5) / max(width, vec2<f32>(0.000001));
  return 1.0 - min(min(g.x, g.y), 1.0);
}

@vertex
fn vs(@builtin(vertex_index) vid: u32) -> GridOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
    vec2<f32>(-1.0,  1.0),
  );
  let c = corners[vid];
  var out: GridOut;
  out.position = vec4<f32>(c, 0.5, 1.0);
  out.screen_pt = vec2<f32>((c.x + 1.0) * 0.5 * u.screen.x, (1.0 - c.y) * 0.5 * u.screen.y);
  return out;
}

@fragment
fn fs(in: GridOut) -> GridFrag {
  let scale = min(u.screen.x, u.screen.y) / max(u.view.z, 0.000001);
  let px = (in.screen_pt.x - u.screen.x * 0.5) / scale + u.view.x;
  let py = (in.screen_pt.y - u.screen.y * 0.5) / scale + u.view.y;
  let sp = u.rot2.z;
  let cp = -u.rot2.y;
  let cy = u.rot0.x;
  let sy = u.rot1.x;
  let sp_safe = select(-1.0, 1.0, sp >= 0.0) * max(abs(sp), 0.0001);
  let world = vec2<f32>(
    px * cy + (py / sp_safe) * sy,
    px * sy - (py / sp_safe) * cy,
  );
  let pz = py * (cp / sp_safe);

  // Derivatives precede any non-uniform discard.
  let pixel_width = max(fwidth(world), vec2<f32>(0.000001));
  let base_step = 10.0;
  let level = max(-3.0, log2(max(pixel_width.x, pixel_width.y) * 8.0 / base_step) / log2(10.0));
  let step = base_step * pow(10.0, floor(level));
  let blend = fract(level);
  let minor = line_mask(world / step, pixel_width * 1.15 / step);
  let major = line_mask(world / (step * 10.0), pixel_width * 1.35 / (step * 10.0));
  let coarse = line_mask(world / (step * 100.0), pixel_width * 1.35 / (step * 100.0));
  let angle_fade = smoothstep(0.05, 0.35, abs(sp));
  let fade_r = u.screen.w;
  let dist_fade = select(1.0, 1.0 - smoothstep(fade_r * 1.5, fade_r * 5.0, length(world)), fade_r > 0.0);
  let alpha = max(
    max(minor * 0.075 * (1.0 - blend), major * mix(0.16, 0.075, blend)),
    coarse * 0.16 * blend,
  ) * angle_fade * dist_fade;
  if (abs(sp) <= 0.05 || alpha <= 0.0005) {
    discard;
  }
  let color = vec3<f32>(1.0, 1.0, 1.0);
  let rgb = select(color, srgb_to_linear(color), u.screen.z > 0.5);
  let z_ndc = clamp(0.5 - pz / u.view.w + 0.00002, 0.00005, 0.999999);
  return GridFrag(vec4<f32>(rgb * alpha, alpha), z_ndc);
}
"#;

const LINE_3D_SHADER: &str = r#"
struct Uniforms {
  rot0: vec4<f32>,
  rot1: vec4<f32>,
  rot2: vec4<f32>,
  view: vec4<f32>,
  screen: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct LineOut {
  @builtin(position) position: vec4<f32>,
  @location(0) color: vec4<f32>,
  @location(1) edge_dist: f32,
  @location(2) half_width: f32,
  @location(3) pz: f32,
  @location(4) world_pos: vec3<f32>,
};

struct LineFrag {
  @location(0) color: vec4<f32>,
  @builtin(frag_depth) depth: f32,
};

fn rotate_vec(v: vec3<f32>) -> vec3<f32> {
  return u.rot0.xyz * v.x + u.rot1.xyz * v.y + u.rot2.xyz * v.z;
}

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
  return pow(max(c, vec3<f32>(0.0)), vec3<f32>(2.2));
}

@vertex
fn vs(
  @location(0) pos_a: vec3<f32>,
  @location(1) pos_b: vec3<f32>,
  @location(2) corner: vec3<f32>, // x: t (0..1), y: side (-1..1), z: half_width_pt
  @location(3) color: vec4<f32>,
) -> LineOut {
  let pa = rotate_vec(pos_a);
  let pb = rotate_vec(pos_b);
  let scale = min(u.screen.x, u.screen.y) / u.view.z;
  let sa = vec2<f32>(
    u.screen.x * 0.5 + (pa.x - u.view.x) * scale,
    u.screen.y * 0.5 + (pa.y - u.view.y) * scale,
  );
  let sb = vec2<f32>(
    u.screen.x * 0.5 + (pb.x - u.view.x) * scale,
    u.screen.y * 0.5 + (pb.y - u.view.y) * scale,
  );
  let delta = sb - sa;
  let seg_len = length(delta);
  let dir = select(vec2<f32>(1.0, 0.0), delta / max(seg_len, 0.0001), seg_len > 0.0001);
  let perp = vec2<f32>(-dir.y, dir.x);
  let hw = corner.z;
  let feather = 0.65;
  let reach = hw + feather;
  let sp = mix(sa, sb, corner.x) + perp * (corner.y * reach);
  let pz = mix(pa.z, pb.z, corner.x);

  var out: LineOut;
  out.position = vec4<f32>(
    sp.x / u.screen.x * 2.0 - 1.0,
    1.0 - sp.y / u.screen.y * 2.0,
    0.5,
    1.0,
  );
  let rgb = select(color.rgb, srgb_to_linear(color.rgb), u.screen.z > 0.5);
  out.color = vec4<f32>(rgb, color.a);
  out.edge_dist = corner.y * reach;
  out.half_width = hw;
  out.pz = pz;
  out.world_pos = mix(pos_a, pos_b, corner.x);
  return out;
}

@fragment
fn fs(in: LineOut) -> LineFrag {
  let aa = clamp((in.half_width + 0.65 - abs(in.edge_dist)) / 0.65, 0.0, 1.0);
  var dist_fade = 1.0;
  let fade_r = u.screen.w;
  if (fade_r > 0.0 && in.half_width > 0.46) {
    let d = length(in.world_pos);
    dist_fade = mix(1.0, 0.8, smoothstep(fade_r * 1.5, fade_r * 5.0, d));
  }
  let a = in.color.a * aa * dist_fade;
  if (a <= 0.0005) {
    discard;
  }
  let z_ndc = clamp(0.5 - in.pz / u.view.w, 0.00005, 0.99995);
  return LineFrag(vec4<f32>(in.color.rgb * a, a), z_ndc);
}
"#;

const FXAA_SHADER: &str = r#"
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_samp: sampler;

struct FxaaOut {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

fn luma(rgb: vec3<f32>) -> f32 {
  return dot(sqrt(max(rgb, vec3<f32>(0.0))), vec3<f32>(0.299, 0.587, 0.114));
}

@vertex
fn vs(@builtin(vertex_index) vid: u32) -> FxaaOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
    vec2<f32>(-1.0,  1.0),
  );
  let c = corners[vid];
  var out: FxaaOut;
  out.position = vec4<f32>(c, 0.0, 1.0);
  out.uv = vec2<f32>((c.x + 1.0) * 0.5, (1.0 - c.y) * 0.5);
  return out;
}

@fragment
fn fs(in: FxaaOut) -> @location(0) vec4<f32> {
  let dims = vec2<f32>(textureDimensions(src_tex));
  let rcp = vec2<f32>(1.0) / max(dims, vec2<f32>(1.0));
  let uv = in.position.xy * rcp;
  let rgbaM = textureSampleLevel(src_tex, src_samp, uv, 0.0);
  let rgbM = rgbaM.rgb;
  let lumaM = luma(rgbM);
  let lumaNW = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>(-1.0, -1.0) * rcp, 0.0).rgb);
  let lumaNE = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>( 1.0, -1.0) * rcp, 0.0).rgb);
  let lumaSW = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>(-1.0,  1.0) * rcp, 0.0).rgb);
  let lumaSE = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>( 1.0,  1.0) * rcp, 0.0).rgb);

  let lumaMin = min(lumaM, min(min(lumaNW, lumaNE), min(lumaSW, lumaSE)));
  let lumaMax = max(lumaM, max(max(lumaNW, lumaNE), max(lumaSW, lumaSE)));
  let range = lumaMax - lumaMin;
  if (range < max(0.0312, lumaMax * 0.125)) {
    return rgbaM;
  }

  var dir = vec2<f32>(
    -((lumaNW + lumaNE) - (lumaSW + lumaSE)),
    ((lumaNW + lumaSW) - (lumaNE + lumaSE)),
  );
  let dirReduce = max((lumaNW + lumaNE + lumaSW + lumaSE) * (0.25 * (1.0 / 8.0)), 1.0 / 128.0);
  let rcpDirMin = 1.0 / (min(abs(dir.x), abs(dir.y)) + dirReduce);
  dir = clamp(dir * rcpDirMin, vec2<f32>(-8.0), vec2<f32>(8.0)) * rcp;

  let rgbA = 0.5 * (
    textureSampleLevel(src_tex, src_samp, uv + dir * (1.0 / 3.0 - 0.5), 0.0).rgb +
    textureSampleLevel(src_tex, src_samp, uv + dir * (2.0 / 3.0 - 0.5), 0.0).rgb
  );
  let rgbB = rgbA * 0.5 + 0.25 * (
    textureSampleLevel(src_tex, src_samp, uv + dir * -0.5, 0.0).rgb +
    textureSampleLevel(src_tex, src_samp, uv + dir *  0.5, 0.0).rgb
  );
  let lumaB = luma(rgbB);
  let out_rgb = select(rgbB, rgbA, lumaB < lumaMin || lumaB > lumaMax);
  return vec4<f32>(out_rgb, rgbaM.a);
}
"#;

pub fn resolve_aa_mode(mode: Option<&str>) -> (u32, bool) {
    match mode.unwrap_or("msaa4") {
        "off" => (1, false),
        "msaa2" => (2, false),
        "fxaa" => (1, true),
        "msaa4_fxaa" => (4, true),
        _ => (4, false),
    }
}

const MESH_VERTEX_STRIDE: u64 = 12 * 4;
const LINE_VERTEX_STRIDE: u64 = 13 * 4;
const UNIFORM_BYTES: usize = 20 * 4;

struct Pipelines {
    format: wgpu::TextureFormat,
    sample_count: u32,
    uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    opaque_pipeline: wgpu::RenderPipeline,
    transparent_pipeline: wgpu::RenderPipeline,
    grid_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    fxaa_bgl: wgpu::BindGroupLayout,
    fxaa_sampler: wgpu::Sampler,
    fxaa_pipeline: wgpu::RenderPipeline,
}

type NormalsKey = (usize, usize, usize, usize, u64, u64, bool);

#[derive(Default)]
pub struct SolidGpu3d {
    pipelines: Option<Pipelines>,
    depth: Option<(wgpu::Texture, wgpu::TextureView, u32, u32, u32)>,
    msaa_color: Option<(wgpu::Texture, wgpu::TextureView, u32, u32, u32, wgpu::TextureFormat)>,
    fxaa_color: Option<(wgpu::Texture, wgpu::TextureView, wgpu::BindGroup, u32, u32, wgpu::TextureFormat)>,
    opaque_vbo: Option<(u64, wgpu::Buffer)>,
    opaque_count: u32,
    transparent_vbo: Option<(u64, wgpu::Buffer)>,
    transparent_count: u32,
    line_vbo: Option<(u64, wgpu::Buffer)>,
    line_count: u32,
    mesh_sig: Option<u64>,
    line_sig: Option<u64>,
    depth_extent: f32,
    normals_cache: HashMap<NormalsKey, polygon_core::solid::display::SmoothTriangleList>,
}

fn push_f32_bytes(dst: &mut Vec<u8>, floats: &[f32]) {
    dst.reserve(floats.len() * 4);
    for &f in floats {
        dst.extend_from_slice(&f.to_le_bytes());
    }
}

fn push_segment_3d(
    dst: &mut Vec<f32>,
    a: [f32; 3],
    b: [f32; 3],
    half_width_pt: f32,
    rgba: [f32; 4],
) {
    const CORNERS: [[f32; 2]; 6] = [
        [0.0, -1.0],
        [1.0, -1.0],
        [1.0, 1.0],
        [0.0, -1.0],
        [1.0, 1.0],
        [0.0, 1.0],
    ];
    for [t, side] in CORNERS {
        dst.extend_from_slice(&[
            a[0],
            a[1],
            a[2],
            b[0],
            b[1],
            b[2],
            t,
            side,
            half_width_pt,
            rgba[0],
            rgba[1],
            rgba[2],
            rgba[3],
        ]);
    }
}

fn upload_vbo(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    slot: &mut Option<(u64, wgpu::Buffer)>,
    floats: &[f32],
    label: &'static str,
) -> u32 {
    if floats.is_empty() {
        return 0;
    }
    let mut bytes = Vec::with_capacity(floats.len() * 4);
    push_f32_bytes(&mut bytes, floats);
    let needed = bytes.len() as u64;
    let realloc = slot.as_ref().is_none_or(|(cap, _)| *cap < needed);
    if realloc {
        let cap = needed.next_power_of_two().max(4096);
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: cap,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        *slot = Some((cap, buf));
    }
    if let Some((_, buf)) = slot {
        queue.write_buffer(buf, 0, &bytes);
    }
    floats.len() as u32
}

impl SolidGpu3d {
    fn ensure_pipelines(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        sample_count: u32,
    ) {
        if self
            .pipelines
            .as_ref()
            .is_some_and(|p| p.format == format && p.sample_count == sample_count)
        {
            return;
        }
        self.fxaa_color = None;
        let multisample = wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };
        let mesh_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("solid 3d mesh shader"),
            source: wgpu::ShaderSource::Wgsl(MESH_SHADER.into()),
        });
        let grid_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("solid 3d grid shader"),
            source: wgpu::ShaderSource::Wgsl(GRID_PLANE_SHADER.into()),
        });
        let line_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("solid 3d line shader"),
            source: wgpu::ShaderSource::Wgsl(LINE_3D_SHADER.into()),
        });
        let fxaa_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("solid 3d fxaa shader"),
            source: wgpu::ShaderSource::Wgsl(FXAA_SHADER.into()),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("solid 3d bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(UNIFORM_BYTES as u64),
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("solid 3d layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("solid 3d uniforms"),
            size: UNIFORM_BYTES as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("solid 3d bg"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        let mesh_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 24,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 28,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 40,
                shader_location: 4,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 48,
                shader_location: 5,
            },
        ];
        // Wait: offset 48 + 4 = 52 bytes = 13 floats!
        let make_mesh_pipeline = |transparent: bool, label: &'static str| {
            let targets = [Some(wgpu::ColorTargetState {
                format,
                blend: transparent.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &mesh_mod,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 13 * 4,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &mesh_attrs,
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &mesh_mod,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24Plus,
                    depth_write_enabled: Some(!transparent),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample,
                multiview_mask: None,
                cache: None,
            })
        };

        let line_attrs = [
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 24,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 36,
                shader_location: 3,
            },
        ];
        let line_targets = [Some(wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("solid 3d line pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &line_mod,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: LINE_VERTEX_STRIDE,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &line_attrs,
                })],
            },
            fragment: Some(wgpu::FragmentState {
                module: &line_mod,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &line_targets,
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            multiview_mask: None,
            cache: None,
        });

        let grid_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("solid 3d grid pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &grid_mod,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &grid_mod,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &line_targets,
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24Plus,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample,
            multiview_mask: None,
            cache: None,
        });

        let fxaa_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("solid 3d fxaa bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let fxaa_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("solid 3d fxaa layout"),
            bind_group_layouts: &[Some(&fxaa_bgl)],
            immediate_size: 0,
        });
        let fxaa_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("solid 3d fxaa sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let fxaa_targets = [Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let fxaa_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("solid 3d fxaa pipeline"),
            layout: Some(&fxaa_layout),
            vertex: wgpu::VertexState {
                module: &fxaa_mod,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &fxaa_mod,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &fxaa_targets,
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        self.pipelines = Some(Pipelines {
            format,
            sample_count,
            uniform_buf,
            bind_group,
            opaque_pipeline: make_mesh_pipeline(false, "solid 3d opaque"),
            transparent_pipeline: make_mesh_pipeline(true, "solid 3d transparent"),
            grid_pipeline,
            line_pipeline,
            fxaa_bgl,
            fxaa_sampler,
            fxaa_pipeline,
        });
    }

    fn ensure_targets(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        sample_count: u32,
        use_fxaa: bool,
    ) {
        let width = width.max(1);
        let height = height.max(1);
        if !self.depth.as_ref().is_some_and(|(_, _, w, h, s)| {
            *w == width && *h == height && *s == sample_count
        }) {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("solid 3d depth"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth24Plus,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.depth = Some((tex, view, width, height, sample_count));
        }

        if sample_count > 1 {
            if !self
                .msaa_color
                .as_ref()
                .is_some_and(|(_, _, w, h, s, f)| {
                    *w == width && *h == height && *s == sample_count && *f == format
                })
            {
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("solid 3d msaa color"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                self.msaa_color = Some((tex, view, width, height, sample_count, format));
            }
        } else {
            self.msaa_color = None;
        }

        if use_fxaa {
            if !self
                .fxaa_color
                .as_ref()
                .is_some_and(|(_, _, _, w, h, f)| *w == width && *h == height && *f == format)
            {
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("solid 3d fxaa color"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                let pipes = self.pipelines.as_ref().unwrap();
                let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("solid 3d fxaa bg"),
                    layout: &pipes.fxaa_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&pipes.fxaa_sampler),
                        },
                    ],
                });
                self.fxaa_color = Some((tex, view, bg, width, height, format));
            }
        } else {
            self.fxaa_color = None;
        }
    }

    fn compute_mesh_signature(
        model: &Model,
        visible: &[viewport::ColoredMesh<'_>],
        selected_triangles: &HashSet<u64>,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (model.state["smoothDisplay"] == true).hash(&mut h);
        model.state["displayMode"]
            .as_str()
            .unwrap_or("shaded")
            .hash(&mut h);
        model.dialog.hash(&mut h);
        let mut xor_tris = 0_u64;
        for &t in selected_triangles {
            xor_tris ^= t.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
        xor_tris.hash(&mut h);
        for item in visible {
            (item.mesh.positions.as_ptr() as usize).hash(&mut h);
            item.mesh.positions.len().hash(&mut h);
            (item.mesh.indices.as_ptr() as usize).hash(&mut h);
            item.mesh.indices.len().hash(&mut h);
            if let Some(&first) = item.mesh.positions.first() {
                first.to_bits().hash(&mut h);
            }
            if let Some(&last) = item.mesh.positions.last() {
                last.to_bits().hash(&mut h);
            }
            item.selected.hash(&mut h);
            for c in item.part_rgba {
                c.to_bits().hash(&mut h);
            }
            if let Some(m) = item.material {
                m.color.hash(&mut h);
                m.opacity.map(f64::to_bits).hash(&mut h);
                m.metallic.map(f64::to_bits).hash(&mut h);
                m.roughness.map(f64::to_bits).hash(&mut h);
            } else {
                0_u8.hash(&mut h);
            }
        }
        h.finish()
    }

    fn sync_meshes(&mut self, model: &Model, device: &wgpu::Device, queue: &wgpu::Queue) {
        let highlights = if model.dialog == "shell" {
            &model.state["shellTriangles"]
        } else {
            &model.state["selectedFace"]["triangles"]
        };
        let selected_triangles: HashSet<u64> = highlights
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64())
            .collect();
        let visible = viewport::visible_meshes_colored(model);
        let sig = Self::compute_mesh_signature(model, &visible, &selected_triangles);
        if self.mesh_sig == Some(sig) {
            return;
        }
        self.mesh_sig = Some(sig);
        self.line_sig = None; // extent or wireframe mode may have changed

        let face_mesh = model
            .selected
            .and_then(|i| model.scene_meshes.get(i))
            .or_else(|| {
                let (_, object) = model.groups.nurbs.get(model.selected_nurbs?)?;
                match &object.display {
                    crate::nurbs::Display::Surface(m) | crate::nurbs::Display::Body(m) => Some(m),
                    _ => None,
                }
            });
        let smooth = model.state["smoothDisplay"] == true;
        let display_mode = model.state["displayMode"].as_str().unwrap_or("shaded");
        let xray = display_mode == "xray";
        let cos_crease = if smooth {
            40.0_f64.to_radians().cos()
        } else {
            2.0
        };
        if self.normals_cache.len() > 256 {
            self.normals_cache.clear();
        }

        let mut opaque = Vec::new();
        let mut transparent = Vec::new();
        let mut max_ext = 80.0_f32;

        for item in &visible {
            let mesh = item.mesh;
            if mesh.validate().is_err() {
                continue;
            }
            let first_bits = mesh.positions.first().map_or(0, |v| v.to_bits());
            let last_bits = mesh.positions.last().map_or(0, |v| v.to_bits());
            let key: NormalsKey = (
                mesh.positions.as_ptr() as usize,
                mesh.positions.len(),
                mesh.indices.as_ptr() as usize,
                mesh.indices.len(),
                first_bits,
                last_bits,
                smooth,
            );
            let flat = self.normals_cache.entry(key).or_insert_with(|| {
                let indices_u32: Vec<u32> = mesh.indices.iter().map(|&i| i as u32).collect();
                polygon_core::solid::display::smooth_triangle_list(
                    &mesh.positions,
                    &indices_u32,
                    cos_crease,
                )
            });
            let show_face =
                face_mesh.is_some_and(|m| std::ptr::eq(m, mesh)) && !selected_triangles.is_empty();
            let custom_rgb = item
                .material
                .and_then(|m| crate::material::rgb(&m.color))
                .map(|c| {
                    let [_, r, g, b] = c.to_be_bytes();
                    [
                        f32::from(r) / 255.0,
                        f32::from(g) / 255.0,
                        f32::from(b) / 255.0,
                    ]
                });
            let mat_opacity = item.material.and_then(|m| m.opacity).map(|v| v as f32);
            let mut opacity = mat_opacity.unwrap_or(item.part_rgba[3]).clamp(0.02, 1.0);
            if xray {
                opacity = opacity.min(0.36);
            }
            let has_pbr = item
                .material
                .is_some_and(|m| m.metallic.is_some() || m.roughness.is_some());
            let metallic = item.material.and_then(|m| m.metallic).unwrap_or(0.0) as f32;
            let roughness = if has_pbr {
                item.material.and_then(|m| m.roughness).unwrap_or(0.45) as f32
            } else {
                -1.0
            };
            let base_color =
                custom_rgb.unwrap_or([item.part_rgba[0], item.part_rgba[1], item.part_rgba[2]]);
            let sel_flag = if item.selected { 1.0_f32 } else { 0.0_f32 };
            let target = if opacity < 0.999 {
                &mut transparent
            } else {
                &mut opaque
            };
            let tri_count = flat.positions.len() / 9;
            target.reserve(tri_count * 3 * 13);
            for t in 0..tri_count {
                let is_face_sel = show_face && selected_triangles.contains(&(t as u64));
                let (c_rgb, s_flag, r_val) = if is_face_sel {
                    ([1.0_f32, 0.667, 0.259], 0.0_f32, -1.0_f32)
                } else {
                    (base_color, sel_flag, roughness)
                };
                let base_off = t * 9;
                for c in 0..3 {
                    let o = base_off + c * 3;
                    let (px, py, pz) = (
                        flat.positions[o],
                        flat.positions[o + 1],
                        flat.positions[o + 2],
                    );
                    max_ext = max_ext.max(px.abs()).max(py.abs()).max(pz.abs());
                    target.extend_from_slice(&[
                        px,
                        py,
                        pz,
                        flat.normals[o],
                        flat.normals[o + 1],
                        flat.normals[o + 2],
                        s_flag,
                        c_rgb[0],
                        c_rgb[1],
                        c_rgb[2],
                        metallic,
                        r_val,
                        opacity,
                    ]);
                }
            }
        }

        let _ = MESH_VERTEX_STRIDE;
        self.depth_extent = (max_ext * 3.5).max(400.0);
        self.opaque_count =
            upload_vbo(device, queue, &mut self.opaque_vbo, &opaque, "solid opaque") / 13;
        self.transparent_count = upload_vbo(
            device,
            queue,
            &mut self.transparent_vbo,
            &transparent,
            "solid trans",
        ) / 13;
    }

    fn sync_lines(&mut self, model: &Model, device: &wgpu::Device, queue: &wgpu::Queue) {
        let grid_visible = model.state["gridVisible"] == true;
        let show_edges = model.state["displayMode"] == "edges";
        let zoom = model.camera[2];
        let mut h = std::collections::hash_map::DefaultHasher::new();
        grid_visible.hash(&mut h);
        show_edges.hash(&mut h);
        zoom.to_bits().hash(&mut h);
        model.view_center[0].to_bits().hash(&mut h);
        model.view_center[1].to_bits().hash(&mut h);
        self.mesh_sig.hash(&mut h);
        let sig = h.finish();
        if self.line_sig == Some(sig) {
            return;
        }
        self.line_sig = Some(sig);

        let mut verts = Vec::new();

        if grid_visible {
            let view_span = (160.0 / zoom.max(1e-4)) as f32;
            let pan_reach = model.view_center[0].hypot(model.view_center[1]) as f32;
            let axis_ext = (self.depth_extent.max(240.0) + view_span * 10.0 + pan_reach * 4.0)
                .max(10_000.0)
                .min(1e6);
            push_segment_3d(
                &mut verts,
                [-axis_ext, 0.0, 0.0],
                [axis_ext, 0.0, 0.0],
                0.48,
                [0.95, 0.18, 0.16, 0.88],
            );
            push_segment_3d(
                &mut verts,
                [0.0, -axis_ext, 0.0],
                [0.0, axis_ext, 0.0],
                0.48,
                [0.20, 0.85, 0.25, 0.88],
            );
            push_segment_3d(
                &mut verts,
                [0.0, 0.0, -axis_ext],
                [0.0, 0.0, axis_ext],
                0.48,
                [0.26, 0.55, 0.96, 0.84],
            );
        }

        if show_edges {
            let edge_c = [0.06_f32, 0.06, 0.08, 0.48];
            let mut budget = 60_000usize;
            for item in viewport::visible_meshes_colored(model) {
                let raw = item.mesh.positions.as_chunks::<3>().0;
                for &[i0, i1, i2] in item.mesh.indices.as_chunks::<3>().0 {
                    if budget == 0 {
                        break;
                    }
                    let (Some(&p0), Some(&p1), Some(&p2)) = (raw.get(i0), raw.get(i1), raw.get(i2))
                    else {
                        continue;
                    };
                    let a = [p0[0] as f32, p0[1] as f32, p0[2] as f32];
                    let b = [p1[0] as f32, p1[1] as f32, p1[2] as f32];
                    let c = [p2[0] as f32, p2[1] as f32, p2[2] as f32];
                    if i0 < i1 {
                        push_segment_3d(&mut verts, a, b, 0.45, edge_c);
                    }
                    if i1 < i2 {
                        push_segment_3d(&mut verts, b, c, 0.45, edge_c);
                    }
                    if i2 < i0 {
                        push_segment_3d(&mut verts, c, a, 0.45, edge_c);
                    }
                    budget -= 1;
                }
            }
        }

        self.line_count = upload_vbo(device, queue, &mut self.line_vbo, &verts, "solid lines") / 13;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        model: &Model,
        logical_window: [u32; 2],
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        fb_width: u32,
        fb_height: u32,
        scale_factor: f32,
    ) -> Result<bool, String> {
        let Some([vx, vy, vw, vh]) = viewport::viewport_rect_3d(model, logical_window) else {
            return Ok(false);
        };
        if fb_width == 0 || fb_height == 0 || vw <= 1.0 || vh <= 1.0 {
            return Ok(false);
        }
        let [yaw, pitch, zoom] = model.camera;
        if !yaw.is_finite() || !pitch.is_finite() || !zoom.is_finite() || zoom <= 0.0 {
            return Ok(false);
        }

        let (sample_count, use_fxaa) = resolve_aa_mode(model.state["antiAliasing"].as_str());
        self.ensure_pipelines(device, format, sample_count);
        self.ensure_targets(device, fb_width, fb_height, format, sample_count, use_fxaa);
        self.sync_meshes(model, device, queue);
        self.sync_lines(model, device, queue);

        let sf = scale_factor.max(0.5);
        let px = ((vx as f32) * sf).round().max(0.0) as u32;
        let py = ((vy as f32) * sf).round().max(0.0) as u32;
        if px >= fb_width || py >= fb_height {
            return Ok(false);
        }
        let pw = ((vw as f32) * sf).round().max(1.0) as u32;
        let ph = ((vh as f32) * sf).round().max(1.0) as u32;
        let pw = pw.min(fb_width - px);
        let ph = ph.min(fb_height - py);
        if pw == 0 || ph == 0 {
            return Ok(false);
        }

        let (sy, cy) = (yaw as f32).sin_cos();
        let (sp, cp) = (pitch as f32).sin_cos();
        let is_srgb = if format.is_srgb() { 1.0_f32 } else { 0.0_f32 };
        let depth_range = (self.depth_extent * 4.0).max(800.0);
        let uniforms: [f32; 20] = [
            cy,
            sy * sp,
            sy * cp,
            0.0,
            sy,
            -cy * sp,
            -cy * cp,
            0.0,
            0.0,
            -cp,
            sp,
            0.0,
            model.view_center[0] as f32,
            model.view_center[1] as f32,
            (160.0 / zoom) as f32,
            depth_range,
            vw as f32,
            vh as f32,
            is_srgb,
            (self.depth_extent / 3.5).max(40.0),
        ];
        let mut u_bytes = Vec::with_capacity(UNIFORM_BYTES);
        push_f32_bytes(&mut u_bytes, &uniforms);

        let pipes = self.pipelines.as_ref().unwrap();
        let (_, depth_view, _, _, _) = self.depth.as_ref().unwrap();
        queue.write_buffer(&pipes.uniform_buf, 0, &u_bytes);

        let clear_chan = |v: f64| -> f64 {
            if format.is_srgb() {
                v.powf(2.2)
            } else {
                v
            }
        };
        let clear = wgpu::Color {
            r: clear_chan(0x1b as f64 / 255.0),
            g: clear_chan(0x1b as f64 / 255.0),
            b: clear_chan(0x1e as f64 / 255.0),
            a: 1.0,
        };

        let single_sample_dest = if use_fxaa {
            &self.fxaa_color.as_ref().unwrap().1
        } else {
            target
        };
        let (color_view, resolve_target, store_op) = if sample_count > 1 {
            (
                &self.msaa_color.as_ref().unwrap().1,
                Some(single_sample_dest),
                wgpu::StoreOp::Discard,
            )
        } else {
            (single_sample_dest, None, wgpu::StoreOp::Store)
        };

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("solid 3d encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("solid 3d pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color_view,
                    resolve_target,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: store_op,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(px as f32, py as f32, pw as f32, ph as f32, 0.0, 1.0);
            pass.set_scissor_rect(px, py, pw, ph);
            pass.set_bind_group(0, &pipes.bind_group, &[]);

            if self.opaque_count > 0 {
                if let Some((_, buf)) = &self.opaque_vbo {
                    pass.set_pipeline(&pipes.opaque_pipeline);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..self.opaque_count, 0..1);
                }
            }
            if model.state["gridVisible"] == true && sp.abs() > 0.05 {
                pass.set_pipeline(&pipes.grid_pipeline);
                pass.draw(0..6, 0..1);
            }
            if self.line_count > 0 {
                if let Some((_, buf)) = &self.line_vbo {
                    pass.set_pipeline(&pipes.line_pipeline);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..self.line_count, 0..1);
                }
            }
            if self.transparent_count > 0 {
                if let Some((_, buf)) = &self.transparent_vbo {
                    pass.set_pipeline(&pipes.transparent_pipeline);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..self.transparent_count, 0..1);
                }
            }
        }
        if use_fxaa {
            let fxaa_bg = &self.fxaa_color.as_ref().unwrap().2;
            let mut fxaa_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("solid 3d fxaa pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            fxaa_pass.set_viewport(px as f32, py as f32, pw as f32, ph as f32, 0.0, 1.0);
            fxaa_pass.set_scissor_rect(px, py, pw, ph);
            fxaa_pass.set_pipeline(&pipes.fxaa_pipeline);
            fxaa_pass.set_bind_group(0, fxaa_bg, &[]);
            fxaa_pass.draw(0..6, 0..1);
        }
        queue.submit(Some(encoder.finish()));
        Ok(true)
    }
}

pub fn render_window_rgba(model: &Model, width: u32, height: u32) -> Option<(Vec<u8>, usize)> {
    use std::cell::RefCell;
    use std::sync::mpsc;
    use std::time::Duration;

    struct OffscreenGpu {
        ui_renderer: forma::gpu::Renderer,
        gpu_3d: SolidGpu3d,
    }

    fn poll_block<F: std::future::Future>(fut: F) -> F::Output {
        let mut fut = std::pin::pin!(fut);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(val) = fut.as_mut().poll(&mut cx) {
                return val;
            }
            std::thread::yield_now();
        }
    }

    thread_local! {
        static OFFSCREEN: RefCell<Option<OffscreenGpu>> = const { RefCell::new(None) };
    }

    let format = wgpu::TextureFormat::Rgba8Unorm;
    OFFSCREEN.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.is_none() {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
            let adapter = poll_block(instance.request_adapter(&Default::default())).ok()?;
            let ui_renderer = poll_block(forma::gpu::Renderer::new(&adapter, format)).ok()?;
            *guard = Some(OffscreenGpu {
                ui_renderer,
                gpu_3d: SolidGpu3d::default(),
            });
        }
        let ctx = guard.as_mut()?;
        let scene = viewport::window_scene_with_gpu(model, [width, height], true).ok()?;
        let runtime = forma::Runtime::from_scene_ir(&scene.ir).ok()?;

        let target = ctx
            .ui_renderer
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("window snapshot target"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
        let view = target.create_view(&Default::default());

        let drew = ctx
            .gpu_3d
            .draw(
                model,
                [width, height],
                &ctx.ui_renderer.device,
                &ctx.ui_renderer.queue,
                &view,
                format,
                width,
                height,
                1.0,
            )
            .ok()?;
        if drew {
            ctx.ui_renderer
                .draw_overlay(
                    &runtime,
                    &view,
                    forma::gpu::Viewport::new(width, height, 1.0),
                )
                .ok()?;
        } else {
            let fallback_scene =
                viewport::window_scene_with_gpu(model, [width, height], false).ok()?;
            let fallback_rt = forma::Runtime::from_scene_ir(&fallback_scene.ir).ok()?;
            ctx.ui_renderer
                .draw(
                    &fallback_rt,
                    &view,
                    forma::gpu::Viewport::new(width, height, 1.0),
                    true,
                    true,
                )
                .ok()?;
        }

        let row_bytes = (width * 4).div_ceil(256) * 256;
        let buf_size = u64::from(row_bytes) * u64::from(height);
        let staging = ctx
            .ui_renderer
            .device
            .create_buffer(&wgpu::BufferDescriptor {
                label: Some("window snapshot staging"),
                size: buf_size,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        let mut encoder =
            ctx.ui_renderer
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("window snapshot copy"),
                });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row_bytes),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let sub = ctx.ui_renderer.queue.submit(Some(encoder.finish()));
        let (tx, rx) = mpsc::channel();
        staging.map_async(wgpu::MapMode::Read, .., move |res| {
            let _ = tx.send(res);
        });
        let _ = ctx.ui_renderer.device.poll(wgpu::PollType::Wait {
            submission_index: Some(sub),
            timeout: Some(Duration::from_secs(5)),
        });
        rx.recv_timeout(Duration::from_secs(5)).ok()?.ok()?;
        let mapped = staging.get_mapped_range(..).ok()?;
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for row in mapped.chunks_exact(row_bytes as usize) {
            rgba.extend_from_slice(&row[..width as usize * 4]);
        }
        drop(mapped);
        staging.unmap();
        Some((rgba, scene.triangles))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn block_on<F: std::future::Future>(fut: F) -> F::Output {
        let mut fut = std::pin::pin!(fut);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(val) = fut.as_mut().poll(&mut cx) {
                return val;
            }
            std::thread::yield_now();
        }
    }

    #[test]
    fn metal_depth_buffered_3d_underlay_composites_cleanly_under_forma_ui() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let Ok(adapter) = block_on(instance.request_adapter(&Default::default())) else {
            return;
        };
        let format = wgpu::TextureFormat::Bgra8Unorm;
        let mut ui_renderer = block_on(forma::gpu::Renderer::new(&adapter, format)).unwrap();
        let target = ui_renderer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("test swapchain"),
            size: wgpu::Extent3d {
                width: 1440,
                height: 900,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());

        let mut model = Model::new();
        model
            .dispatch(
                "setSource",
                &[json!(
                    "color(\"#4285f4\") difference() { cylinder(h=8, r=35, $fn=64); translate([0,0,-1]) cylinder(h=10, r=24, $fn=64); } for (i=[0:5]) rotate([0,0,i*60]) translate([18,0,0]) cylinder(h=8, r=4, $fn=24);"
                )],
            )
            .unwrap();
        model.dispatch("renderFull", &[]).unwrap();
        assert_eq!(model.part_meshes.len(), 7);
        assert_eq!(model.part_colors.len(), 7);

        let scene = viewport::window_scene_with_gpu(&model, [1440, 900], true).unwrap();
        let runtime = forma::Runtime::from_scene_ir(&scene.ir).unwrap();

        let mut gpu_3d = SolidGpu3d::default();
        for mode in ["off", "msaa2", "msaa4", "fxaa", "msaa4_fxaa"] {
            model.dispatch("setAntiAliasing", &[json!(mode)]).unwrap();
            let drew = gpu_3d
                .draw(
                    &model,
                    [1440, 900],
                    &ui_renderer.device,
                    &ui_renderer.queue,
                    &view,
                    format,
                    1440,
                    900,
                    1.0,
                )
                .unwrap();
            assert!(drew);
            assert!(gpu_3d.opaque_count > 300);
            assert!(gpu_3d.line_count >= 6);

            ui_renderer
                .draw_overlay(&runtime, &view, forma::gpu::Viewport::new(1440, 900, 1.0))
                .unwrap();
            ui_renderer.check_health().unwrap();
        }
    }
}
