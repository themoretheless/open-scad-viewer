/**
 * Lines and square points of a fixed width on the screen. Every instance is
 * one line; a line without length is a point. The size of the viewport in CSS
 * pixels comes in the unused fourth components of `light` and `ambient`.
 */
const partLine = (strength: string) => /* wgsl */ `
struct Scene { vp: mat4x4f, eye: vec4f, light: vec4f, ambient: vec4f, section: vec4f, options: vec4f }
@group(0) @binding(0) var<uniform> sc: Scene;

struct V { @builtin(position) p: vec4f, @location(0) c: vec4f, @location(1) w: vec3f }

@vertex fn vs(
  @builtin(vertex_index) index: u32,
  @location(0) a: vec3f, @location(1) b: vec3f, @location(2) col: vec4f, @location(3) halfWidth: f32,
) -> V {
  var corners = array<vec2f, 6>(vec2f(0, -1), vec2f(1, -1), vec2f(1, 1), vec2f(0, -1), vec2f(1, 1), vec2f(0, 1));
  let corner = corners[index];
  let ca = sc.vp * vec4f(a, 1);
  let cb = sc.vp * vec4f(b, 1);
  if (ca.z < 0.0 && cb.z < 0.0) { return V(vec4f(0, 0, 2, 1), col, a); }
  // Only the part in front of the camera has a place on the screen.
  var start = 0.0;
  var end = 1.0;
  if (ca.z < 0.0) { start = ca.z / (ca.z - cb.z); }
  if (cb.z < 0.0) { end = ca.z / (ca.z - cb.z); }
  let first = mix(ca, cb, start);
  let last = mix(ca, cb, end);
  let halfSize = 0.5 * vec2f(sc.light.w, sc.ambient.w);
  let span = (last.xy / last.w - first.xy / first.w) * halfSize;
  var along = vec2f(1, 0);
  if (dot(span, span) > 1e-8) { along = normalize(span); }
  // Square caps close the joints of a broken line.
  let shift = (along * (corner.x * 2.0 - 1.0) + vec2f(-along.y, along.x) * corner.y) * halfWidth;
  var clip = mix(first, last, corner.x);
  clip = vec4f(clip.xy + shift / halfSize * clip.w, clip.z - (0.00018 + 0.0004 * halfWidth) * clip.w, clip.w);
  return V(clip, col, mix(a, b, mix(start, end, corner.x)));
}

@fragment fn fs(v: V) -> @location(0) vec4f {
  if (sc.options.x > 0.5 && dot(v.w, sc.section.xyz) < sc.section.w) { discard; }
  return vec4f(v.c.rgb, v.c.a * ${strength});
}`

export const PART_LINE_WGSL = partLine('1.0')
/** The same lines where the model hides them. */
export const HIDDEN_PART_LINE_WGSL = partLine('0.3')

/** Both ends, colour and half width of a line. */
export const PART_LINE_FLOATS = 11
