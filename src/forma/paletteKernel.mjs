import bytes from './paletteKernelBytes.mjs'
const encoder = new TextEncoder()
let kernel
function exportsForSolid() {
  return (kernel ??= new WebAssembly.Instance(
    new WebAssembly.Module(Uint8Array.from(atob(bytes), c => c.charCodeAt(0))),
  ).exports)
}
export function scoreField(value, query) {
  const kernel = exportsForSolid()
  const left = encoder.encode(value)
  const right = encoder.encode(query)
  const length = left.length + right.length
  const pointer = kernel.reserve(length)
  const input = new Uint8Array(kernel.memory.buffer, pointer, length)
  input.set(left)
  input.set(right, left.length)
  const score = kernel.rank(left.length)
  return score < 0 ? Infinity : score
}

export function workbenchLayout(input, dims) {
  const kernel = exportsForSolid()
  const flags = Number(input.dockOpen) | (Number(input.sketchPane) << 1) | (Number(input.commandActive) << 2)
  const ptr = kernel.workbench_layout(
    input.width,
    input.height,
    input.split,
    flags,
    dims.dockWidth,
    dims.dockRail,
    dims.commandWidth,
    dims.splitter,
    dims.viewportMin,
    dims.sketchMin,
    dims.stackedMinHeight,
    dims.compactMaxWidth,
  )
  const [dock, sketch, viewport, command, split, stacked, fits] = new Float64Array(kernel.memory.buffer, ptr, 7)
  return { dock, sketch, viewport, command, split, stacked: Boolean(stacked), fits: Boolean(fits) }
}

export function extrusionDistance(plane, offset, geometry, kind) {
  const kernel = exportsForSolid()
  const count = 11 + geometry.length
  const ptr = kernel.reserve_extrusion(count)
  const input = new Float64Array(kernel.memory.buffer, ptr, count)
  input.set(plane.origin, 1)
  input.set(plane.u, 4)
  input.set(plane.v, 7)
  input[10] = offset
  input.set(geometry, 11)
  const error = kernel.extrusion_distance(kind)
  return { error, height: input[0] }
}

export function sketchOutline(shape, a, b) {
  const kernel = exportsForSolid()
  const kind = { rectangle: 0, circle: 1, arc: 2 }[shape]
  if (kind === undefined) throw new Error('Unknown sketch outline')
  const count = [4, 64, 33][kind]
  const ptr = kernel.sketch_outline(kind, a[0], a[1], b[0], b[1])
  const coords = new Float64Array(kernel.memory.buffer, ptr, count * 2)
  return Array.from({ length: count }, (_, i) => [coords[2 * i], coords[2 * i + 1]])
}

export function sampleSketchCurve(curve) {
  if (
    !curve ||
    !['circle', 'arc'].includes(curve.kind) ||
    !Array.isArray(curve.center) ||
    curve.center.length !== 2 ||
    ![...curve.center, curve.radius, curve.start, curve.sweep].every(Number.isFinite)
  ) {
    throw new Error('Invalid circle or arc parameters.')
  }
  const kernel = exportsForSolid()
  const ptr = kernel.sample_sketch_curve(
    ...curve.center,
    curve.radius,
    curve.start,
    curve.sweep,
    Number(curve.kind === 'circle'),
  )
  if (!ptr) throw new Error('Invalid circle or arc parameters.')
  const count = kernel.sketch_point_count()
  const coords = new Float64Array(kernel.memory.buffer, ptr, 2 * count)
  return Array.from({ length: count }, (_, i) => [coords[2 * i], coords[2 * i + 1]])
}

export function sampleSlot(a, b, width) {
  if (
    !Array.isArray(a) ||
    a.length !== 2 ||
    !Array.isArray(b) ||
    b.length !== 2 ||
    ![...a, ...b, width].every(Number.isFinite)
  )
    throw new Error('Invalid slot parameters.')
  const kernel = exportsForSolid()
  const ptr = kernel.sample_slot(a[0], a[1], b[0], b[1], width)
  if (!ptr) throw new Error('Invalid slot centers, width or coordinate range.')
  const count = kernel.sketch_point_count()
  const coords = new Float64Array(kernel.memory.buffer, ptr, 2 * count)
  return Array.from({ length: count }, (_, i) => [coords[2 * i], coords[2 * i + 1]])
}

export function nearestSketchEdge(points, closed, p) {
  const kernel = exportsForSolid()
  const buffer = kernel.reserve_pick_points(points.length)
  const coords = new Float64Array(kernel.memory.buffer, buffer, points.length * 2)
  for (let i = 0; i < points.length; i++) coords.set(points[i], 2 * i)
  const hit = kernel.nearest_sketch_edge(Number(closed), p[0], p[1])
  return hit ? Array.from(new Float64Array(kernel.memory.buffer, hit, 3)) : null
}

export function orbitProjector(yaw, pitch) {
  const wasm = exportsForSolid()
  const basis = wasm.orbit_basis(yaw, pitch)
  const [cy, sy, cp, sp] = new Float64Array(wasm.memory.buffer, basis, 4)
  return p => {
    const x = p[0],
      y = p[1],
      z = p[2] ?? 0
    const horizontal = x * sy - y * cy
    return [x * cy + y * sy, horizontal * sp - z * cp, horizontal * cp + z * sp]
  }
}

export function orbitFaceShade(light) {
  const s = 48 + 20 * light[2] - 15 * light[1] + 8 * light[0]
  return s < 24 ? 24 : s > 78 ? 78 : s
}

export function orbitDrag(yaw, pitch, dx, dy) {
  const wasm = exportsForSolid()
  const ptr = wasm.orbit_drag(yaw, pitch, dx, dy)
  const angles = new Float64Array(wasm.memory.buffer, ptr, 2)
  return { yaw: angles[0], pitch: angles[1] }
}

export function splitAt(position, width) {
  return exportsForSolid().split_at(position, width)
}
export function splitStep(current, direction) {
  return exportsForSolid().split_step(current, direction)
}

export function slotDimensions({ a, b, width }) {
  const centerDistance = exportsForSolid().slot_center_distance(...a, ...b, width)
  return Number.isFinite(centerDistance) ? { length: centerDistance + width, width, centerDistance } : null
}

export function resizeSlot({ a, b, width }, change) {
  const kernel = exportsForSolid()
  const flags = Number(change.length != null) | (Number(change.width != null) << 1)
  const ptr = kernel.resize_slot(...a, ...b, width, change.length ?? 0, change.width ?? 0, flags)
  if (!ptr) return null
  const [x, y, nextWidth] = new Float64Array(kernel.memory.buffer, ptr, 3)
  return { a: [...a], b: [x, y], width: nextWidth }
}

function revolveInput(points) {
  const kernel = exportsForSolid()
  const ptr = kernel.reserve_revolve(points.length)
  const input = new Float64Array(kernel.memory.buffer, ptr, points.length * 2)
  points.forEach((p, i) => {
    input[2 * i] = p[0]
    input[2 * i + 1] = p[1]
  })
  return { kernel, input }
}
export function revolveSide(points, axis, offset) {
  const { kernel } = revolveInput(points)
  return kernel.revolve_profile_side(Number(axis === 'x'), offset)
}
export function radialProfile(points, axis, offset) {
  const { kernel, input } = revolveInput(points)
  kernel.revolve_radial_profile(Number(axis === 'x'), offset)
  return Array.from({ length: points.length }, (_, i) => [input[2 * i], input[2 * i + 1]])
}

export function historyTransition(entries, cursor, operation, previous, retained = 0) {
  const kernel = exportsForSolid()
  const op = { commit: 0, undo: 1, redo: 2, trim: 3 }[operation]
  const ptr = kernel.history_transition(entries.length, cursor, op, retained)
  if (!ptr) return null
  const [nextCursor, length] = new Uint32Array(kernel.memory.buffer, ptr, 2)
  const indices = new Uint32Array(kernel.memory.buffer, ptr + 8, length)
  return { cursor: nextCursor, entries: Array.from(indices, i => (i === entries.length ? previous : entries[i])) }
}

export function validateNewGroup(name, exists) {
  const code = exportsForSolid().group_create_valid(name.length, Number(exists))
  if (code) throw Error(code === 2 ? 'Group already exists.' : 'Invalid object group.')
}

export function moveSceneGroup(objects, selectedIds, target) {
  const selected = new Set(selectedIds)
  const names = [...new Set(['', target, ...objects.map(object => object.group ?? '')])]
  const ids = new Map(names.map((name, i) => [name, i]))
  const wasm = exportsForSolid()
  const n = objects.length
  const ptr = wasm.reserve_group_members(n)
  const buffer = new Uint32Array(wasm.memory.buffer, ptr, n * 2)
  objects.forEach((object, i) => {
    buffer[i] = ids.get(object.group ?? '')
    buffer[n + i] = Number(selected.has(object.id))
  })
  wasm.group_move_members(ids.get(target))
  objects.forEach((object, i) => {
    if (buffer[i]) object.group = names[buffer[i]]
    else delete object.group
  })
}

function withGroupParents(parents, action) {
  const wasm = exportsForSolid()
  const ptr = wasm.reserve_group_members(parents.length)
  new Uint32Array(wasm.memory.buffer, ptr, parents.length).set(parents)
  return action(wasm, ptr)
}

export function validGroupHierarchy(parents) {
  return withGroupParents(parents, wasm => Boolean(wasm.group_hierarchy_valid(parents.length)))
}

export function changeGroupParent(parents, group, parent) {
  return withGroupParents(parents, wasm => Boolean(wasm.group_change_parent(parents.length, group, parent)))
}

export function groupTree(parents, root = 0) {
  return withGroupParents(parents, (wasm, ptr) => {
    const count = wasm.group_tree(parents.length, root)
    const rows = new Uint32Array(wasm.memory.buffer, ptr, count * 2)
    return Array.from({ length: count }, (_, i) => [rows[2 * i], rows[2 * i + 1]])
  })
}

export function materialChannelsValid(metallic, roughness, opacity) {
  const channels = [metallic, roughness, opacity]
  return (
    channels.every(v => v === undefined || typeof v === 'number') &&
    Boolean(exportsForSolid().material_channels_valid(...channels.map(v => (v === undefined ? 0 : v))))
  )
}
export function shadedMaterialColor(color, shade) {
  return (
    '#' +
    exportsForSolid()
      .material_shade(parseInt(color.slice(1), 16), shade)
      .toString(16)
      .padStart(6, '0')
  )
}

export function editSurfaceDirections(ids, directions, toggle) {
  const wasm = exportsForSolid()
  const source = ids.map((_, i) => wasm.surface_section_source(i, ids.length, toggle === null))
  return {
    ids: source.map(i => ids[i]),
    directions: source.map(i => Boolean(wasm.surface_section_direction(Boolean(directions[i]), i === toggle))),
  }
}

/** Longest path step at which a profile turned by `turn` radians in all keeps its walls within `tolerance`. */
export const sweepTwistStep = (turn, length, radius, tolerance) =>
  exportsForSolid().sweep_twist_step(turn, length, radius, tolerance)

export function sweepStationFrames(points, initial, closed, start, end, closeSeam, turn = 0) {
  const wasm = exportsForSolid()
  const ptr = wasm.reserve_sweep_stations(points.length)
  const input = new Float64Array(wasm.memory.buffer, ptr, 9 + points.length * 3)
  input.set(initial)
  if (start) input.set(start, 3)
  if (end) input.set(end, 6)
  for (let i = 0; i < points.length; i++) input.set(points[i], 9 + 3 * i)
  const output = wasm.transport_sweep_stations(
    Number(closed) | (Number(!!start) << 1) | (Number(!!end) << 2) | (Number(!!closeSeam) << 3),
    turn,
  )
  if (!output) throw new Error('Invalid sweep path stations.')
  const data = new Float64Array(wasm.memory.buffer, output, 12 * points.length)
  const vec = i => [data[i], data[i + 1], data[i + 2]]
  return Array.from({ length: points.length }, (_, i) => ({
    origin: vec(12 * i),
    t: vec(12 * i + 3),
    r: vec(12 * i + 6),
    s: vec(12 * i + 9),
  }))
}

export function floorGridSpacing(size, step) {
  const kernel = exportsForSolid()
  const ptr = kernel.floor_grid_spacing(size, step)
  const [fine, opacity] = new Float64Array(kernel.memory.buffer, ptr, 2)
  return { fine, opacity }
}

export function solidDockTransition(open, tab, action, choice) {
  const command = action === 'selectDockTab' ? { scene: 1, props: 2 }[choice] : { toggleDock: 3, closeDock: 4 }[action]
  const state = exportsForSolid().solid_dock_transition(open, tab === 'props', command ?? 0)
  return { open: Boolean(state & 1), tab: state & 2 ? 'props' : 'scene' }
}

export function fitProjectedPoints(points, project) {
  const kernel = exportsForSolid()
  const chunkSize = 256
  const ptr = kernel.fit_points_buffer()
  const buffer = new Float64Array(kernel.memory.buffer, ptr, chunkSize * 2)
  let first = 0
  do {
    const count = Math.min(chunkSize, points.length - first)
    for (let i = 0; i < count; ++i) {
      const [x, y] = project(points[first + i])
      buffer[2 * i] = x
      buffer[2 * i + 1] = y
    }
    kernel.fit_projected_chunk(count, first === 0)
    first += count
  } while (first < points.length)
  return { center: [buffer[0], buffer[1]], size: buffer[2] }
}

export function nearestMeshTriangle(point, camera, mesh) {
  const kernel = exportsForSolid()
  const chunkSize = 256
  const ptr = kernel.pick_triangles_buffer()
  const coords = new Float64Array(kernel.memory.buffer, ptr, chunkSize * 9)
  const triangles = Math.floor(mesh.indices.length / 3)
  let hit = null
  for (let first = 0; first < triangles; first += chunkSize) {
    const count = Math.min(chunkSize, triangles - first)
    for (let i = 0; i < count * 3; ++i) {
      const vertex = mesh.indices[first * 3 + i] * 3
      for (let axis = 0; axis < 3; ++axis) coords[i * 3 + axis] = mesh.positions[vertex + axis]
    }
    const index = kernel.pick_triangles(count, camera.yaw, camera.pitch, point[0], point[1])
    if (index >= 0 && (!hit || coords[0] < hit.distance)) hit = { triangle: first + index, distance: coords[0] }
  }
  return hit
}

export function splitPlaneCorners(axis, distance, positions) {
  const kernel = exportsForSolid()
  const ptr = kernel.split_points_buffer()
  const buffer = new Float64Array(kernel.memory.buffer, ptr, 768)
  let radius = 0
  for (let start = 0; start < positions.length; start += buffer.length) {
    const chunk = positions.subarray
      ? positions.subarray(start, start + buffer.length)
      : positions.slice(start, start + buffer.length)
    buffer.set(chunk)
    radius = Math.max(radius, kernel.split_radius(chunk.length / 3))
  }
  const points = new Float64Array(
    kernel.memory.buffer,
    kernel.split_corners(['x', 'y', 'z'].indexOf(axis), distance, radius),
    12,
  )
  return [0, 3, 6, 9].map(i => Array.from(points.subarray(i, i + 3)))
}

export function updateEdgeSelection(ids, index, append = false, toggle = false) {
  const kernel = exportsForSolid()
  const ptr = kernel.reserve_edge_selection(ids.length)
  new Uint32Array(kernel.memory.buffer, ptr, ids.length).set(ids)
  const count = kernel.update_edge_selection(index, append, toggle)
  return Array.from(new Uint32Array(kernel.memory.buffer, ptr, count))
}

export function choiceIndex(current, first, last, key) {
  return exportsForSolid().choice_index(current, first, last, key)
}

export function pickSubtractOperand(a, b, active, id, extend) {
  const ids = [...a, ...b]
  const index = ids.indexOf(id)
  const kernel = exportsForSolid()
  const ptr = kernel.reserve_subtract_groups(ids.length)
  const input = new Uint32Array(kernel.memory.buffer, ptr, ids.length + 1)
  input[0] = a.length
  ids.forEach((_, i) => {
    input[i + 1] = i
  })
  const count = kernel.pick_subtract_operand(active === 'b', index < 0 ? ids.length : index, extend)
  if (index < 0) ids.push(id)
  const output = new Uint32Array(kernel.memory.buffer, ptr, count + 1)
  const split = output[0] + 1
  return {
    a: Array.from(output.subarray(1, split), i => ids[i]),
    b: Array.from(output.subarray(split), i => ids[i]),
  }
}
