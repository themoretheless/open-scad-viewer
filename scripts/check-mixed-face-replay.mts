// Input is emitted by crossing_ss_bridge_input mixed-face-contours.
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {encodeBinary} from '../src/core/valueBinaryCodec.ts'
import {decodePacked, writeLinear} from '../src/kernel/wasmHost.ts'

const [wasmPath, fixturePath, nativeReplyPath] = process.argv.slice(2)
const {instance} = await WebAssembly.instantiate(readFileSync(wasmPath), {})
const wasm = instance.exports as unknown as {
  memory: WebAssembly.Memory
  abi_alloc(size: number): number
  abi_free(pointer: number, size: number): void
  abi_request(op: number, pointer: number, size: number): bigint
}
function request(value: unknown): any {
  const data = encodeBinary(value)
  const ptr = writeLinear(wasm.memory, wasm.abi_alloc, data)
  try {
    return decodePacked(wasm.memory, wasm.abi_free, wasm.abi_request(0, ptr, data.length))
  } finally {
    wasm.abi_free(ptr, data.length)
  }
}
const input = JSON.parse(readFileSync(fixturePath, 'utf8'))
if (input.representation === 'singularArcNetwork' || input.op === 'brep_shared_singular_face_cycles') {
  const r = request(input)
  assert.equal(r.ok,true,JSON.stringify(r.error))
  assert.deepEqual(JSON.parse(JSON.stringify(r)),JSON.parse(readFileSync(nativeReplyPath,'utf8')))
  if (input.representation === 'singularArcNetwork') {
    const [network]=r.value.networks
    assert(network.heightGapIsDiameterLineTimesCircle)
    assert.equal(network.edges.length,7)
    assert.equal(network.vertices.length,6)
  } else {
    const v=r.value
    assert.equal(v.intersectionSectors.length,v.cycles.length)
    assert.equal(v.projectedSectorWitnesses.length,v.cycles.length)
    assert.deepEqual(v.cycles.flat().sort((a:number,b:number)=>a-b),
      v.successor.map((_:unknown,i:number)=>i))
    assert(v.intersectionSectors.some(Boolean))
    assert(v.intersectionSectors.includes(false))
    if (input.sewIntersection) {
      const model = v.sewnModel
      assert.equal(model.shells.length, 4)
      const edgeUses = model.edges.map(() => [] as number[])
      for (const shell of model.shells) {
        assert(shell.closed)
        for (const use of shell.faces) {
          const face = model.faces[use.face]
          for (const wire of [face.outer, ...face.holes]) {
            for (const co of model.loops[wire].coedges) {
              edgeUses[co.edge].push(co.reversed === use.reversed ? 1 : -1)
            }
          }
        }
      }
      for (const uses of edgeUses) assert.deepEqual(uses.sort(), [-1, 1])
      if (input.volumeErrorMm3) {
        const flux = v.signedShellFlux
        assert.equal(flux.length, model.shells.length)
        let low = 0, high = 0
        for (const {accurate, bounds: [lo, hi]} of flux) {
          assert(accurate && lo > 0 && hi >= lo)
          low += lo
          high += hi
        }
        const exact = 2 * 18195 / 32768 // The saddle shear has unit Jacobian.
        assert(low <= exact && exact <= high && high - low <= input.volumeErrorMm3)
      }
    }
  }
  console.log('Verified saddle network response against the native result.')
  process.exit(0)
}
if (input.op === 'brep_boolean_from_models' && input.representation === 'mixedTrim') {
  const first = request(input)
  assert.equal(first.ok, true, JSON.stringify(first.error))
  const canonical = (value: unknown) => JSON.parse(JSON.stringify(value))
  if (nativeReplyPath) assert.deepEqual(canonical(first), JSON.parse(readFileSync(nativeReplyPath,'utf8')))
  const {shell, volumeBoundsMm3: [lo, hi]} = first.value
  if (input.operation !== 'intersection') {
    const graphDifference = first.value.operandOrder[0] === 0
    const characteristics: number[] = []
    const xor = input.operation === 'xor'
    const union = input.operation === 'union'
    assert.equal(shell.components.length, xor ? 4 : 2)
    assert.deepEqual(shell.components.flat().sort((a:number,b:number)=>a-b),
      shell.faces.map((_:unknown,i:number)=>i))
    for (const component of shell.components) {
      const vertices = new Set<string>()
      const curves = new Map<string, string[][]>()
      let faceEuler = 0
      for (const index of component) {
        const face = shell.faces[index]
        faceEuler += 2 - face.loops.length
        for (const walk of face.loops) for (const [i,edge] of walk.entries()) {
          assert.deepEqual(edge.ends[1],walk[(i+1)%walk.length].ends[0])
          const ends = edge.ends.map((v:unknown) => JSON.stringify(v))
          for (const vertex of ends) vertices.add(vertex)
          const key = JSON.stringify([edge.curve,[...ends].sort()])
          curves.set(key,[...(curves.get(key) ?? []),ends])
        }
      }
      for (const pair of curves.values()) {
        assert.equal(pair.length,2)
        assert.deepEqual(pair[0],[...pair[1]].reverse())
      }
      characteristics.push(vertices.size - curves.size + faceEuler)
    }
    assert.deepEqual(characteristics.sort(),xor ? [0,2,2,2] : union ? [2,2] : graphDifference ? [0,2] : [2,2])
    const minuend = union || xor ? 49077/160+9 : graphDifference ? 49077/160 : 9
    const factor = xor ? 2 : 1
    assert(minuend-factor*7.13559 <= lo && lo <= minuend-factor*7.12625 && minuend-factor*7.12625 <= hi && hi <= minuend-factor*7.11689)
    assert(hi-lo <= input.volumeErrorMm3)
    const replay = request({op:'brep_read_mixed_trim',model:canonical(first.value)})
    assert.deepEqual(canonical(replay),canonical(first))
    if (union) {
      assert.equal(shell.bodies.length,1)
      const [{outer,cavities}] = shell.bodies
      assert.equal(shell.components[outer].length,19)
      assert.equal(cavities.length,1)
      assert.equal(shell.components[cavities[0]].length,2)
      assert.notEqual(outer,cavities[0])
    }
    if (union || xor) {
      const reverse = request({...input,a:input.b,b:input.a})
      assert.equal(reverse.ok,true,JSON.stringify(reverse.error))
      assert.deepEqual(reverse.value.shell,shell)
      assert.deepEqual(reverse.value.volumeBoundsMm3,[lo,hi])
    }
    console.log('Verified',input.operation,'components, total volume and replay.')
    process.exit(0)
  }
  assert.equal(shell.faces.length, 7)
  assert.equal(shell.vertices - shell.edges + shell.faces.reduce(
    (sum: number, face: {loops: unknown[]}) => sum + 2 - face.loops.length, 0), 0)
  const uses = new Map<string, {face: number, ends: string[]}[]>()
  const vertices = new Set<string>()
  for (const [faceIndex, face] of shell.faces.entries()) {
    for (const walk of face.loops) {
      for (const [i, edge] of walk.entries()) {
        assert.deepEqual(edge.ends[1], walk[(i+1) % walk.length].ends[0])
        const ends = edge.ends.map((v: object) => JSON.stringify(v))
        ends.forEach((v: string) => vertices.add(v))
        const key = JSON.stringify([edge.curve, [...ends].sort()])
        const list = uses.get(key) ?? []
        list.push({face:faceIndex, ends})
        uses.set(key, list)
      }
    }
  }
  assert.equal(vertices.size, shell.vertices)
  assert.equal(uses.size, shell.edges)
  for (const pair of uses.values()) {
    assert.equal(pair.length, 2)
    assert.notEqual(pair[0].face, pair[1].face)
    assert.deepEqual(pair[0].ends, [...pair[1].ends].reverse())
  }
  assert(7.11689 <= lo && lo <= 7.12625 && 7.12625 <= hi && hi <= 7.13559)
  assert(hi - lo <= input.volumeErrorMm3)
  const saved = canonical(first.value)
  assert.deepEqual(canonical(request({op:'brep_read_mixed_trim',model:saved})), canonical(first))
  const damaged = canonical(saved)
  damaged.shell.faces[0].loops[0][0].ends.reverse()
  assert.equal(request({op:'brep_read_mixed_trim',model:damaged}).ok, false)
  const swapped = request({...input, a: input.b, b: input.a})
  assert.equal(swapped.ok, true, JSON.stringify(swapped.error))
  assert.deepEqual(swapped.value.shell, shell)
  assert.deepEqual(swapped.value.volumeBoundsMm3, [lo, hi])
  assert.deepEqual(swapped.value.operandOrder, [...first.value.operandOrder].reverse())
  if (process.argv.includes('--stock')) {
    const clipped = (operation: string, min: number[], max: number[]) => {
      const reply = request({op:'brep_algebraic_trim_boolean_box', model:saved,
        operation, min, max, volumeErrorMm3:input.volumeErrorMm3})
      assert.equal(reply.ok, true, JSON.stringify(reply.error))
      return reply.value.bodies
    }
    const cut = clipped('intersection', [-1,-1,-0.5], [4,4,1])
    const subtraction = clipped('difference', [-1,-1,-2], [4,4,-0.5])
    assert.equal(cut.length, 1)
    assert.deepEqual(subtraction, cut)
    const [lower, upper] = cut[0].volumeBoundsMm3
    assert(3.41998 <= lower && lower <= 3.42989 && 3.42989 <= upper && upper <= 3.43976)
    assert(upper - lower <= input.volumeErrorMm3)
    const reopened = request({op:'brep_read_mixed_trim',model:cut[0].model})
    assert.equal(reopened.ok, true, JSON.stringify(reopened.error))
    assert.deepEqual(reopened.value, cut[0].model)
    console.log('Verified a second stock cut, equivalent subtraction and readmission.')
  }
  console.log('Verified mixed intersection shell, volume, source replay and reversed operands.')
  process.exit(0)
}
if (input.op === 'brep_mixed_wall_partition') {
  const response = request(input)
  assert.equal(response.ok, true, JSON.stringify(response.error))
  const {walls} = response.value
  assert.equal(walls.length, 2)
  assert.notEqual(walls[0].face, walls[1].face)
  for (const wall of walls) {
    assert.equal(wall.crossings.length, 2)
    assert.equal(wall.insideSourceFace.filter(Boolean).length, 1)
    assert.equal(wall.loops.length, 2)
    for (const walk of wall.loops) {
      assert.equal(walk.length, 4)
      assert.equal(walk.filter((e: {operand: number}) => e.operand === 0).length, 1)
      for (let i = 0; i < walk.length; i++) {
        assert.deepEqual(walk[i].nodes[1], walk[(i+1)%walk.length].nodes[0])
      }
    }
    const selected = wall.loops[wall.insideSourceFace.indexOf(true)]
    for (const edge of selected) for (const n of edge.nodes) {
      if ('vertex' in n) assert.equal(input.target.vertices[n.vertex].point[0], 3)
    }
  }
  if (input.oppositeCap) {
    const cap = response.value.oppositeCap
    assert.equal(cap.face, 0)
    assert.equal(cap.holeInRim, cap.retainedRim)
    assert.equal(cap.retainDisk, false)
    assert.deepEqual([...cap.arcEnds].sort(), [0,1])
    assert(cap.oval.length >= 2)
    for (const edge of cap.oval) {
      assert.equal(edge.uv.length, 4)
      assert(edge.world[2][0] <= -1 && edge.world[2][1] >= -1)
    }
  }
  if (nativeReplyPath) {
    assert.deepEqual(JSON.parse(JSON.stringify(response)), JSON.parse(readFileSync(nativeReplyPath,'utf8')))
  }
  console.log('Verified both wall partitions and material selection.')
  process.exit(0)
}
if (input.op === 'brep_mixed_annular_component') {
  const response = request(input)
  assert.equal(response.ok, true, JSON.stringify(response.error))
  if (nativeReplyPath) {
    const native = JSON.parse(readFileSync(nativeReplyPath, 'utf8'))
    assert.equal(native.ok, true, JSON.stringify(native.error))
    assert.deepEqual(JSON.parse(JSON.stringify(response.value)), native.value)
  }
  const {edges, faces, loops, shellFaces, closed, capFaces, signedFluxBounds: [lo, hi]} = response.value
  assert.equal(closed, true)
  assert.deepEqual(capFaces, [1, 0])
  assert.equal(faces.length, 3)
  assert.deepEqual(faces.map((f: {holes: number[]}) => f.holes.length), [0, 0, 1])
  const incidence = edges.map(() => [0, 0])
  for (const use of shellFaces) {
    const face = faces[use.face]
    for (const index of [face.outer, ...face.holes]) {
      for (const c of loops[index]) incidence[c.edge][Number(c.reversed !== use.reversed)]++
    }
  }
  for (const counts of incidence) assert.deepEqual(counts, [1, 1])
  assert(lo > 0 && lo <= 0.417924 && hi >= 0.417924 && hi - lo < 0.15)
  console.log(JSON.stringify({edgeCount: edges.length, signedFluxBounds: [lo, hi]}))
  process.exit(0)
}
const saved = request({...input, saveArrangement: true})
assert.equal(saved.ok, true, JSON.stringify(saved.error))
const arrangement = JSON.parse(JSON.stringify(saved.value.arrangement))
const uv = [[0.08, 0.35, 0.6875], [0.92, 0.65, 0.3125]].map(xs => xs.map(x => [x, 0.53125]))
const query = {op: input.op, representation: 'mixedFaceMembership', arrangement, uv}
const restored = request(query)
assert.equal(restored.ok, true, JSON.stringify(restored.error))
assert.deepEqual(restored.value.daughters, [[1, 0, 2], [0, 1, 2]])
arrangement.supports[0].daughters[0].holes = []
const corrupt = request(query)
assert.equal(corrupt.ok, false)
assert.match(corrupt.error.message, /disagree with the replayed arrangement/)
console.log('Restored both faces, classified six UV witnesses, rejected a deleted hole.')
