import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { encodeBinary, decodeBinary } from '../src/core/valueBinaryCodec.ts'

const [wasmPath, inputPath, fixture, chartVariant] = process.argv.slice(2)
const request = JSON.parse(readFileSync(inputPath, 'utf8'))
if (fixture === 'steinmetz-unequal-material') request.volumeErrorMm3 = 0.005
const sharedStock = fixture === 'shared-stock' || fixture === 'saddle-shared-stock'
const halfCylinder = fixture === 'half-cylinder' || fixture === 'half-cylinder-shifted'
if (chartVariant !== undefined && !sharedStock && !halfCylinder) {
  assert.equal(fixture, 'ruled-roof-crossed')
  assert.equal(chartVariant, '--reversed-cap-chart')
  request.plane.controlPoints.reverse()
  request.plane.weights.reverse()
  request.plane.knotsU = [2, 2, 5, 5]
  request.plane.knotsV = [-3, -3, 7, 7]
}
const module = await WebAssembly.compile(readFileSync(wasmPath))
assert.deepEqual(WebAssembly.Module.imports(module), [])
const { exports } = await WebAssembly.instantiate(module, {})
const wasm = exports as unknown as {
  memory: WebAssembly.Memory
  abi_alloc(length: number): number
  abi_request(op: number, ptr: number, length: number): bigint
  abi_free(ptr: number, length: number): void
}
function call(payload: unknown) {
  const input = encodeBinary(payload)
  const ptr = wasm.abi_alloc(input.length)
  try {
    new Uint8Array(wasm.memory.buffer, ptr, input.length).set(input)
    const packed = wasm.abi_request(0, ptr, input.length)
    const start = Number(packed & 0xffffffffn), length = Number(packed >> 32n)
    assert(start && length)
    try {
      const reply = decodeBinary(new Uint8Array(wasm.memory.buffer, start, length)) as ReturnType<typeof JSON.parse>
      return reply
    } finally { wasm.abi_free(start, length) }
  } finally { wasm.abi_free(ptr, input.length) }
}
const reply = call(request)
assert(reply.ok, JSON.stringify(reply.error))
if ((sharedStock || halfCylinder) && chartVariant) {
  assert.deepEqual(JSON.parse(JSON.stringify(reply)), JSON.parse(readFileSync(chartVariant, 'utf8')))
}
checkResult(reply.value)

function checkResult(value: ReturnType<typeof JSON.parse>) {
  if (halfCylinder) {
    assert.equal(value.bodies.length, 1)
    assert.equal(value.shells.length, 1)
    assert.equal(value.shells[value.bodies[0].outerShell].closed, true)
    assert.deepEqual(value.bodies[0].innerShells, [])
    const sign = request.operation === 'intersection' ? 1 : -1
    assert(['intersection', 'difference'].includes(request.operation))
    const coordinates = value.vertices.map((v: {point: number[]}) => sign * v.point[0])
    assert(coordinates.length > 0 && coordinates.every((x: number) => x >= -1e-10))
    return
  }
  if (fixture === 'mixed-open-closed' || fixture === 'mixed-open-closed-rational') {
    const xScale = fixture === 'mixed-open-closed-rational' ? 3 : 1
    assert.equal(value.coversEntireSurfaces, true)
    assert.equal(value.open.length, 1)
    assert.equal(value.closed.length, 1)
    assert(value.closed[0].charts.length > 1)
    assert.deepEqual(value.open[0].endpoints, [value.open[0].stations[0], value.open[0].stations.at(-1)])
    assert.deepEqual(value.open[0].stations.map((p: {fraction: number}) => p.fraction), request.stations)
    for (const station of value.open[0].stations) {
      const y = 3 * station.fraction
      const expected = [(0.5 + y * (3 - y) / 32) / 3, station.fraction]
      const world = [xScale * 3 * expected[0], y, 0]
      assert(station.worldBounds.every(([lo, hi]: number[], k: number) =>
        lo <= world[k] && world[k] <= hi && hi - lo < 1e-10))
      for (const chart of [station.firstUv, station.secondUv]) {
        for (const [k, pair] of chart.entries()) {
          const [lo, hi] = pair.map((r: string) => {
            const [n, d = '1'] = r.split('/')
            return Number(n) / Number(d)
          })
          assert(lo <= expected[k] && expected[k] <= hi && hi - lo < 1e-12)
        }
      }
    }
    type Chart = {firstUv: number[][]; secondUv: number[][]; worldBounds: number[][]}
    for (const [x, y] of [[1.5, 1.5], [2.5, 1.5], [2, 1], [2, 2]]) {
      const world = [xScale * x, y, 0]
      assert(value.closed[0].charts.some((chart: Chart) => {
        const coversWorld = chart.worldBounds.every(([lo, hi], k) => lo <= world[k] && world[k] <= hi)
        return coversWorld && [chart.firstUv, chart.secondUv].every(([u, v]) =>
          u[0] <= x / 3 && x / 3 <= u[1] && v[0] <= y / 3 && y / 3 <= v[1])
      }))
    }
    if (request.orderedContours) {
      const {ports, edges} = value.closed[0].contour
      assert.equal(edges.length, ports.length)
      assert(edges.length >= 2)
      for (const [i, edge] of edges.entries()) {
        assert.equal(edge.start, i)
        assert.equal(edge.end, (i + 1) % ports.length)
        assert(edge.clock >= 0 && edge.clock < 4)
        const bounds = (port: number) => [...ports[port].firstUv, ...ports[port].secondUv][edge.clock]
        const [a, b] = [bounds(edge.start), bounds(edge.end)]
        assert(edge.forward ? a[1] < b[0] : b[1] < a[0])
      }
    }
    console.log('verified curved open branch and closed oval in both UV charts')
    return
  }
  if (fixture === 'sew-cylinder') {
    assert.equal(value.bodies.length, 1)
    assert.equal(value.faces.length, 3)
    assert.equal(value.shells.length, 1)
    assert.equal(value.shells[0].closed, true)
    const incidence = new Map<number, {face: number, reversed: boolean}[]>()
    for (const use of value.shells[0].faces) {
      const face = value.faces[use.face]
      for (const c of value.loops[face.outer].coedges) {
        const uses = incidence.get(c.edge) ?? []
        uses.push({face: use.face, reversed: c.reversed !== use.reversed})
        incidence.set(c.edge, uses)
      }
    }
    assert.equal(incidence.size, 3)
    let seams = 0
    for (const uses of incidence.values()) {
      assert.equal(uses.length, 2)
      assert.notEqual(uses[0].reversed, uses[1].reversed)
      if (uses[0].face === uses[1].face) seams++
    }
    assert.equal(seams, 1)
    const missingCap = call({...request, patches: request.patches.slice(0, 2)})
    assert.equal(missingCap.ok, false)
    console.log('sewn periodic cylinder accepted, missing cap rejected')
    return
  }
  if (fixture === 'reuse-two-hole-prism') {
    const first = call({...request, materializeNurbs: true, volumeErrorMm3: 0.01})
    assert(first.ok, JSON.stringify(first.error))
    const plane = structuredClone(request.plane)
    for (const row of plane.controlPoints) for (const point of row) point[2] = 0.5
    const a = first.value.nurbsModel
    const second = call({...request, source: a, plane, above: false, materializeNurbs: true, volumeErrorMm3: 0.01})
    assert(second.ok, JSON.stringify(second.error))
    const [lo, hi] = second.value.totalVolumeBoundsMm3
    assert(lo <= 5.75 && 5.75 <= hi && hi-lo <= 0.01)
    const result = call({op: 'brep_nurbs_boolean', operation: 'intersection', a, b: second.value.nurbsModel})
    assert(result.ok, JSON.stringify(result.error))
    assert.equal(result.value.bodies.length, 1)
    assert.equal(result.value.faces.filter((f: {holes: number[]}) => f.holes.length === 2).length, 2)
    console.log('reused two NURBS cut results with two retained holes')
    return
  }
  if (fixture === 'legacy-two-hole-prism') {
    assert.equal(value.topology.bodies.length, 1)
    assert.deepEqual(value.cycleStarts, [0, 4, 8])
    for (const face of value.source.faces) {
      if (face.holes.length) assert.deepEqual(face.surface.knotsU, [0, 0, 5, 5])
    }
    const replay = call({...request, source: value.source, above: false})
    assert(replay.ok, JSON.stringify(replay.error))
    assert.equal(replay.value.topology.bodies.length, 1)
    const bad = structuredClone(request)
    const wire = bad.source.faces.find((f: {holes:number[]}) => f.holes.length).holes[0]
    bad.source.loops[wire].coedges[0].pcurve.controlPoints[0][0] += 1e-12
    assert.equal(call(bad).ok, false)
    console.log('legacy prism: recovered Cartesian caps, replayed cut, rejected edited pcurve')
    return
  }
  if (fixture === 'two-hole-prism' || fixture === 'two-hole-prism-volume') {
    for (const above of [true, false]) {
      const measure = fixture === 'two-hole-prism-volume'
      const result = call(measure ? {...request, above, volumeErrorMm3: 0.01} : {...request, above})
      assert(result.ok, JSON.stringify(result.error))
      if (measure) {
        const [lo, hi] = result.value.totalVolumeBoundsMm3
        const expected = above ? 17.25 : 5.75
        assert(lo <= expected && expected <= hi && hi-lo <= 0.01)
      }
      const {topology, cycleStarts, arcs} = result.value
      assert.deepEqual(cycleStarts, [0, 4, 8])
      assert.equal(arcs.length, 12)
      assert.equal(topology.bodies.length, 1)
      assert.equal(topology.shells.length, 1)
      assert(topology.shells[0].closed)
      assert.equal(topology.faces.filter((f: {holes: number[]}) => f.holes.length === 2).length, 2)
    }
    console.log('two-hole prism: closed upper and lower bodies, two holes in both caps')
    return
  }
  if (fixture === 'ruled-roof-crossed') {
    const plane = structuredClone(request.plane)
    for (const row of plane.controlPoints) {
      for (const p of row) [p[0],p[1],p[2]] = [0.1,p[0],2*p[1]]
    }
    // Integrate one roof lobe using lower and upper sums of its increasing section area.
    const area = (y: number) => {
      const k = 0.75 + y/8, t = (1-Math.sqrt(1-4*k/5))/2
      return k*t - 2.5*t*t + 5*t*t*t/3
    }
    let lobeLower = 0
    for (let i = 0; i < 1024; i++) lobeLower += area(i/1024)/1024
    const lobeUpper = lobeLower + (area(1)-area(0))/1024
    for (const above of [false, true]) {
      const r = call({op:'brep_clip_ruled_plane_region',region:value,plane,above,volumeErrorMm3:0.003, volumeSplitLevel: above ? 0.5 : 0.05})
      assert(r.ok, JSON.stringify(r.error))
      const {topology,commonLineSegments,totalVolumeBoundsMm3:[lo,hi]} = r.value
      assert.equal(topology.bodies.length,above ? 2 : 1)
      assert.equal(commonLineSegments.length,1)
      assert.equal(topology.shells.length, topology.bodies.length)
      const seen = new Set<number>()
      for (const shell of topology.shells) {
        assert(shell.closed)
        const uses = new Map<number, boolean[]>()
        for (const use of shell.faces) {
          const face = topology.faces[use.face]
          for (const loop of [face.outer, ...face.holes]) {
            for (const c of topology.loops[loop].coedges) {
              const signs = uses.get(c.edge) ?? []
              signs.push(c.reversed !== use.reversed)
              uses.set(c.edge, signs)
            }
          }
        }
        for (const [edge, signs] of uses) {
          assert.deepEqual(signs.sort(), [false, true])
          assert(!seen.has(edge))
          seen.add(edge)
        }
      }
      assert.equal(seen.size, topology.edges.length)
      assert.equal(topology.edges.filter((e: {curve:object})=>Object.hasOwn(e.curve,'commonLine')).length,1)
      const traces = r.value.clippedTraces
      const sectionEdges = topology.edges.filter((e: {curve:object}) => Object.hasOwn(e.curve, 'sectionArc'))
      assert.equal(traces.length, sectionEdges.length)
      assert(traces.length > 0)
      for (const trace of traces) {
        const edge = topology.edges[trace.edge]
        assert.deepEqual(trace.vertices, edge.vertices)
        const cycle = trace.cycle + (trace.plane === 0 ? 0 : r.value.secondCycleStart)
        assert.equal(edge.curve.sectionArc, r.value.cycleStarts[cycle] + trace.arc)
        const sourceArc = r.value.arcs[edge.curve.sectionArc]
        assert.equal(sourceArc.sourceFace, trace.sourceFace)
        for (const [i, vertex] of trace.vertices.entries()) {
          const point = trace.endpoints[i]
          const chart = r.value.planes[trace.plane]
          const grid = chart.controlPoints
          for (const axis of [0, 1]) {
            const first = grid[0][0]
            const last = axis === 0 ? grid.at(-1)[0] : grid[0].at(-1)
            const k = first.findIndex((v: number, k: number) => v !== last[k])
            assert(k >= 0)
            const knots = axis === 0 ? chart.knotsU : chart.knotsV
            const [low, high] = point.capUvBounds[axis]
            assert(low <= high && low >= knots[0] && high <= knots.at(-1))
            const lift = (u: number) => first[k] + (u-knots[0])*(last[k]-first[k])/(knots.at(-1)-knots[0])
            const world = [lift(low), lift(high)]
            assert(Math.min(...world) <= point.worldBounds[k][1] + 1e-12)
            assert(Math.max(...world) >= point.worldBounds[k][0] - 1e-12)
          }
          const line = topology.vertices[vertex].point
          if (Object.hasOwn(line, 'segment')) {
            const hit = commonLineSegments[line.segment][line.end]
            assert.deepEqual(trace.endpoints[i].worldBounds, hit.worldBounds)
            assert.deepEqual(trace.endpoints[i].faceUvBounds, hit.faceUvBounds)
            assert.deepEqual(hit.incidence[trace.plane], [trace.cycle, trace.arc])
          } else {
            const port = r.value.arcs[line.sectionPort].start
            assert.deepEqual(trace.endpoints[i].worldBounds, port.worldBounds)
            assert.deepEqual(trace.endpoints[i].faceUvBounds, sourceArc.faceUvBounds[i])
          }
        }
      }
      const expectedLo = above ? 2*lobeLower - 139/2400 : 139/2400
      const expectedHi = above ? 2*lobeUpper - 139/2400 : 139/2400
      assert(lo <= expectedLo && expectedHi <= hi && hi-lo <= 0.003)
      {
        const split = r.value.volumeSplit
        assert.equal(split.axis, 0)
        assert.equal(split.level, above ? 0.5 : 0.05)
        assert.equal(split.volumeBoundsMm3.length, 2)
        const prefix = (x: number) => 13*x/16 - 2.5*x*x + 5*x*x*x/3
        const expected = above
          ? [[lobeLower-139/2400, lobeUpper-139/2400], [lobeLower, lobeUpper]]
          : [prefix(0.05), prefix(0.1)-prefix(0.05)].map(v => [v, v])
        for (const [i, [a, b]] of expected.entries()) {
          const [low, high] = split.volumeBoundsMm3[i]
          assert(low <= a && b <= high && high-low <= 0.003)
        }
      }
      console.log('sewn cap/cap edge, verified volume', [lo,hi])
    }
    return
  }
  if (fixture === 'ruled-roof-transverse') {
    const plane = structuredClone(request.plane)
    for (const row of plane.controlPoints) {
      for (const p of row) [p[0],p[1],p[2]] = [0.5,p[0],2*p[1]]
    }
    for (const above of [false,true]) {
      const result = call({op:'brep_clip_ruled_plane_region', region:value, plane, above, volumeErrorMm3:0.01})
      assert(result.ok, JSON.stringify(result.error))
      const {topology, arcs, totalVolumeBoundsMm3} = result.value
      assert.equal(topology.bodies.length, 1)
      assert.equal(arcs.length, 4)
      assert(arcs.every((arc: {start: {worldBounds: number[][]}}) => {
        const [lo,hi]=arc.start.worldBounds[0]
        return above ? lo > 0.5 : hi < 0.5
      }))
      const area = (y: number) => {
        const k=0.75+y/8, t=(1-Math.sqrt(1-4*k/5))/2
        return k*t-2.5*t*t+5*t*t*t/3
      }
      let lower=0
      for(let i=0;i<1024;i++) lower+=area(i/1024)/1024
      const upper=lower+(area(1)-area(0))/1024
      const [lo,hi]=totalVolumeBoundsMm3
      assert(lo<=lower && upper<=hi && hi-lo<=0.01)
    }
    console.log('perpendicular half-space selects each roof lobe')
    return
  }
  if (fixture === 'ruled-roof-slab') {
    const cut = (region: typeof value) => call({
      op: 'brep_clip_ruled_plane_region', region, level: 2.5, volumeErrorMm3: 0.005,
    })
    const result = cut(value)
    assert(result.ok, JSON.stringify(result.error))
    const {topology, arcs, cycleStarts, upperCycleStart, totalVolumeBoundsMm3} = result.value
    assert.equal(topology.bodies.length, 2)
    assert.deepEqual(cycleStarts, [0,4,8,12])
    assert.equal(upperCycleStart, 2)
    assert.equal(arcs.length, 16)
    const area = (z: number, y: number) => {
      const k = 3 + y / 8 - z, t = (1 - Math.sqrt(1 - 4*k/5)) / 2
      return k*t - 2.5*t*t + 5*t*t*t/3
    }
    const sample = (y: number) => 2*(area(2.25,y) - area(2.5,y))
    let lower = 0
    for (let i=0; i<1024; i++) lower += sample(i/1024)/1024
    const upper = lower + (sample(1)-sample(0))/1024
    const [lo,hi] = totalVolumeBoundsMm3
    assert(lo <= lower && upper <= hi && hi-lo <= 0.005)
    const changed = structuredClone(value)
    changed.arcs[0].start.sourceEdge += 1
    assert.equal(cut(changed).ok,false)
    console.log('two-sided algebraic clip returned two closed components', totalVolumeBoundsMm3)
    return
  }
  if (fixture === 'ruled-roof') {
    const check = (model: typeof value, above: boolean) => {
      assert.deepEqual(model.cycleStarts, [0, 4])
      assert.equal(model.arcs.length, 8)
      assert.equal(model.topology.bodies.length, above ? 2 : 1)
      assert.equal(model.topology.faces.length, above ? 10 : 8)
      assert(model.topology.shells.every((s: {closed: boolean}) => s.closed))
      assert.equal(model.above, above)
    }
    check(value, true)
    const lower = call({...request, above: false})
    assert(lower.ok, JSON.stringify(lower.error))
    check(lower.value, false)
    console.log('ruled roof: 2 upper solids, 1 lower solid, 8 section arcs')
    return
  }
  if (fixture === 'steinmetz-unequal-material') {
    const common = value.model
    const aVolume = 2 * Math.PI, bVolume = 2.25 * Math.PI
    const intersection = (0.96950493 + 0.96959042) / 2
    const oracleRadius = (0.96959042 - 0.96950493) / 2
    type Body = typeof common
    function run(operation: string, a: Body, b: Body, expected: number, count: number) {
      const response = call({...request, operation, a, b})
      assert(response.ok, JSON.stringify(response.error))
      const {model, volumeBoundsMm3: [lo, hi]} = response.value
      const uncertainty = count * oracleRadius
      assert(lo <= expected - uncertainty && expected + uncertainty <= hi && hi - lo <= request.volumeErrorMm3)
      const t = model.topology
      assert.equal(t.bodies.length, count)
      assert.equal(t.shells.length, count)
      const uses = t.edges.map(() => [0, 0])
      for (const shell of t.shells) {
        assert(shell.closed)
        for (const face of shell.faces) {
          for (const edge of t.loops[t.faces[face.face].outer].coedges)
            uses[edge.edge][Number(edge.reversed !== face.reversed)]++
        }
      }
      assert(uses.every(([a,b]: number[]) => a === 1 && b === 1))
      console.log(JSON.stringify({operation, closedBodies:count, volumeBoundsMm3:[lo,hi]}))
      return model
    }
    const union = run('union', request.a, request.b, aVolume+bVolume-intersection, 1)
    const left = run('difference', request.a, request.b, aVolume-intersection, 1)
    const right = run('difference', request.b, request.a, bVolume-intersection, 1)
    const xor = run('xor', request.a, request.b, aVolume+bVolume-2*intersection, 2)
    assert.deepEqual(run('difference', union, common, aVolume+bVolume-2*intersection, 2), xor)
    assert.deepEqual(run('xor', left, right, aVolume+bVolume-2*intersection, 2), xor)
    run('intersection', left, right, 0, 0)
    const damaged = structuredClone(left)
    damaged.topology.shells[0].closed = false
    const rejected = call({...request, operation:'union', a:damaged, b:right})
    assert.equal(rejected.ok, false)
    assert.match(JSON.stringify(rejected.error), /topology replay/)
    return
  }
  if (fixture === 'steinmetz-unequal-cap') {
    assert.equal(value.model.representation, 'implicitProfileBoundary')
    const t = value.model.topology
    assert.deepEqual([t.bodies.length, t.shells.length, t.faces.length, t.edges.length, t.vertices.length], [1,1,4,6,4])
    assert(t.shells[0].closed)
    const uses = t.edges.map(() => [0,0])
    for (const use of t.shells[0].faces) {
      for (const c of t.loops[t.faces[use.face].outer].coedges) {
        assert.equal(c.pcurve, c.edge)
        uses[c.edge][Number(c.reversed !== use.reversed)]++
      }
    }
    assert(uses.every(([a,b]: number[]) => a === 1 && b === 1))
    const [lo,hi] = value.volumeBoundsMm3
    assert(lo <= 0.96950493 && 0.96959042 <= hi && hi-lo <= request.volumeErrorMm3)
    console.log(JSON.stringify({closedBodies:t.bodies.length, volumeBoundsMm3:[lo,hi]}))
    return
  }
  if (fixture === 'steinmetz-offset-cap') {
    const {model, volumeBoundsMm3: [lo, hi]} = value
    assert.equal(model.representation, 'algebraicTrim')
    assert.equal(model.level, 0.25)
    assert.equal(model.above, true)
    assert.equal(model.axis, 2)
    assert.equal(model.arcs.length, 6)
    const t = model.topology
    assert.equal(t.bodies.length, 1)
    assert.equal(t.shells.length, 1)
    assert(t.shells[0].closed)
    assert.equal(t.loops[t.faces.at(-1).outer].coedges.length, 6)
    assert.equal(t.vertices.filter((v: {point: object}) => Object.hasOwn(v.point, 'sectionPort')).length, 6)
    const checkClosedShell = (t: typeof model.topology) => {
      assert.equal(t.shells.length, 1)
      assert.equal(t.shells[0].closed, true)
      const incidence = new Map<number, number[]>()
      for (const face of t.shells[0].faces) {
        const wire = t.loops[t.faces[face.face].outer]
        for (const c of wire.coedges) {
          const uses = incidence.get(c.edge) ?? []
          uses.push(c.reversed === face.reversed ? 1 : -1)
          incidence.set(c.edge, uses)
        }
      }
      for (const [id,edge] of t.edges.entries()) {
        if (edge.degenerate) assert.equal(incidence.get(id)?.length, 1)
        else assert.deepEqual(incidence.get(id)?.sort(), [-1,1])
      }
    }
    checkClosedShell(t)
    for (const arc of model.arcs) {
      assert(model.source.faces[arc.sourceFace] && model.source.edges[arc.start.sourceEdge])
      assert.equal(arc.start.isolator.length, 2)
      assert(arc.start.edgePolynomial.length >= 2)
    }
    const c = 0.25, r = Math.sqrt(1-c*c)
    const expected = 2*r**3/3 + 2*r - 2*c*Math.acos(c)
    assert(lo <= expected && expected <= hi && hi-lo <= request.volumeErrorMm3)
    const stock = (operand: typeof model, minZ: number, maxZ: number, operation: string) => call({
      op: 'brep_algebraic_trim_boolean_box', model: operand, operation,
      min: [-3,-3,minZ], max: [3,3,maxZ], volumeErrorMm3: request.volumeErrorMm3,
    })
    for (const [low, high, operation] of [[0.5,3,'intersection'], [-3,0.5,'difference']] as const) {
      const result = stock(model, low, high, operation)
      assert(result.ok, JSON.stringify(result.error))
      assert.equal(result.value.bodies.length, 1)
      const next = result.value.bodies[0]
      assert.equal(next.model.level, 0.5)
      assert.equal(next.model.arcs.length, 6)
      assert.equal(next.model.topology.shells[0].closed, true)
      const v = Math.sqrt(3)/2
      const reference = 2*v**3/3 + 2*v - Math.acos(0.5)
      const [lo,hi] = next.volumeBoundsMm3
      assert(lo<=reference && reference<=hi && hi-lo<=request.volumeErrorMm3)
      const tighter = stock(next.model, 0.75, 3, 'intersection')
      assert(tighter.ok, JSON.stringify(tighter.error))
      const last = tighter.value.bodies[0]
      assert.equal(last.model.level, 0.75)
      const radius = Math.sqrt(1 - 0.75**2)
      const expectedLast = 2*radius**3/3 + 2*radius - 1.5*Math.acos(0.75)
      assert(last.volumeBoundsMm3[0]<=expectedLast && expectedLast<=last.volumeBoundsMm3[1])
      const empty = stock(next.model, -3, 0.5, 'intersection')
      assert(empty.ok && empty.value.bodies.length===0)
    }
    const capVolume = (z: number) => {
      const r = Math.sqrt(1-z*z)
      return 2*r**3/3 + 2*r - 2*z*Math.acos(z)
    }
    const checkVolume = (part: typeof value, expected: number) => {
      checkClosedShell(part.model.topology)
      const [lo,hi] = part.volumeBoundsMm3
      assert(lo <= expected && expected <= hi && hi-lo <= request.volumeErrorMm3)
    }
    const slice = stock(model, 0.4, 0.6, 'intersection')
    assert(slice.ok, JSON.stringify(slice.error))
    assert.equal(slice.value.bodies.length, 1)
    const band = slice.value.bodies[0]
    checkVolume(band, capVolume(0.4)-capVolume(0.6))
    assert.equal(band.model.upperArcStart, 6)
    assert.equal(band.model.arcs.length, 12)
    assert.equal(band.model.topology.edges.length, 18)
    assert.equal(band.model.topology.faces.length, 8)
    const survivors = stock(band.model, 0.45, 0.55, 'difference')
    assert(survivors.ok, JSON.stringify(survivors.error))
    assert.equal(survivors.value.bodies.length, 2)
    checkVolume(survivors.value.bodies[0], capVolume(0.4)-capVolume(0.45))
    checkVolume(survivors.value.bodies[1], capVolume(0.55)-capVolume(0.6))
    const edited = structuredClone(model)
    edited.arcs[0].start.sourceEdge += 1
    assert.equal(stock(edited, 0.5, 3, 'intersection').ok, false)
    console.log(JSON.stringify({faces:t.faces.length, edges:t.edges.length, volumeBoundsMm3:[lo, hi]}))
    return
  }
  if (fixture === 'steinmetz' || fixture === 'steinmetz-half') {
    const model = value
    const counts: Record<string, number> = {intersection: 1, union: 1, difference: 2, xor: 4}
    const count = counts[request.operation]
    assert.equal(model.bodies.length, count)
    assert.equal(model.shells.length, count)
    const expectedFaces: Record<string, number> = {intersection: 8, union: 20, difference: 14, xor: 28}
    assert(Object.hasOwn(expectedFaces, request.operation))
    if (fixture === 'steinmetz-half') {
      assert.equal(request.operation, 'intersection')
      assert.equal(model.faces.length, 7)
      const poles = model.faces.map((f: {surface: {controlPoints: number[][][]}}) => f.surface.controlPoints.flat())
      assert(poles.every((net: number[][]) => net.every(p => p[2] >= 0)))
      assert.equal(poles.filter((net: number[][]) => net.every(p => p[2] === 0)).length, 1)
    } else {
      assert.equal(model.faces.length, expectedFaces[request.operation])
    }
    const owners = new Set<number>()
    for (const body of model.bodies) {
      assert.deepEqual(body.innerShells, [])
      assert(model.shells[body.outerShell].closed)
      owners.add(body.outerShell)
    }
    assert.equal(owners.size, count)
    const faces = model.shells.flatMap((s: {faces: {face: number, reversed: boolean}[]}) => s.faces)
    assert.equal(faces.length, model.faces.length)
    assert.equal(new Set(faces.map((use: {face: number}) => use.face)).size, model.faces.length)
    const uses = new Map<number, number[]>()
    for (const usage of faces) {
      const face = model.faces[usage.face]
      assert.deepEqual(face.holes, [])
      for (const coedge of model.loops[face.outer].coedges) {
        const signs = uses.get(coedge.edge) ?? []
        signs.push(usage.reversed === coedge.reversed ? 1 : -1)
        uses.set(coedge.edge, signs)
      }
    }
    for (const [id, edge] of model.edges.entries()) {
      const signs = uses.get(id) ?? []
      if (edge.degenerate) assert.equal(signs.length, 1)
      else assert.deepEqual(signs.sort(), [-1, 1])
    }
    console.log(JSON.stringify({bodies: model.bodies.length, faces: model.faces.length}))
    return
  }
  const {model, volumeBoundsMm3: [lo, hi]} = value
  if (sharedStock) {
    const overlap = 2 * 18195 / 32768
    const stockFirst = request.a.bodies.length === 1
    const expectedByOperation: Record<string, [number, number]> = {
      intersection: [4, overlap],
      difference: stockFirst ? [1, 120 - overlap] : [2, 20 - overlap],
      union: [1, 140 - overlap],
      xor: [3, 140 - 2 * overlap],
    }
    assert(Object.hasOwn(expectedByOperation, request.operation))
    const [bodies, expected] = expectedByOperation[request.operation]
    if (fixture === 'saddle-shared-stock') {
      const saved = JSON.parse(JSON.stringify(model))
      const audit = call({op: 'brep_audit_solid', model: saved})
      assert(audit.ok, JSON.stringify(audit.error))
      assert(audit.value.admitted)
      assert.equal(audit.value.bodyCount, bodies)
      assert.equal(audit.value.shellCount, model.shells.length)
      if (request.operation === 'xor' && !stockFirst) {
        // Perturb an interior pole of the first uncut quartic lid. The
        // rectangular rim stays fixed for both rational-patch checks.
        const rational = JSON.parse(JSON.stringify(saved))
        const lid = rational.shells[rational.bodies[0].outerShell].faces
          .map((u: {face: number}) => rational.faces[u.face])
          .find((f: typeof model.faces[number]) => {
            const s = f.surface
            if (s.degreeU !== 4 || s.degreeV !== 4 || f.holes.length ||
                rational.loops[f.outer].coedges.length !== 4) return false
            const poles = s.controlPoints.flat() as number[][]
            return [0, 1].every(k => Math.max(...poles.map(p => p[k])) > Math.min(...poles.map(p => p[k])))
          })
        assert(lid)
        lid.surface.weights[2][2] = 1.25
        lid.surface.controlPoints[2][2][0] += 1 / 32
        const retained = call({op: 'brep_audit_solid', model: rational})
        assert(retained.ok && retained.value.admitted, JSON.stringify(retained.error))
        lid.surface.controlPoints[2][2][2] -= 256
        const crossing = call({op: 'brep_audit_solid', model: rational})
        assert.equal(crossing.ok, false)
        assert.equal(crossing.error.code, 'BREP_SOLID_AUDIT_REFUSED')

        // Put the second graph component on top of the first. The Z shear
        // compensates for translating the saddle through 1.5 units in X.
        const shift = (p: number[]) => { p[0] -= 1.5; p[2] -= 1.5 * p[1] / 8 }
        const edges = new Set<number>(), vertices = new Set<number>()
        for (const use of saved.shells[saved.bodies[1].outerShell].faces) {
          const f = saved.faces[use.face]
          f.surface.controlPoints.forEach((row: number[][]) => row.forEach(shift))
          for (const wire of [f.outer, ...f.holes])
            for (const co of saved.loops[wire].coedges) edges.add(co.edge)
        }
        for (const id of edges) {
          saved.edges[id].curve.controlPoints.forEach(shift)
          for (const v of saved.edges[id].vertices) vertices.add(v)
        }
        for (const id of vertices) shift(saved.vertices[id].point)
        const invalid = call({op: 'brep_audit_solid', model: saved})
        assert.equal(invalid.ok, false)
        assert.equal(invalid.error.code, 'BREP_SOLID_AUDIT_REFUSED')
        assert.match(invalid.error.message, /Body overlap/)
      }
      if (request.operation === 'union') {
        const cavity = saved.bodies[0].innerShells[0]
        for (const face of saved.shells[cavity].faces) face.reversed = !face.reversed
        const invalid = call({op: 'brep_audit_solid', model: saved})
        assert.equal(invalid.ok, false)
        assert.equal(invalid.error.code, 'BREP_SOLID_AUDIT_REFUSED')
      }
    }
    if (fixture === 'saddle-shared-stock' && request.operation === 'intersection') {
      // The fixture has two translated copies of the same height-ten graph
      // solid. Keep their topology independent and overlap nine units in Z.
      const overlap = JSON.parse(JSON.stringify(stockFirst ? request.b : request.a))
      const shifted = (p: number[]) => [p[0], p[1], p[2] + 1]
      for (const name of ['faces', 'edges', 'vertices'] as const) {
        const entities = overlap[name]
        const half = entities.length / 2
        assert(Number.isInteger(half))
        for (let i = 0; i < half; i++) {
          const src = entities[i], dst = entities[i + half]
          if (name === 'faces') dst.surface.controlPoints = src.surface.controlPoints.map((r: number[][]) => r.map(shifted))
          if (name === 'edges') dst.curve.controlPoints = src.curve.controlPoints.map(shifted)
          if (name === 'vertices') dst.point = shifted(src.point)
        }
      }
      const rejected = call({op: 'brep_audit_solid', model: overlap})
      assert.equal(rejected.ok, false)
      assert.equal(rejected.error.code, 'BREP_SOLID_AUDIT_REFUSED')
      assert.match(rejected.error.message, /Body overlap/)
    }
    assert.equal(model.bodies.length, bodies)
    const cavities = request.operation === 'union' ? 2 : 0
    assert.equal(model.shells.length, bodies + cavities)
    assert.equal(model.bodies.reduce((n: number, body: {innerShells: number[]}) => n + body.innerShells.length, 0), cavities)
    const edges = new Map<number, number[]>()
    for (const shell of model.shells) {
      for (const usage of shell.faces) {
        const face = model.faces[usage.face]
        for (const loop of [face.outer, ...face.holes]) {
          for (const coedge of model.loops[loop].coedges) {
            const signs = edges.get(coedge.edge) ?? []
            signs.push(usage.reversed === coedge.reversed ? 1 : -1)
            edges.set(coedge.edge, signs)
          }
        }
      }
    }
    assert.equal(edges.size, model.edges.length)
    for (const signs of edges.values()) {
      assert.equal(signs.length, 2)
      assert.equal(signs[0] + signs[1], 0)
    }
    assert(model.shells.every((s: {closed: boolean}) => s.closed))
    assert(lo <= expected && expected <= hi && hi - lo <= request.volumeErrorMm3)
  } else if (fixture === 'shell-forest') {
    const counts: Record<string, [number, number, number]> = {
      union: [3, 4, 100], xor: [3, 4, 100], difference: [1, 2, 98], intersection: [0, 0, 0],
    }
    const [bodies, shells, volume] = counts[request.operation]
    assert.equal(model.bodies.length, bodies)
    assert.equal(model.shells.length, shells)
    assert.equal(model.bodies.filter((b: {innerShells: number[]}) => b.innerShells.length === 1).length, bodies ? 1 : 0)
    assert(model.shells.every((s: {closed: boolean}) => s.closed))
    assert(lo <= volume && volume <= hi && hi - lo <= request.volumeErrorMm3)
  } else {
    assert(model.bodies.length > 0 && model.shells.length > 0)
    if (request.operation === 'intersection') {
      assert.equal(model.bodies.length, 2)
      assert.equal(model.shells.length, 2)
      assert.equal(model.faces.length, 7)
    } else if (request.operation === 'union') {
      assert.equal(model.bodies.length, 1)
      assert.equal(model.shells.length, 2)
      const {outerShell, innerShells} = model.bodies[0]
      assert.deepEqual([outerShell, ...innerShells].sort(), [0, 1])
    }
    assert(model.shells.every((s: {closed: boolean}) => s.closed))
    // The stock is 3 x 3 x 10. The warped unit-square prism has constant thickness 10.
    const overlap = 18195 / 32768
    const volumes: Record<string, number> = {
      intersection: overlap, union: 100 - overlap, difference: 90 - overlap, xor: 100 - 2 * overlap,
    }
    const expected = volumes[request.operation]
    assert(lo <= expected && expected <= hi && hi - lo <= request.volumeErrorMm3)
  }
  console.log(JSON.stringify({bodies: model.bodies.length, faces: model.faces.length, volumeBoundsMm3: [lo, hi]}))
}
