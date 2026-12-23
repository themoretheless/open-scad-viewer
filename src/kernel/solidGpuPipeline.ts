// Comments stay out of the shader text: it ships as written.
// - `view` is viewBox x, y, size and the depth range; `screen` is canvas width, height, device pixel ratio.
// - `vs`: the 3D SVG pane maps projectDirectPoint's x' and y' straight to viewBox units (no Y flip; that is 2D-only).
// - `hatch`: stripes eight CSS pixels apart in screen space, so they neither swim nor shrink with zoom.
// - `fs`: same lightness formula as the SVG fallback (directFaceShade), so both displays match.
//   A negative metallic value marks a hatched body, and a faint preview still has to show its stripes.
const SHADER = /* wgsl */ `
struct Uniforms {
  rotation: mat3x3<f32>,
  view: vec4<f32>,
  screen: vec4<f32>,
};
@group(0) @binding(0) var<uniform> u: Uniforms;

struct VertexOut {
  @builtin(position) position: vec4<f32>,
  @location(0) normal: vec3<f32>,
  @location(1) hue: f32,
  @location(2) color: vec3<f32>,
  @location(3) material: vec2<f32>,
  @location(4) opacity: f32,
};

@vertex
fn vs(@location(0) pos: vec3<f32>, @location(1) nrm: vec3<f32>, @location(2) hue: f32, @location(3) color: vec3<f32>, @location(4) material: vec2<f32>, @location(5) opacity: f32) -> VertexOut {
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

@fragment
fn fs(in: VertexOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
  var n = normalize(in.normal);
  if (n.z < 0.0) { n = -n; }
  let lightness = clamp(48.0 + 20.0 * n.z - 15.0 * n.y + 8.0 * n.x, 24.0, 78.0) / 120.0;
  let rgb = select(hsl(in.hue, 0.45, lightness), in.color * lightness / 0.78, in.hue < 0.0);
  if (in.hue < 0.0 && in.material.y >= 0.0 && in.material.x >= 0.0) {
    let base = pow(max(in.color, vec3<f32>(0.0)), vec3<f32>(2.2));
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
    return vec4<f32>(pow(linear/(vec3<f32>(1.0)+linear),vec3<f32>(1.0/2.2))*in.opacity,in.opacity);
  }
  if (in.material.x < 0.0) {
    let marked = hatch(rgb, in.position.xy);
    let opacity = max(in.opacity, select(in.opacity, 0.7, any(marked != rgb)));
    return vec4<f32>(marked*opacity, opacity);
  }
  return vec4<f32>(rgb*in.opacity, in.opacity);
}
`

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
            arrayStride: 13 * 4,
            attributes: [
              { shaderLocation: 0, offset: 0, format: 'float32x3' },
              { shaderLocation: 1, offset: 12, format: 'float32x3' },
              { shaderLocation: 2, offset: 24, format: 'float32' },
              { shaderLocation: 3, offset: 28, format: 'float32x3' },
              { shaderLocation: 4, offset: 40, format: 'float32x2' },
              { shaderLocation: 5, offset: 48, format: 'float32' },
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
