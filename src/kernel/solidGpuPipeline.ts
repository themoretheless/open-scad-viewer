// Comments stay out of the shader text: it ships as written.
// - `view` is viewBox x, y, size and the depth range; `screen` is canvas width, height, device pixel ratio.
// - `vs`: the 3D SVG pane maps projectDirectPoint's x' and y' straight to viewBox units (no Y flip; that is 2D-only).
// - `hatch`: stripes eight CSS pixels apart in screen space, so they neither swim nor shrink with zoom.
// - `fs`: same lightness formula as the SVG fallback (directFaceShade), so both displays match.
//   A negative metallic value marks a hatched body, and a faint preview still has to show its stripes.
// - `screen.w` is 1 while an environment picture lights the scene. Selected and hovered bodies keep their flat hue.
// - `pattern`: brightness of the body colour. A repeat smaller than two pixels fades to its average instead of
//   shimmering; the projection is parallel, so one pixel is equally large everywhere.
// - `environmentAt`: the pictures are flat, so roughness bends the reflection to the normal and dims it.
const SHADER = /* wgsl */ `
struct Uniforms {
  rotation: mat3x3<f32>,
  view: vec4<f32>,
  screen: vec4<f32>,
};
struct Look { corner: vec3<f32>, pattern: f32, turn: vec2<f32>, repeats: f32, layer: f32 };
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var<storage, read> looks: array<Look>;
@group(0) @binding(2) var environment: texture_2d<f32>;
@group(0) @binding(3) var wrapped: sampler;
@group(0) @binding(4) var images: texture_2d_array<f32>;

struct VertexOut {
  @builtin(position) position: vec4<f32>,
  @location(0) normal: vec3<f32>,
  @location(1) hue: f32,
  @location(2) color: vec3<f32>,
  @location(3) material: vec2<f32>,
  @location(4) opacity: f32,
  @location(5) place: vec3<f32>,
  @location(6) facing: vec3<f32>,
  @location(7) @interpolate(flat) look: u32,
};

@vertex
fn vs(@location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) hue: f32, @location(3) color: vec3<f32>, @location(4) material: vec2<f32>, @location(5) opacity: f32, @location(6) look: f32) -> VertexOut {
  let p = u.rotation * pos;
  let svgX = p.x;
  let svgY = p.y;
  let scale = min(u.screen.x, u.screen.y) / u.view.z;
  let offsetX = (u.screen.x - u.view.z * scale) * 0.5;
  let offsetY = (u.screen.y - u.view.z * scale) * 0.5;
  let sx = (svgX - u.view.x) * scale + offsetX;
  let sy = (svgY - u.view.y) * scale + offsetY;
  var out: VertexOut;
  out.position = vec4<f32>(sx / u.screen.x * 2.0 - 1.0, 1.0 - sy / u.screen.y * 2.0, 0.5 - p.z / u.view.w, 1.0);
  out.normal = u.rotation * nrm;
  out.hue = hue;
  out.color = color;
  out.material = material;
  out.opacity = opacity;
  out.place = pos;
  out.facing = nrm;
  out.look = u32(look + 0.5);
  return out;
}

fn hsl(h: f32, s: f32, l: f32) -> vec3<f32> {
  let c = (1.0 - abs(2.0 * l - 1.0)) * s;
  let hp = h / 60.0;
  let x = c * (1.0 - abs(hp % 2.0 - 1.0));
  var rgb = vec3<f32>(0.0);
  if (hp < 1.0) { rgb = vec3<f32>(c, x, 0.0); }
  else if (hp < 2.0) { rgb = vec3<f32>(x, c, 0.0); }
  else if (hp < 3.0) { rgb = vec3<f32>(0.0, c, x); }
  else if (hp < 4.0) { rgb = vec3<f32>(0.0, x, c); }
  else if (hp < 5.0) { rgb = vec3<f32>(x, 0.0, c); }
  else { rgb = vec3<f32>(c, 0.0, x); }
  return rgb + vec3<f32>(l - c * 0.5);
}
fn hatch(rgb: vec3<f32>, pixel: vec2<f32>) -> vec3<f32> {
  let period = 8.0 * max(u.screen.z, 1.0);
  let stripe = fract((pixel.x + pixel.y) / (period * 1.4142));
  return select(rgb, rgb * 0.35, stripe < 0.4);
}

fn noise(p: vec2<f32>) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let s = f * f * (3.0 - 2.0 * f);
  let c = fract(sin(vec4<f32>(dot(i, vec2<f32>(127.1, 311.7)), dot(i + vec2<f32>(1.0, 0.0), vec2<f32>(127.1, 311.7)), dot(i + vec2<f32>(0.0, 1.0), vec2<f32>(127.1, 311.7)), dot(i + vec2<f32>(1.0, 1.0), vec2<f32>(127.1, 311.7)))) * 43758.5453);
  return mix(mix(c.x, c.y, s.x), mix(c.z, c.w, s.x), s.y);
}
fn pattern(look: Look, place: vec3<f32>, facing: vec3<f32>) -> vec3<f32> {
  if (look.pattern < 0.5) { return vec3<f32>(1.0); }
  let d = place - look.corner;
  let p = vec3<f32>(d.x * look.turn.x + d.y * look.turn.y, d.y * look.turn.x - d.x * look.turn.y, d.z) * look.repeats;
  let n = abs(vec3<f32>(facing.x * look.turn.x + facing.y * look.turn.y, facing.y * look.turn.x - facing.x * look.turn.y, facing.z));
  let top = n.z >= max(n.x, n.y);
  let uv = select(select(p.xz, p.yz, n.x >= n.y), p.xy, top);
  if (look.pattern > 6.5) {
    let w = pow(n, vec3<f32>(4.0)) / max(dot(pow(n, vec3<f32>(4.0)), vec3<f32>(1.0)), 0.0001);
    let layer = i32(look.layer);
    return textureSampleLevel(images, wrapped, p.yz * vec2<f32>(1.0, -1.0), layer, 0.0).rgb * w.x
      + textureSampleLevel(images, wrapped, p.xz * vec2<f32>(1.0, -1.0), layer, 0.0).rgb * w.y
      + textureSampleLevel(images, wrapped, p.xy * vec2<f32>(1.0, -1.0), layer, 0.0).rgb * w.z;
  }
  var shade = 1.0;
  var finest = 1.0;
  if (look.pattern < 1.5) {
    let ring = fract(length(vec2<f32>(p.y + 0.35 * noise(vec2<f32>(p.x * 0.35, p.z)), p.z + 2.5)) + 0.25 * noise(p.xy * vec2<f32>(0.4, 2.0)));
    shade = 0.62 + 0.42 * smoothstep(0.0, 0.7, ring) * (1.0 - smoothstep(0.86, 1.0, ring)) + 0.08 * noise(vec2<f32>(p.x * 1.5, (p.y + p.z) * 14.0));
  } else if (look.pattern < 2.5) {
    shade = 0.78 + 0.24 * noise(uv * vec2<f32>(0.6, 12.0)) + 0.12 * noise(uv * vec2<f32>(1.3, 31.0));
    finest = 12.0;
  } else if (look.pattern < 3.5) {
    let t = uv * 4.0;
    let i = floor(t);
    let across = (i.x + i.y) - 4.0 * floor((i.x + i.y) / 4.0) < 1.5;
    shade = select(0.4, 0.8, across) * (0.7 + 0.5 * sin(3.14159265 * select(fract(t.x), fract(t.y), across)));
    finest = 4.0;
  } else if (look.pattern < 4.5) {
    let a = abs(fract(uv.x + uv.y) - 0.5);
    let b = abs(fract(uv.x - uv.y) - 0.5);
    shade = 0.5 + 0.6 * smoothstep(0.0, 0.35, 0.5 - max(a, b));
    finest = 2.0;
  } else if (look.pattern < 5.5) {
    shade = 0.68 + 0.38 * abs(sin(3.14159265 * uv.y));
  } else {
    let i = floor(uv);
    shade = select(0.5, 1.05, (i.x + i.y) - 2.0 * floor((i.x + i.y) / 2.0) < 0.5);
  }
  let pixel = u.view.z / min(u.screen.x, u.screen.y) * look.repeats * finest;
  return vec3<f32>(mix(shade, 0.85, clamp(pixel * 2.0 - 0.5, 0.0, 1.0)));
}
fn environmentAt(view: vec3<f32>) -> vec3<f32> {
  let d = normalize(transpose(u.rotation) * view);
  let azimuth = select(atan2(d.y, d.x), 0.0, abs(d.x) + abs(d.y) < 0.000001);
  return textureSampleLevel(environment, wrapped, vec2<f32>(azimuth / 6.2831853 + 0.5, clamp(acos(clamp(d.z, -1.0, 1.0)) / 3.14159265, 0.002, 0.998)), 0.0).rgb;
}
fn surroundings(n: vec3<f32>) -> vec3<f32> {
  let t = normalize(cross(select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n.y) > 0.9), n));
  let b = cross(n, t);
  return (environmentAt(n) + environmentAt(n + t * 0.55) + environmentAt(n - t * 0.55) + environmentAt(n + b * 0.55) + environmentAt(n - b * 0.55)) * 0.2;
}
fn developed(linear: vec3<f32>, opacity: f32) -> vec4<f32> {
  return vec4<f32>(pow(linear / (vec3<f32>(1.0) + linear), vec3<f32>(1.0 / 2.2)) * opacity, opacity);
}

@fragment
fn fs(in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
  var n = normalize(in.normal);
  if (n.z < 0.0) { n = -n; }
  let lightness = clamp(48.0 + 20.0 * n.z - 15.0 * n.y + 8.0 * n.x, 24.0, 78.0) / 120.0;
  let paint = pattern(looks[in.look], in.place, in.facing);
  let rgb = select(hsl(in.hue, 0.45, lightness), in.color * lightness / 0.78, in.hue < 0.0) * paint;
  if (u.screen.w > 0.5 && in.material.x >= 0.0 && (in.hue < 0.0 || in.hue == 220.0)) {
    let base = pow(max(select(in.color, hsl(220.0, 0.45, 0.5), in.hue >= 0.0) * paint, vec3<f32>(0.0)), vec3<f32>(2.2));
    let metallic = clamp(in.material.x, 0.0, 1.0);
    let rough = select(0.5, clamp(in.material.y, 0.04, 1.0), in.material.y >= 0.0);
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let fresnel = f0 + (vec3<f32>(1.0) - f0) * pow(1.0 - max(n.z, 0.0), 5.0);
    let mirrored = normalize(mix(reflect(vec3<f32>(0.0, 0.0, -1.0), n), n, rough * rough));
    let around = surroundings(n);
    let gloss = pow(1.0 - rough, 2.0);
    let specular = mix(around, environmentAt(mirrored), gloss) * fresnel;
    return developed((around * base * (vec3<f32>(1.0) - fresnel) * (1.0 - metallic) + specular) * 1.6, in.opacity);
  }
  if (in.hue < 0.0 && in.material.y >= 0.0 && in.material.x >= 0.0) {
    let base = pow(max(in.color * paint, vec3<f32>(0.0)), vec3<f32>(2.2));
    let metallic = clamp(in.material.x, 0.0, 1.0);
    let rough = clamp(in.material.y, 0.04, 1.0);
    let v = vec3<f32>(0.0, 0.0, 1.0);
    let l = normalize(vec3<f32>(-0.4, -0.6, 1.0));
    let h = normalize(v+l);
    let nv = max(dot(n,v), 0.001);
    let nl = max(dot(n,l), 0.0);
    let nh = max(dot(n,h), 0.0);
    let a2 = pow(rough, 4.0);
    let denom = nh*nh*(a2-1.0)+1.0;
    let distribution = a2 / max(3.14159265*denom*denom, 0.000001);
    let k = (rough+1.0)*(rough+1.0)/8.0;
    let geometry = nv/(nv*(1.0-k)+k) * nl/(nl*(1.0-k)+k);
    let f0 = mix(vec3<f32>(0.04), base, metallic);
    let fresnel = f0+(vec3<f32>(1.0)-f0)*pow(1.0-max(dot(h,v),0.0),5.0);
    let specular = distribution*geometry*fresnel/max(4.0*nv*nl,0.0001);
    let diffuse = (vec3<f32>(1.0)-fresnel)*(1.0-metallic)*base/3.14159265;
    let linear = (diffuse+specular)*nl*2.5 + base*0.12;
    return developed(linear, in.opacity);
  }
  if (in.material.x < 0.0) {
    let marked = hatch(rgb, in.position.xy);
    let opacity = max(in.opacity, select(in.opacity, 0.7, any(marked != rgb)));
    return vec4<f32>(marked*opacity, opacity);
  }
  return vec4<f32>(rgb*in.opacity, in.opacity);
}
`

/** Position, normal, hue, colour, metallic, roughness, opacity and the number of the look. */
export const SOLID_VERTEX_FLOATS = 14

export function solidGpuPipelineFactory(device: GPUDevice, format: GPUTextureFormat) {
  const module = device.createShaderModule({ code: SHADER })
  return (transparent: boolean, sampleCount: 1 | 4 = 1) =>
    device.createRenderPipeline({
      layout: 'auto',
      vertex: {
        module,
        entryPoint: 'vs',
        buffers: [
          {
            arrayStride: SOLID_VERTEX_FLOATS * 4,
            attributes: [
              { shaderLocation: 0, offset: 0, format: 'float32x3' },
              { shaderLocation: 1, offset: 12, format: 'float32x3' },
              { shaderLocation: 2, offset: 24, format: 'float32' },
              { shaderLocation: 3, offset: 28, format: 'float32x3' },
              { shaderLocation: 4, offset: 40, format: 'float32x2' },
              { shaderLocation: 5, offset: 48, format: 'float32' },
              { shaderLocation: 6, offset: 52, format: 'float32' },
            ],
          },
        ],
      },
      fragment: {
        module,
        entryPoint: 'fs',
        targets: [
          {
            format,
            ...(transparent
              ? {
                  blend: {
                    color: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha', operation: 'add' },
                    alpha: { srcFactor: 'one', dstFactor: 'one-minus-src-alpha', operation: 'add' },
                  } as GPUBlendState,
                }
              : {}),
          },
        ],
      },
      primitive: { topology: 'triangle-list', cullMode: 'none' },
      depthStencil: { format: 'depth24plus', depthWriteEnabled: !transparent, depthCompare: 'less' },
      ...(sampleCount > 1 ? { multisample: { count: sampleCount } } : {}),
    })
}
