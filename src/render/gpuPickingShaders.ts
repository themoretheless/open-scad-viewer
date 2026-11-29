export const GPU_PICKING_WGSL = /* wgsl */ `
struct PickScene {
  vp: mat4x4f,
  section: vec4f, // xyz: normal, w: offset
  options: vec4f, // x: sectionEnabled (1.0 or 0.0)
};

struct PickObj {
  model: mat4x4f,
  id: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
};

@group(0) @binding(0) var<uniform> sc: PickScene;
@group(1) @binding(0) var<uniform> ob: PickObj;

struct V {
  @builtin(position) p: vec4f,
  @location(0) w: vec3f,
};

@vertex fn vs(@location(0) pos: vec3f) -> V {
  let wp = (ob.model * vec4f(pos, 1.0)).xyz;
  return V(sc.vp * vec4f(wp, 1.0), wp);
}

@fragment fn fs(v: V) -> @location(0) u32 {
  if (sc.options.x > 0.5 && dot(v.w, sc.section.xyz) < sc.section.w) {
    discard;
  }
  return ob.id;
}
`

/**
 * Instanced picking: the model matrix comes from the instance-step record
 * buffer (vertex slot 1, locations 3..6) and the written id is
 * `batch.pickBase + instance_index`, so one draw resolves to the individual
 * instance. Shares the scene group and object-group layout with the
 * per-entity shader.
 */
export const GPU_INSTANCE_PICKING_WGSL = /* wgsl */ `
struct PickScene {
  vp: mat4x4f,
  section: vec4f,
  options: vec4f,
};

struct PickBatch {
  pickBase: u32,
  pad0: u32,
  pad1: u32,
  pad2: u32,
};

@group(0) @binding(0) var<uniform> sc: PickScene;
@group(1) @binding(0) var<uniform> batch: PickBatch;

struct V {
  @builtin(position) p: vec4f,
  @location(0) w: vec3f,
  @location(1) @interpolate(flat) id: u32,
};

@vertex fn vs(@builtin(instance_index) instance: u32, @location(0) pos: vec3f,
  @location(3) m0: vec4f, @location(4) m1: vec4f, @location(5) m2: vec4f, @location(6) m3: vec4f) -> V {
  let wp = (mat4x4f(m0, m1, m2, m3) * vec4f(pos, 1.0)).xyz;
  return V(sc.vp * vec4f(wp, 1.0), wp, batch.pickBase + instance);
}

@fragment fn fs(v: V) -> @location(0) u32 {
  if (sc.options.x > 0.5 && dot(v.w, sc.section.xyz) < sc.section.w) {
    discard;
  }
  return v.id;
}
`

/** Instance-step record stride shared with `InstancedSceneBuffers` (model + color + style). */
export const PICK_INSTANCE_RECORD_BYTES = 96

/** Vertex buffers of the instanced pick pipeline: positions + per-instance model columns. */
export const PICK_INSTANCE_VERTEX_BUFFERS: GPUVertexBufferLayout[] = [
  { arrayStride: 24, attributes: [{ shaderLocation: 0, offset: 0, format: 'float32x3' }] },
  {
    arrayStride: PICK_INSTANCE_RECORD_BYTES,
    stepMode: 'instance',
    attributes: [
      { shaderLocation: 3, offset: 0, format: 'float32x4' },
      { shaderLocation: 4, offset: 16, format: 'float32x4' },
      { shaderLocation: 5, offset: 32, format: 'float32x4' },
      { shaderLocation: 6, offset: 48, format: 'float32x4' },
    ],
  },
]
