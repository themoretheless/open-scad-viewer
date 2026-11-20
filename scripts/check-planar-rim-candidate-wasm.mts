import assert from 'node:assert/strict'
import type {NurbsBrep} from '../src/kernel/geometry/brep/core.ts'
import {createHash} from 'node:crypto'
import {readFileSync} from 'node:fs'
import {gunzipSync} from 'node:zlib'
import {encodeBinary,decodeBinary} from '../src/core/valueBinaryCodec.ts'

const [wasmPath, fixturePath] = process.argv.slice(2)
const fixture = JSON.parse(gunzipSync(readFileSync(fixturePath)).toString())
const bytes = readFileSync(wasmPath)
const {instance} = await WebAssembly.instantiate(bytes, {})
const wasm = instance.exports as unknown as {
  memory: WebAssembly.Memory
  abi_alloc(n:number):number
  abi_free(p:number,n:number):void
  abi_request(op:number,p:number,n:number):bigint
}
function request<T>(payload: Record<string, unknown>) {
  const data = encodeBinary(payload)
  const ptr = wasm.abi_alloc(data.length)
  try {
    new Uint8Array(wasm.memory.buffer,ptr,data.length).set(data)
    const reply = wasm.abi_request(0,ptr,data.length)
    const start = Number(reply & 0xffffffffn), size = Number(reply >> 32n)
    assert(start && size)
    try { return decodeBinary(new Uint8Array(wasm.memory.buffer,start,size)) as {ok:boolean;value:T;error?:unknown} }
    finally { wasm.abi_free(start,size) }
  } finally { wasm.abi_free(ptr,data.length) }
}
function candidate(edges:number[], radius:number, model = fixture.model) {
  return request<NurbsBrep>({...fixture,model,op:'brep_nurbs_planar_rim_candidate',edges,radius,toleranceMm:0.001})
}
assert.equal(candidate(fixture.edges.slice(1),1).ok,false)
assert.equal(candidate(fixture.edges,12).ok,false)
// Keep the bore loop closed but move the middle of one UV trace off its 3D edge.
const shiftedBore = structuredClone(fixture.model)
const hole = shiftedBore.faces[9].holes[0]
shiftedBore.loops[hole].coedges[0].pcurve.controlPoints[1][0] += 0.02
assert.equal(candidate(fixture.edges,1,shiftedBore).ok,false)
const response=candidate(fixture.edges,1)
assert.equal(response.ok,true,JSON.stringify(response.error))
const m=response.value
assert.equal(m.faces.length,42)
assert.equal(m.edges.length,116)
assert.equal(m.vertices.length,76)
assert.deepEqual(m.faces[9].holes,fixture.model.faces[9].holes)
assert.equal(m.shells.length,1)
assert.equal(m.shells[0].closed,true)
const faces=request<number[]>({op:'brep_nurbs_planar_rim_faces',model:m})
assert.equal(faces.ok,true,JSON.stringify(faces.error))
assert.deepEqual(faces.value,[])
const pairs=request<{totalPairs:number;vertexContacts:number[][];edgeContacts:number[][];pendingPairs:number[][]}>({
  op:'brep_nurbs_planar_rim_pairs', model:m,
})
assert.equal(pairs.ok,true,JSON.stringify(pairs.error))
const {totalPairs,vertexContacts,edgeContacts,pendingPairs}=pairs.value
assert.equal(totalPairs,861)
assert.equal(edgeContacts.length,116)
assert.equal(vertexContacts.length,8)
assert.deepEqual(pendingPairs,[])
assert.equal(new Set([...vertexContacts,...edgeContacts].map(([a,b])=>a+','+b)).size,124)
// Move one interior pole across a supporting plane while keeping every seam pole fixed.
const folded=structuredClone(m)
const left=folded.faces[10].surface.controlPoints
const right=folded.faces[11].surface.controlPoints
const displaced=left[left.length-2][1]
displaced[0]=right[1][1][0]
displaced[1]=right[1][1][1]
const control=request<{pendingPairs:number[][]}>({op:'brep_nurbs_planar_rim_pairs',model:folded})
assert.equal(control.ok,true,JSON.stringify(control.error))
assert.ok(control.value.pendingPairs.some(([a,b])=>a===10 && b===11))
// Pull an interior pole back along the strip while preserving both seams.
const crease=structuredClone(m)
crease.faces[10].surface.controlPoints[2][1][1]-=100
const creaseAudit=request<number[]>({op:'brep_nurbs_planar_rim_faces',model:crease})
assert.equal(creaseAudit.ok,true,JSON.stringify(creaseAudit.error))
assert.ok(creaseAudit.value.includes(10))
console.log(JSON.stringify({unverifiedFaces:faces.value,foldedFaceRefused:true,totalPairs,edgeContacts:edgeContacts.length,vertexContacts:vertexContacts.length,pendingPairs,wasmSha256:createHash('sha256').update(bytes).digest('hex'),faces:m.faces.length,edges:m.edges.length,vertices:m.vertices.length,partialRimRefused:true,excessRadiusRefused:true,holeRetained:true}))
