import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { verifyPackedWasmChunk } from './verify-packed-wasm.mjs'
import { encodeBinary, decodeBinary } from '../src/core/valueBinaryCodec.ts'

const [wasmPath, inputPath, fixture, chartVariant] = process.argv.slice(2)
const input = JSON.parse(readFileSync(inputPath, 'utf8'))
const request = fixture==='cap-contact-order' ? input.requests[0] : ['steinmetz-third-cutter','steinmetz-offset-third-cutter','steinmetz-inclined-third-cutter','steinmetz-crossed-third-cutters','steinmetz-moved-ridge','steinmetz-exact-wall','steinmetz-three-cutters'].includes(fixture) ? input.union : ['steinmetz-independent-axial','exact-pocket-level'].includes(fixture) ? input.request : input
const materialScale = fixture === 'steinmetz-skew' ? 2 : fixture === 'steinmetz-oblique' ? 125 : 1
const independentMaterial=fixture==='steinmetz-independent-material'
const unequalMaterial = independentMaterial || fixture === 'steinmetz-unequal-material' || fixture === 'steinmetz-oblique' || fixture === 'steinmetz-skew'
if (fixture==='steinmetz-independent' || fixture==='steinmetz-independent-axial') request.volumeErrorMm3=0.625
if (unequalMaterial) request.volumeErrorMm3 = independentMaterial ? 0.625 : 0.005 * materialScale
const sharedStock = fixture === 'shared-stock' || fixture === 'saddle-shared-stock'
const halfCylinder = fixture === 'half-cylinder' || fixture === 'half-cylinder-shifted'
const centralPair = fixture==='steinmetz-three-cutters' && chartVariant==='--central-pair'
const leaningPair = fixture==='steinmetz-three-cutters' && chartVariant==='--leaning-pair'
const replayThree = fixture==='steinmetz-three-cutters' && (chartVariant==='--replay-three' || centralPair || leaningPair)
if (chartVariant !== undefined && !sharedStock && !halfCylinder && !replayThree) {
  assert.equal(fixture, 'ruled-roof-crossed')
  assert.equal(chartVariant, '--reversed-cap-chart')
  request.plane.controlPoints.reverse()
  request.plane.weights.reverse()
  request.plane.knotsU = [2, 2, 5, 5]
  request.plane.knotsV = [-3, -3, 7, 7]
}
const binary = readFileSync(wasmPath)
const binarySha256 = createHash('sha256').update(binary).digest('hex')
if ((fixture.startsWith('two-wall-') || fixture === 'crossed-hole-flux') && resolve(wasmPath) === fileURLToPath(new URL('../public/wasm/geometry-kernel.wasm', import.meta.url))) {
  const packed = readFileSync(new URL('../src/generated/geometry-kernels/bytes.ts', import.meta.url), 'utf8')
  verifyPackedWasmChunk(packed, binary, fixture)
  const { default: identity } = await import('../src/generated/geometry-kernels/identity.ts')
  assert.equal(identity.sha256, binarySha256)
  assert.equal(identity.byteLength, binary.length)
}
const module = await WebAssembly.compile(binary)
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
if (fixture === 'crossed-hole-flux') {
  const reply = call(request)
  assert(reply.ok, JSON.stringify(reply.error))
  const {insideFaces, faceCount, boundaryEdges, eulerCharacteristic} = reply.value
  assert.equal(insideFaces.length, 2)
  assert.notEqual(insideFaces[0].face, insideFaces[1].face)
  assert.equal(faceCount, request.model.faces.length + 2)
  assert.equal(boundaryEdges, 0)
  assert.equal(eulerCharacteristic, 0)
  const radius = 0.3125, offset = 0.1
  const segment = radius**2 * Math.acos(offset / radius) - offset * Math.sqrt(radius**2 - offset**2)
  for (const {signedFluxBounds: [lo, hi]} of insideFaces) {
    assert(lo > 0 && lo <= segment && segment <= hi)
  }
  const invalid = structuredClone(request)
  invalid.charts[0].start = 2
  assert.equal(call(invalid).ok, false)
  console.log(JSON.stringify({fixture, binarySha256, segment, insideFaces, boundaryEdges, eulerCharacteristic}))
  process.exit(0)
}
function checkEndCutPockets(retainedIntersection:unknown,run:(a:unknown,b:unknown,operation:string)=>ReturnType<typeof call>){
    const pocketVolumes=[]
    for(const [z,depth,holes] of [
      [[29.5,31],0.25,[0,1]], [[-31,-28.625],1,[1,0]],
      [[-2,2],4,[0,0]], [[-31,31],59.375,[1,1]]
    ] as const){
      const tool=call({op:'brep_nurbs_box',min:[20,2,z[0]],max:[25,6,z[1]]})
      assert(tool.ok,JSON.stringify(tool.error))
      const pocket=run(retainedIntersection,tool.value,'difference')
      assert(pocket.ok,JSON.stringify(pocket.error))
      const {model,volumeBoundsMm3:bounds}=pocket.value
      assert.equal(model.representation,'profileEndCutPocket')
      assert.deepEqual(model.topology.faces.slice(0,2).map((f:{holes: unknown[]})=>f.holes.length),holes)
      assert.equal(model.topology.bodies[0].innerShells.length,Number(holes[0]+holes[1]===0))
      assert(model.topology.shells.every((s:{closed:boolean})=>s.closed))
      const expected=455999.9532373114-20*depth
      assert(bounds[0]<=expected && expected<=bounds[1] && bounds[1]-bounds[0]<=0.1)
      if(z[0]===-2){
        const repeated=run(model,tool.value,'difference')
        assert(repeated.ok,JSON.stringify(repeated.error))
        assert.deepEqual(repeated.value,pocket.value)
        const absent=run(tool.value,model,'intersection')
        assert(absent.ok,JSON.stringify(absent.error))
        assert.deepEqual(absent.value.volumeBoundsMm3,[0,0])
        const within=run(input.mixed.b,model,'intersection')
        assert(within.ok,JSON.stringify(within.error))
        assert.deepEqual(within.value,pocket.value)
        const probe=call({op:'brep_nurbs_box',min:[22,3,-1],max:[28,5,1]})
        assert(probe.ok,JSON.stringify(probe.error))
        const remainder=run(model,probe.value,'intersection')
        assert(remainder.ok,JSON.stringify(remainder.error))
        const [lo,hi]=remainder.value.volumeBoundsMm3
        assert(lo<=12 && hi>=12 && hi-lo<=0.1)
        assert.equal(remainder.value.model.bodies.length,1)
        const damaged=structuredClone(model)
        damaged.topology.shells[0].faces[0].reversed=!damaged.topology.shells[0].faces[0].reversed
        assert.equal(run(damaged,tool.value,'difference').ok,false)
      }
      pocketVolumes.push(bounds)
    }
    const sideCutter=call({op:'brep_nurbs_box',min:[36,21,-3],max:[50,50,4]})
    const roundCutter=call({op:'brep_nurbs_transform',model:input.roundSlab,
      matrix:[[1/32,0,0,0],[0,1/32,0,0],[0,0,0.25,30.25],[0,0,0,1]]})
    for(const [tool,wall,holes,removed] of [
      [sideCutter,2,2,556.5],[roundCutter,1,1,Math.PI*2.5**2*0.25]
    ] as const){
      assert(tool.ok,JSON.stringify(tool.error))
      const pocket=run(retainedIntersection,tool.value,'difference')
      assert(pocket.ok,JSON.stringify(pocket.error))
      const {model,volumeBoundsMm3:bounds}=pocket.value
      assert.equal(model.representation,'profileEndCutPocket')
      assert.equal(model.topology.faces[wall].holes.length,holes)
      assert.equal(model.topology.shells.length,1)
      assert(model.topology.shells[0].closed)
      const expected=455999.9532373114-removed
      assert(bounds[0]<=expected && expected<=bounds[1] && bounds[1]-bounds[0]<=0.1)
      pocketVolumes.push(bounds)
    }
    return pocketVolumes
}
if(['two-wall-containing-box','two-wall-middle-cut','two-wall-middle-replay','two-wall-component','two-wall-partial-xor'].includes(fixture)){
  const run=(a:unknown,b:unknown,operation:string)=>call({op:'brep_nurbs_boolean',
    representation:'algebraicTrim',operation,a,b,volumeErrorMm3:0.01})
  const stock=run(input.mixed.a,input.mixed.b,'intersection')
  assert(stock.ok,JSON.stringify(stock.error))
  const box=(min:number[],max:number[])=>{
    const result=call({op:'brep_nurbs_box',min,max})
    assert(result.ok,JSON.stringify(result.error))
    return result.value
  }
  const section=run(stock.value.model,box([-32,40,29.5],[-26,43,29.75]),'intersection')
  assert(section.ok,JSON.stringify(section.error))
  if(fixture!=='two-wall-containing-box'){
    const middle=box([-33,39,29.640625],[-25,44,29.6484375])
    const result=run(section.value.model,middle,'difference')
    assert(result.ok,JSON.stringify(result.error))
    const {model,volumeBoundsMm3:[lo,hi]}=result.value
    assert.equal(model.representation,'profileEndCutSeparatedBoxSections')
    assert.equal(model.topology.bodies.length,2)
    assert.equal(model.topology.shells.length,2)
    assert(model.topology.shells.every((s:{closed:boolean})=>s.closed))
    assert.notEqual(model.topology.bodies[0].outerShell,model.topology.bodies[1].outerShell)
    assert(lo<=1.9756733581 && hi>=1.9754152548 && lo<=hi && hi-lo<=0.01)
    if(fixture==='two-wall-partial-xor'){
      const cut=(low:number,high:number)=>{
        const cut=run(stock.value.model,box([-32,40,low],[-26,43,high]),'intersection')
        assert(cut.ok,JSON.stringify(cut.error))
        return cut.value.model
      }
      const left=cut(29.5,29.6484375), right=cut(29.640625,29.75)
      for(const [a,b] of [[left,right],[right,left]]){
        const difference=run(a,b,'xor')
        assert(difference.ok,JSON.stringify(difference.error))
        assert.deepEqual(difference.value,result.value)
      }
      const low=cut(29.5,29.640625), high=cut(29.6484375,29.75)
      for(const [a,b] of [[low,high],[high,low]]){
        for(const op of ['union','xor']){
          const separate=run(a,b,op)
          assert(separate.ok,JSON.stringify(separate.error))
          assert.deepEqual(separate.value,result.value)
        }
      }
    }
    if(fixture==='two-wall-middle-replay' || fixture==='two-wall-component'){
      for(const [i,cutter] of model.cutters.entries()){
        const picked=run(cutter,model,'intersection')
        const complement=run(model,model.cutters[1-i],'difference')
        assert(picked.ok,JSON.stringify(picked.error))
        assert(complement.ok,JSON.stringify(complement.error))
        assert.deepEqual(picked.value,complement.value)
        assert.equal(picked.value.model.topology.bodies.length,1)
        assert.deepEqual(picked.value.model.cutter,cutter)
      }
      if(fixture==='two-wall-component'){
        const parts=model.cutters.map((c:unknown)=>{
          const selected=run(model,c,'intersection')
          assert(selected.ok,JSON.stringify(selected.error))
          return selected.value
        })
        for(const [i,part] of parts.entries()){
          for(const [left,right] of [[model,part.model],[part.model,model]]){
            for(const [op,expected] of [['union',result.value],['intersection',part],['xor',parts[1-i]]] as const){
              const next=run(left,right,op)
              assert(next.ok,JSON.stringify(next.error))
              assert.deepEqual(next.value,expected)
            }
          }
          const rest=run(model,part.model,'difference')
          assert(rest.ok,JSON.stringify(rest.error))
          assert.deepEqual(rest.value,parts[1-i])
          const empty=run(part.model,model,'difference')
          assert(empty.ok,JSON.stringify(empty.error))
          assert.deepEqual(empty.value.volumeBoundsMm3,[0,0])
          assert.equal(empty.value.model.bodies.length,0)
        }
      }
      const damaged=structuredClone(model)
      damaged.topology.shells[1].faces[0].reversed=!damaged.topology.shells[1].faces[0].reversed
      assert.equal(run(damaged,model.cutters[0],'intersection').ok,false)
    }
    console.log(JSON.stringify({fixture,wasmSha256:binarySha256,volumeBoundsMm3:[lo,hi]}))
    process.exit(0)
  }
  const enclosing=box([-33,39,29],[-25,44,30])
  for(const [a,b] of [[enclosing,section.value.model],[section.value.model,enclosing]]){
    const united=run(a,b,'union')
    assert(united.ok,JSON.stringify(united.error))
    assert.deepEqual(united.value,{model:enclosing,volumeBoundsMm3:[40,40]})
    const common=run(a,b,'intersection')
    assert(common.ok,JSON.stringify(common.error))
    assert.deepEqual(common.value,section.value)
  }
  for(const x of [-26,-25]){
    const cut=run(section.value.model,box([x,40,29],[x+1,43,30]),'difference')
    assert(cut.ok,JSON.stringify(cut.error))
    assert.deepEqual(cut.value,section.value)
  }
  console.log(JSON.stringify({fixture,wasmSha256:binarySha256,volumeBoundsMm3:section.value.volumeBoundsMm3}))
  process.exit(0)
}
if(fixture==='two-wall-nested' || fixture==='two-wall-overrun'){
  const run=(a:unknown,b:unknown,operation:string)=>call({op:'brep_nurbs_boolean',
    representation:'algebraicTrim',operation,a,b,volumeErrorMm3:0.01})
  const retained=run(input.mixed.a,input.mixed.b,'intersection')
  assert(retained.ok,JSON.stringify(retained.error))
  const sections=[29.5,29.640625].map(bottom=>{
    const tool=call({op:'brep_nurbs_box',min:[-32,40,bottom],max:[-26,43,29.75]})
    assert(tool.ok,JSON.stringify(tool.error))
    const result=run(retained.value.model,tool.value,'intersection')
    assert(result.ok,JSON.stringify(result.error))
    return result.value
  })
  const [outer,inner]=sections
  assert(outer.volumeBoundsMm3[0]>inner.volumeBoundsMm3[1])
  for(const [a,b] of [[outer,inner],[inner,outer]]){
    for(const [operation,expected] of [['intersection',inner],['union',outer]] as const){
      const r=run(a.model,b.model,operation)
      assert(r.ok,JSON.stringify(r.error))
      assert.deepEqual(r.value,expected)
    }
  }
  for(const [b,operation] of [[outer,'difference'],[inner,'xor']] as const){
    const r=run(inner.model,b.model,operation)
    assert(r.ok,JSON.stringify(r.error))
    assert.deepEqual(r.value.volumeBoundsMm3,[0,0])
    assert.equal(r.value.model.bodies.length,0)
  }
  for(const [a,b,operation] of [[outer,inner,'difference'],[outer,inner,'xor'],[inner,outer,'xor']] as const){
    const r=run(a.model,b.model,operation)
    assert(r.ok,JSON.stringify(r.error))
    const [lo,hi]=r.value.volumeBoundsMm3
    assert(lo>0 && lo<=hi && hi-lo<=0.01)
    assert(lo<=1.1591656223 && hi>=1.1590987794)
    const topology=r.value.model.topology
    assert.deepEqual([topology.vertices.length,topology.edges.length,topology.faces.length,
      topology.bodies.length,topology.shells.length],[9,13,6,1,1])
    assert.equal(topology.shells[0].closed,true)
    const uses=Array.from({length:topology.edges.length},()=>[0,0])
    for(const faceUse of topology.shells[0].faces){
      const face=topology.faces[faceUse.face]
      for(const coedge of topology.loops[face.outer].coedges){
        uses[coedge.edge][Number(coedge.reversed!==faceUse.reversed)]++
      }
    }
    for(const pair of uses) assert.deepEqual(pair,[1,1])
    console.log(JSON.stringify({fixture,wasmSha256:binarySha256,operation,
      firstSection:a===outer?'outer':'inner',volumeBoundsMm3:[lo,hi],
      vertices:topology.vertices.length,edges:topology.edges.length,faces:topology.faces.length}))
    if(operation==='difference'){
      // Join the complementary layers across their common cap and recover
      // the original curved solid, including its complete boundary topology.
      for(const [first,second] of [[r.value.model,inner.model],[inner.model,r.value.model]]){
        for(const operation of ['union','xor']){
          const restored=run(first,second,operation)
          assert(restored.ok,JSON.stringify(restored.error))
          assert.deepEqual(restored.value,outer)
        }
        const unchanged=run(first,second,'difference')
        assert(unchanged.ok,JSON.stringify(unchanged.error))
        assert.deepEqual(unchanged.value.model,first)
      }
      if(fixture==='two-wall-overrun'){
        const extended=call({op:'brep_nurbs_box',min:[-33,39,29.640625],max:[-25,44,30]})
        assert(extended.ok,JSON.stringify(extended.error))
        const clipped=run(outer.model,extended.value,'difference')
        assert(clipped.ok,JSON.stringify(clipped.error))
        assert.deepEqual(clipped.value,r.value)
      }
      const cutter=r.value.model.cutter
      for(const [first,second] of [[r.value.model,cutter],[cutter,r.value.model]]){
        const recovered=run(first,second,'union')
        assert(recovered.ok,JSON.stringify(recovered.error))
        assert.deepEqual(recovered.value.model,cutter)
        assert.deepEqual(recovered.value.volumeBoundsMm3,[2.53125,2.53125])
      }
    }
  }
  const forged=structuredClone(inner.model)
  forged.topology.shells[0].faces[0].reversed=!forged.topology.shells[0].faces[0].reversed
  assert.equal(run(outer.model,forged,'union').ok,false)
  console.log(JSON.stringify({fixture,wasmSha256:binarySha256,outer:outer.volumeBoundsMm3,inner:inner.volumeBoundsMm3}))
  process.exit(0)
}
if(['two-wall-box','two-wall-edges','two-wall-clear-cap','two-wall-crossing-cap','two-wall-face-uv'].includes(fixture)){
  const clear=fixture==='two-wall-clear-cap'
  const crossing=fixture==='two-wall-crossing-cap' || fixture==='two-wall-face-uv'
  const run=(a:unknown,b:unknown,tolerance:number)=>call({op:'brep_nurbs_boolean',
    representation:'algebraicTrim',operation:'intersection',a,b,volumeErrorMm3:tolerance})
  const retained=run(input.mixed.a,input.mixed.b,0.1)
  assert(retained.ok,JSON.stringify(retained.error))
  const tool=call({op:'brep_nurbs_box',min:[-32,40,clear?29.5:crossing?29.640625:29.625],max:[-26,43,29.75]})
  assert(tool.ok,JSON.stringify(tool.error))
  for(const [a,b] of [[retained.value.model,tool.value],[tool.value,retained.value.model]]){
    const section=run(a,b,0.001)
    assert(section.ok,JSON.stringify(section.error))
    const {model,volumeBoundsMm3:[lo,hi]}=section.value
    assert.equal(model.representation,'profileEndCutBoxSection')
    const t=model.topology
    assert.deepEqual([t.vertices.length,t.edges.length,t.faces.length,t.shells.length,t.bodies.length],clear?[8,12,6,1,1]:crossing?[10,15,7,1,1]:[9,14,7,1,1])
    assert(t.shells[0].closed)
    const expected=clear?[2.0396629261,2.0397812975]:crossing?[0.8805641466,0.8806156753]:[1.0092387763,1.009297732]
    assert(lo<=expected[1] && hi>=expected[0] && hi-lo<=0.001)
    if(fixture!=='two-wall-box'){
      const probe=call({op:'brep_nurbs_box',min:[-27,40.25,29.65625],max:[-26.5,40.5,29.71875]})
      assert(probe.ok,JSON.stringify(probe.error))
      const inside=run(probe.value,model,0.001)
      assert(inside.ok,JSON.stringify(inside.error))
      assert.deepEqual(inside.value.volumeBoundsMm3,[1/128,1/128])
      assert.equal(inside.value.model.bodies.length,1)
      const touching=call({op:'brep_nurbs_box',min:[-26,40,29.625],max:[-25,41,29.75]})
      assert(touching.ok,JSON.stringify(touching.error))
      const contact=run(model,touching.value,0.001)
      assert(contact.ok,JSON.stringify(contact.error))
      assert.deepEqual(contact.value.volumeBoundsMm3,[0,0])
      assert.equal(contact.value.model.bodies.length,0)
      const damaged=structuredClone(model)
      damaged.topology.shells[0].faces[0].reversed=!damaged.topology.shells[0].faces[0].reversed
      assert.equal(run(damaged,probe.value,0.001).ok,false)
      const parameters=[0,0.125,0.5,0.875,1]
      const last=parameters.length-1
      const curves=call({op:'brep_nurbs_pocket_edge_bounds',model,parameters,volumeErrorMm3:0.001})
      assert(curves.ok,JSON.stringify(curves.error))
      assert.equal(curves.value.length,t.edges.length)
      if(fixture==='two-wall-face-uv'){
        const chart=call({op:'brep_nurbs_pocket_edge_bounds',model,space:'faceUV',parameters,volumeErrorMm3:0.001})
        assert(chart.ok,JSON.stringify(chart.error))
        assert.equal(chart.value.length,t.faces.length)
        for(const [faceId,face] of t.faces.entries()){
          const coedges=t.loops[face.outer].coedges
          assert.equal(chart.value[faceId].length,coedges.length)
          for(const [index,coedge] of coedges.entries()){
            const samples=chart.value[faceId][index]
            assert.equal(samples.length,parameters.length)
            const next=chart.value[faceId][(index+1)%coedges.length][0]
            for(const axis of [0,1]){
              assert(samples[last][axis][0]<=next[axis][1] && next[axis][0]<=samples[last][axis][1])
            }
            for(const [k,[u,v]] of samples.entries()){
              assert(u[0]<=u[1] && v[0]<=v[1] && u[1]-u[0]<1e-9 && v[1]-v[0]<1e-9)
              const evaluated=call({op:'surface_evaluate',surface:face.surface,u:(u[0]+u[1])/2,v:(v[0]+v[1])/2})
              assert(evaluated.ok,JSON.stringify(evaluated.error))
              const expected=curves.value[coedge.edge][coedge.reversed?last-k:k]
              for(const [j,coordinate] of evaluated.value.point.entries()){
                assert(expected[j][0]-1e-9<=coordinate && coordinate<=expected[j][1]+1e-9)
              }
            }
          }
        }
      }
      const extent=(r:number,y:number)=>2*Math.sqrt(r*(r-y))-(r-y)
      for(const [id,points] of curves.value.entries()){
        const edge=t.edges[id]
        assert.deepEqual(points[0],t.vertices[edge.vertices[0]].point)
        assert.deepEqual(points[last],t.vertices[edge.vertices[1]].point)
        const [[x],[y],[z]]=points[2]
        if(['wall:first-second','box:first-wall'].includes(edge.curve)){
          assert(Math.abs(x+extent(48,y))<1e-9)
        }
        if(['wall:first-second','box:second-wall'].includes(edge.curve)){
          assert(Math.abs((4*z-3*x)/5-extent(55,y))<1e-9)
        }
      }
    }
    console.log(JSON.stringify({fixture,wasmSha256:binarySha256,volumeBoundsMm3:[lo,hi]}))
  }
  process.exit(0)
}
if(fixture==='end-cut-pockets'){
  const run=(a:unknown,b:unknown,operation:string)=>call({op:'brep_nurbs_boolean',
    representation:'algebraicTrim',operation,a,b,volumeErrorMm3:0.1})
  const retained=run(input.mixed.a,input.mixed.b,'intersection')
  assert(retained.ok,JSON.stringify(retained.error))
  console.log(JSON.stringify({pocketVolumes:checkEndCutPockets(retained.value.model,run)}))
  process.exit(0)
}
const reply = call(request)
assert(reply.ok, JSON.stringify(reply.error))
if ((sharedStock || halfCylinder) && chartVariant) {
  assert.deepEqual(JSON.parse(JSON.stringify(reply)), JSON.parse(readFileSync(chartVariant, 'utf8')))
}
checkResult(reply.value)

function checkResult(value: ReturnType<typeof JSON.parse>) {
  if (fixture==='cap-contact-order'){
    const counts=[]
    for(const [i,payload] of input.requests.entries()){
      const reply=i===0?{ok:true,value}:call(payload)
      assert(reply.ok,JSON.stringify(reply.error))
      for (const contacts of reply.value.caps) {
        const indices = contacts.map((_:unknown,index:number)=>index)
        const angle = (i:number)=>Math.atan2(contacts[i].point[1][0],contacts[i].point[0][0])
        indices.sort((a:number,b:number)=>angle(a)-angle(b))
        for (const [position,index] of indices.entries()) {
          assert.equal(contacts[index].nextRimContact,indices[(position+1)%indices.length])
        }
      }
      const near=reply.value.caps[0].filter((c:{point:number[][]})=>c.point[0][0]>15 && c.point[0][1]<40)
      for(const c of near) {
        assert.equal(c.multiplicity,i===1?2:1)
        if(i===1){
          assert.deepEqual(c.rimInsideSecond,[true,true])
          assert.deepEqual(c.branchInsideFirst,[false,false])
        }else{
          assert.notEqual(c.rimInsideSecond[0],c.rimInsideSecond[1])
          assert.deepEqual(c.branchInsideFirst,c.rimInsideSecond.map((v:boolean)=>!v))
        }
        if(i===1) assert(c.point[0][0]<=29.25 && c.point[0][1]>=29.25)
      }
      counts.push(near.length)
    }
    assert.deepEqual(counts,[4,2,0])
    const endCutVolumes=[]
    let retainedIntersection
    for(const [a,b] of [[input.mixed.a,input.mixed.b],[input.mixed.b,input.mixed.a]]) {
      const result=call({op:'brep_nurbs_boolean',representation:'algebraicTrim',operation:'intersection',
        a,b,volumeErrorMm3:0.01})
      assert(result.ok,JSON.stringify(result.error))
      const {model,volumeBoundsMm3:[lo,hi]}=result.value
      endCutVolumes.push([lo,hi])
      retainedIntersection=model
      assert.equal(model.representation,'profileEndCutIntersection')
      assert.equal(model.topology.shells.length,1)
      assert(model.topology.shells[0].closed)
      assert.equal(model.topology.faces.length,5)
      assert(lo<=455999.9532373114 && hi>=455999.9532373114 && hi-lo<=0.01 && hi<456000)
    }
    const run=(a:unknown,b:unknown,operation:string)=>call({op:'brep_nurbs_boolean',
      representation:'algebraicTrim',operation,a,b,volumeErrorMm3:0.1})
    for (const [a,b,op,volume] of [
      [retainedIntersection,input.slabs[0],'intersection',53760],
      [input.slabs[0],retainedIntersection,'intersection',53760],
      [retainedIntersection,input.slabs[1],'difference',227520]
    ] as const) {
      const cut=run(a,b,op)
      assert(cut.ok,JSON.stringify(cut.error))
      assert.deepEqual(cut.value.volumeBoundsMm3,[volume,volume])
      const audit=call({op:'brep_audit_solid',model:cut.value.model})
      assert(audit.ok && audit.value.admitted)
      assert.equal(audit.value.shellCount,1)
    }
    const upperLayer=run(retainedIntersection,input.slabs[1],'intersection')
    assert(upperLayer.ok,JSON.stringify(upperLayer.error))
    assert.equal(upperLayer.value.model.representation,'profileEndCutIntersection')
    assert(upperLayer.value.volumeBoundsMm3[0]<=228479.9532373114 && upperLayer.value.volumeBoundsMm3[1]>=228479.9532373114)
    const twice=run(input.slabs[0],upperLayer.value.model,'intersection')
    assert(twice.ok,JSON.stringify(twice.error))
    assert.deepEqual(twice.value.volumeBoundsMm3,[30720,30720])
    const split=run(retainedIntersection,input.slabs[0],'difference')
    assert(split.ok,JSON.stringify(split.error))
    const layers=split.value.model
    assert.equal(layers.representation,'profileEndCutSplit')
    assert.equal(layers.topology.bodies.length,2)
    assert.deepEqual(layers.intervals,[[-29.625,-3],[4,29.75]])
    assert.deepEqual(layers.layerVolumeBoundsMm3[0],[204480,204480])
    assert(split.value.volumeBoundsMm3[0]<=402239.9532373114 && split.value.volumeBoundsMm3[1]>=402239.9532373114)
    const rounded=run(retainedIntersection,input.roundSlab,'difference')
    assert(rounded.ok,JSON.stringify(rounded.error))
    assert.deepEqual(rounded.value,split.value)
    const gap=run(input.slabs[0],layers,'intersection')
    assert(gap.ok,JSON.stringify(gap.error))
    assert.deepEqual(gap.value.volumeBoundsMm3,[0,0])
    const cutter=call({op:'brep_nurbs_box',min:[-50,-50,-15],max:[50,50,-10]})
    assert(cutter.ok,JSON.stringify(cutter.error))
    const three=run(layers,cutter.value,'difference')
    assert(three.ok,JSON.stringify(three.error))
    assert.deepEqual(three.value.model.intervals,[[-29.625,-15],[-10,-3],[4,29.75]])
    assert.equal(three.value.model.topology.bodies.length,3)
    assert(three.value.volumeBoundsMm3[0]<=363839.9532373114 && three.value.volumeBoundsMm3[1]>=363839.9532373114)
    const damaged=structuredClone(layers)
    damaged.topology.shells[1].faces[0].reversed=!damaged.topology.shells[1].faces[0].reversed
    assert.equal(run(damaged,input.slabs[0],'intersection').ok,false)
    const lateralBox=call({op:'brep_nurbs_box',min:[0,-50,-3],max:[50,50,4]})
    assert(lateralBox.ok,JSON.stringify(lateralBox.error))
    const lateral=run(retainedIntersection,lateralBox.value,'intersection')
    assert(lateral.ok,JSON.stringify(lateral.error))
    const [sideLo,sideHi]=lateral.value.volumeBoundsMm3
    const sideVolumes=[lateral.value.volumeBoundsMm3]
    assert(sideLo<=26880 && 26880<=sideHi && sideHi-sideLo<=0.1)
    assert(lateral.value.model.shells.every((s:{closed:boolean})=>s.closed))
    for(const [min,max,volume] of [
      [[36,-50,-3],[50,50,4],4368], [[36,0,-3],[50,50,4],2184], [[1,2,-3],[4,6,4],84], [[20,2,29.5],[25,6,31],5]
    ] as const) {
      const tool=call({op:'brep_nurbs_box',min,max})
      assert(tool.ok,JSON.stringify(tool.error))
      const section=run(tool.value,retainedIntersection,'intersection')
      assert(section.ok,JSON.stringify(section.error))
      assert.deepEqual(section.value.volumeBoundsMm3,[volume,volume])
      sideVolumes.push(section.value.volumeBoundsMm3)
      const audit=call({op:'brep_audit_solid',model:section.value.model})
      assert(audit.ok && audit.value.admitted)
    }
    const pocketVolumes=checkEndCutPockets(retainedIntersection,run)
    const materialVolumes=[]
    const sourceA=input.mixed.a, sourceB=input.mixed.b, overlap=455999.9532373114
    for(const [a,b,operation,count,volume] of [
      [sourceA,sourceB,'difference',2,456000-overlap], [sourceB,sourceA,'difference',1,2420000-overlap],
      [sourceA,sourceB,'union',1,2876000-overlap], [sourceB,sourceA,'xor',3,2876000-2*overlap]
    ] as const){
      const r=run(a,b,operation)
      assert(r.ok,JSON.stringify(r.error))
      const model=r.value.model, [lo,hi]=r.value.volumeBoundsMm3
      materialVolumes.push({operation,sourceAFirst:a===sourceA,bodies:count,bounds:[lo,hi]})
      assert.equal(model.topology.bodies.length,count)
      assert(model.topology.shells.every((s:{closed:boolean})=>s.closed))
      assert(lo<=volume && volume<=hi && hi-lo<=0.1)
      if(operation==='difference' && a===sourceA){
        const clipped=run(model,input.slabs[1],'intersection')
        assert(clipped.ok,JSON.stringify(clipped.error))
        assert.equal(clipped.value.model.topology.bodies.length,2)
        const empty=run(clipped.value.model,input.slabs[0],'intersection')
        assert(empty.ok,JSON.stringify(empty.error))
        assert.deepEqual(empty.value.volumeBoundsMm3,[0,0])
        assert.equal(empty.value.model.bodies.length,0)
        const chained=run(sourceA,retainedIntersection,'difference')
        assert(chained.ok,JSON.stringify(chained.error))
        assert.deepEqual(chained.value,r.value)
        const restored=run(retainedIntersection,model,'union')
        assert(restored.ok,JSON.stringify(restored.error))
        assert.deepEqual(restored.value.model,sourceA)
        assert.deepEqual(restored.value.volumeBoundsMm3,[456000,456000])
      }
      if(operation==='union'){
        const next=run(model,sourceB,'intersection')
        assert(next.ok,JSON.stringify(next.error))
        assert.deepEqual(next.value.model,sourceB)
        assert.deepEqual(next.value.volumeBoundsMm3,[2420000,2420000])
        const invalid=structuredClone(model)
        invalid.topology.shells[0].faces[0].reversed=!invalid.topology.shells[0].faces[0].reversed
        assert.equal(run(invalid,sourceB,'intersection').ok,false)
      }
    }
    const mixed = call(input.mixed)
    assert(mixed.ok,JSON.stringify(mixed.error))
    assert.deepEqual(mixed.value.caps.map((cap:unknown[])=>cap.length),[2,4])
    const reversed = call(input.reversed)
    assert(reversed.ok,JSON.stringify(reversed.error))
    assert.deepEqual(reversed.value,mixed.value)
    const [bottom,top]=mixed.value.caps
    assert(bottom.every((c:{nextWallContact:unknown})=>c.nextWallContact===null))
    for(const [contact,src] of top.entries()){
      for(const parameter of [0,0.25,0.5,0.75,1]){
        const res=call({...input.mixed,op:'brep_nurbs_profile_cap_trim_point',cap:1,contact,parameter})
        assert(res.ok,JSON.stringify(res.error))
        const p=res.value.point
        if(parameter===0) assert.deepEqual(p,src.point)
        if(parameter===1) assert.deepEqual(p,top[src.nextRimContact].point)
        const [x,y,z]=p.map(([lo,hi]:number[])=>(lo+hi)/2)
        const delta=(r:number,u:number)=>Math.abs(y)-r*(1-(1-Math.sqrt(1-Math.min(1,Math.abs(u)/r)))**2)
        const da=delta(48,x), db=delta(55,0.8*z-0.6*x)
        assert(da<1e-6 && db<1e-6)
        assert(Math.abs(src.rimInsideSecond[1]?da:db)<1e-6)
      }
    }
    const endpoints=[]
    for(const [i,contact] of top.entries()){
      if(contact.nextWallContact===null) continue
      const [cap,j]=contact.nextWallContact
      assert.equal(cap,1)
      assert.notEqual(i,j)
      assert.equal(Math.sign(contact.point[1][0]),Math.sign(top[j].point[1][0]))
      endpoints.push(i,j)
    }
    assert.deepEqual(endpoints.sort(),[0,1,2,3])
    for (const cap of mixed.value.caps) {
      let index=0
      const visited=new Set()
      for (const _ of cap) {
        assert(!visited.has(index))
        visited.add(index)
        const next = cap[index].nextRimContact
        assert.equal(cap[index].rimInsideSecond[1],cap[next].rimInsideSecond[0])
        index=next
      }
      assert.equal(index,0)
    }
    const {a,b}=input.requests[1]
    for(const [operation,left,right,expected,volume] of [
      ['intersection',a,b,a,15360],['intersection',b,a,a,15360],
      ['union',a,b,b,2420000],['union',b,a,b,2420000],['difference',a,b,null,0],
    ]){
      const r=call({op:'brep_nurbs_boolean',a:left,b:right,operation,representation:'algebraicTrim',volumeErrorMm3:1})
      assert(r.ok,JSON.stringify(r.error))
      if(expected) assert.deepEqual(r.value.model,expected)
      else assert.equal(r.value.model.bodies.length,0)
      const [lo,hi]=r.value.volumeBoundsMm3
      assert(lo<=volume && hi>=volume && hi-lo<=1)
    }
    const subtract=call({op:'brep_nurbs_boolean',a:b,b:a,operation:'difference',representation:'algebraicTrim',volumeErrorMm3:1})
    assert(subtract.ok,JSON.stringify(subtract.error))
    const cavity=subtract.value.model
    assert.deepEqual(subtract.value.volumeBoundsMm3,[2404640,2404640])
    assert.equal(cavity.bodies.length,1)
    assert.deepEqual(cavity.bodies[0].innerShells,[1])
    assert.equal(cavity.shells.length,2)
    assert.deepEqual(cavity.shells[0],b.shells[0])
    assert(cavity.shells[1].closed)
    for(const [i,f] of cavity.shells[1].faces.entries()){
      const src=a.shells[0].faces[i]
      assert.equal(f.face,b.faces.length+src.face)
      assert.equal(f.reversed,!src.reversed)
    }
    const audit = call({op: 'brep_audit_solid', model: cavity})
    assert(audit.ok, JSON.stringify(audit.error))
    assert(audit.value.admitted)
    assert.equal(audit.value.bodyCount, 1)
    assert.equal(audit.value.shellCount, 2)
    for (const [left,right,operation,volume] of [
      [cavity,a,'union',2420000], [b,cavity,'difference',15360],
      [cavity,b,'intersection',2404640], [cavity,a,'intersection',0],
      [cavity,b,'xor',15360],
    ]) {
      const chained = call({op:'brep_nurbs_boolean', a:left, b:right, operation, representation:'algebraicTrim',volumeErrorMm3:1})
      assert(chained.ok,JSON.stringify(chained.error))
      assert.deepEqual(chained.value.volumeBoundsMm3,[volume,volume])
    }
    const inverted = structuredClone(cavity)
    for (const face of inverted.shells[1].faces) face.reversed = !face.reversed
    const invalid = call({op: 'brep_audit_solid', model: inverted})
    assert.equal(invalid.ok, false)
    assert.equal(invalid.error.code, 'BREP_SOLID_AUDIT_REFUSED')
    for(const [left,right] of [[a,b],[b,a]]){
      const xor=call({op:'brep_nurbs_boolean',a:left,b:right,operation:'xor',representation:'algebraicTrim',volumeErrorMm3:1})
      assert(xor.ok,JSON.stringify(xor.error))
      assert.deepEqual(xor.value,subtract.value)
    }
    const below=input.requests[0]
    const crossing=call({op:'brep_nurbs_boolean',a:below.a,b:below.b,operation:'intersection',representation:'algebraicTrim',volumeErrorMm3:1})
    if(crossing.ok) assert.notDeepEqual(crossing.value.model,below.a)
    console.log(JSON.stringify({counts,pocketVolumes,sideVolumes,endCutVolumes,materialVolumes,splitVolume:split.value.volumeBoundsMm3,layerVolumes:layers.layerVolumeBoundsMm3,threeLayerVolume:three.value.volumeBoundsMm3}))
    return
  }
  if (fixture==='exact-pocket-level'){
    for(const [i,cutter] of input.cutters.entries()){
      const result=call({...request,a:value.model,b:cutter,operation:'difference'})
      assert(result.ok,JSON.stringify(result.error))
      const t=result.value.model.topology
      assert.deepEqual([t.vertices.length,t.edges.length,t.faces.length],i===0?[6,11,7]:[8,13,7])
      assert.equal(t.bodies.length,1)
      assert(t.shells[0].closed)
      const incidence=t.edges.map(()=>[0,0])
      for(const use of t.shells[0].faces){
        const ring=t.loops[t.faces[use.face].outer].coedges
        for(const [j,c] of ring.entries()){
          const next=ring[(j+1)%ring.length]
          assert.equal(t.edges[c.edge].vertices[c.reversed?0:1],t.edges[next.edge].vertices[next.reversed?1:0])
          incidence[c.edge][Number(Boolean(c.reversed)!==Boolean(use.reversed))]++
        }
      }
      for(const counts of incidence) assert.deepEqual(counts,[1,1])
      const [lo,hi]=result.value.volumeBoundsMm3
      const reference=[[442.715732822218,442.78852305790946],[443.26258552374634,443.33528188212136]][i]
      assert(lo<=reference[0] && hi>=reference[1] && hi-lo<=0.75)
      console.log(JSON.stringify({level:i,volume:[lo,hi]}))
    }
    return
  }
  if (fixture==='steinmetz-independent-axial') {
    const run=(a:typeof value.model,b:typeof value.model,operation:string)=>{
      const r=call({...request,a,b,operation})
      assert(r.ok,JSON.stringify(r.error))
      return r.value
    }
    const pocket=run(value.model,input.side,'difference')
    assert.deepEqual(run(pocket.model,input.side,'difference'),pocket)
    assert.deepEqual(run(input.side,pocket.model,'intersection').volumeBoundsMm3,[0,0])
    assert.deepEqual(run(request.b,pocket.model,'intersection'),pocket)
    const extended=run(pocket.model,input.expandedSide,'difference')
    assert.deepEqual(extended,run(value.model,input.expandedSide,'difference'))
    const [emin,emax]=extended.volumeBoundsMm3
    assert(emax<pocket.volumeBoundsMm3[0] && emax-emin<=0.625)
    assert(emin<=177.584523017-3.066332432311705 && emax>=177.647584732-3.064959141139467)
    const brokenPocket=structuredClone(pocket.model)
    brokenPocket.topology.faces[1].holes=[]
    const failedPocket=call({...request,a:brokenPocket,b:input.side,operation:'difference'})
    assert.equal(failedPocket.ok,false)
    assert.match(JSON.stringify(failedPocket.error),/topology replay/)
    const deep=run(pocket.model,input.deepSide,'difference')
    assert.deepEqual(deep,run(value.model,input.deepSide,'difference'))
    const crossing=run(pocket.model,input.crossingSide,'difference')
    assert.deepEqual(crossing,run(value.model,input.crossingSide,'difference'))
    assert.deepEqual(run(crossing.model,input.deepSide,'difference'),deep)
    const [cmin,cmax]=crossing.volumeBoundsMm3
    assert(cmin<=177.584523017-4.148229267237416 && cmax>=177.647584732-4.146741535119708 && cmax-cmin<=0.625)
    for(const v of crossing.model.topology.vertices.slice(8)){
      assert.deepEqual(v.point[0],[3.375,3.375])
      assert(v.point[2][0]<=1.6898179988986612 && v.point[2][1]>=1.6898179988588709)
    }
    for(const result of [pocket,deep,crossing]){
      const topology=result.model.topology
      const samples=call({op:'brep_nurbs_pocket_edge_bounds',model:result.model,parameters:[0,0.25,0.5,0.75,1],volumeErrorMm3:0.625})
      assert(samples.ok,JSON.stringify(samples.error))
      assert.equal(samples.value.length,topology.edges.length)
      for(const [id,points] of samples.value.entries()){
        const edge=topology.edges[id]
        assert.deepEqual(points[0],topology.vertices[edge.vertices[0]].point)
        assert.deepEqual(points[4],topology.vertices[edge.vertices[1]].point)
        for(const point of points.slice(1,4)){
          for(const [lo,hi] of point) assert(lo<=hi && hi-lo<1e-7)
        }
      }
    }
    const parameterError=call({op:'brep_nurbs_pocket_edge_bounds',model:deep.model,parameters:[1.1],volumeErrorMm3:0.625})
    assert.equal(parameterError.ok,false)
    const forged=structuredClone(crossing.model)
    forged.topology.vertices[8].point[2]=[2,2]
    const replayError=call({op:'brep_nurbs_pocket_edge_bounds',model:forged,parameters:[0.5],volumeErrorMm3:0.625})
    assert.equal(replayError.ok,false)
    assert.match(JSON.stringify(replayError.error),/topology replay/)
    for(const dt of [deep.model.topology,crossing.model.topology]){
      assert.equal(dt.bodies.length,1)
      assert.equal(dt.shells.length,1)
      assert(dt.shells[0].closed)
      assert.deepEqual([dt.vertices.length,dt.edges.length,dt.faces.length],[10,15,7])
      const incidence=dt.edges.map(()=>[0,0])
      for(const f of dt.shells[0].faces){
        const face=dt.faces[f.face]
        assert.equal(face.holes.length,0)
        const ring=dt.loops[face.outer].coedges
        for(const [i,c] of ring.entries()){
          incidence[c.edge][Number(Boolean(f.reversed)!==Boolean(c.reversed))]++
          const next=ring[(i+1)%ring.length]
          assert.equal(dt.edges[c.edge].vertices[c.reversed?0:1],dt.edges[next.edge].vertices[next.reversed?1:0])
        }
      }
      for(const pair of incidence) assert.deepEqual(pair,[1,1])
    }
    const [dmin,dmax]=deep.volumeBoundsMm3
    assert(dmin<=177.584523017-5.5403643859900376 && dmax>=177.647584732-5.538533331114606 && dmax-dmin<=0.625)
    const pt=pocket.model.topology
    assert.equal(pt.bodies.length,1)
    assert.equal(pt.shells.length,1)
    assert(pt.shells[0].closed)
    const uses=pt.edges.map(()=>[0,0])
    let holes=0
    for(const f of pt.shells[0].faces){
      const face=pt.faces[f.face]
      holes+=face.holes.length
      for(const ring of [face.outer,...face.holes]) for(const c of pt.loops[ring].coedges)
        uses[c.edge][Number(Boolean(f.reversed)!==Boolean(c.reversed))]++
    }
    for(const count of uses) assert.deepEqual(count,[1,1])
    assert.equal(holes,1)
    assert.equal(pt.vertices.length-pt.edges.length+pt.faces.length-holes,2)
    const [pmin,pmax]=pocket.volumeBoundsMm3
    assert(pmin<=177.584523017-2.044221621567324 && pmax>=177.647584732-2.043306094075506 && pmax-pmin<=0.625)
    const split=run(value.model,input.middle,'difference')
    const topology=split.model.topology
    assert.equal(topology.bodies.length,2)
    assert.equal(topology.shells.length,2)
    assert(topology.shells.every((shell:{closed:boolean})=>shell.closed))
    for (const [i,body] of topology.bodies.entries()) {
      const shell=topology.shells[body.outerShell]
      const vertices=new Set<number>()
      const edgeUses=new Map<number, number[]>()
      for (const use of shell.faces) {
        const face=topology.faces[use.face]
        for (const ring of [face.outer,...face.holes]) {
          for (const c of topology.loops[ring].coedges) {
            const counts=edgeUses.get(c.edge) ?? [0,0]
            counts[Number(Boolean(use.reversed)!==Boolean(c.reversed))]++
            edgeUses.set(c.edge,counts)
            for (const v of topology.edges[c.edge].vertices) vertices.add(v)
          }
        }
      }
      for (const counts of edgeUses.values()) assert.deepEqual(counts,[1,1])
      assert.equal(vertices.size-edgeUses.size+shell.faces.length,2)
      for (const id of vertices) {
        const [lo,hi]=topology.vertices[id].point[2]
        assert(i===0 ? lo>=2 : lo>=1.25 && hi<=1.5)
      }
    }
    const reference=[[137.0122848165292,137.06287247127213],[14.135095546442516,14.139406154546105]]
    for(const [i,[min,max]] of reference.entries()){
      const [lo,hi]=split.componentVolumeBoundsMm3[i]
      assert(lo<=min && hi>=max)
    }
    const [splitLo,splitHi]=split.volumeBoundsMm3
    assert(splitLo<=reference[0][0]+reference[1][0] && splitHi>=reference[0][1]+reference[1][1] && splitHi-splitLo<=0.625)
    assert.deepEqual(run(split.model,input.middle,'difference'),split)
    assert.deepEqual(run(request.a,split.model,'intersection'),split)
    assert.deepEqual(run(split.model,input.middle,'intersection').volumeBoundsMm3,[0,0])
    const wider=run(split.model,input.wider,'difference')
    const left=run(split.model,input.leftOverlap,'difference')
    assert.deepEqual(left.componentVolumeBoundsMm3[0],split.componentVolumeBoundsMm3[0])
    const both=run(left.model,input.rightOverlap,'difference')
    assert.deepEqual(both,wider)
    const direct=run(value.model,input.wider,'difference')
    assert.deepEqual(wider.model.topology,direct.model.topology)
    assert.deepEqual(wider.componentVolumeBoundsMm3,direct.componentVolumeBoundsMm3)
    for (const [i,[min,max]] of [[130.78975787651984,130.83840003564572],[7.143009710471243,7.145184088093822]].entries()) {
      const [lo,hi]=wider.componentVolumeBoundsMm3[i]
      assert(lo<=min && hi>=max && hi<split.componentVolumeBoundsMm3[i][0])
    }
    assert(wider.volumeBoundsMm3[1]-wider.volumeBoundsMm3[0]<=0.625)
    const triple=run(split.model,input.upperSlot,'difference')
    const tripTopology=triple.model.topology
    assert.equal(tripTopology.bodies.length,3)
    assert.equal(tripTopology.shells.length,3)
    assert.deepEqual(run(triple.model,input.middle,'difference'),triple)
    const cutReferences=[[124.722976358418,124.76971116890039],[14.135095546442516,14.139406154546105],[6.22252693992259,6.224472435710227]]
    for(const [i,body] of tripTopology.bodies.entries()){
      const shell=tripTopology.shells[body.outerShell]
      assert(shell.closed)
      const edges=new Map<number,number[]>()
      const vertices=new Set<number>()
      for(const use of shell.faces){
        for(const c of tripTopology.loops[tripTopology.faces[use.face].outer].coedges){
          const uses=edges.get(c.edge) ?? [0,0]
          uses[Number(Boolean(use.reversed)!==Boolean(c.reversed))]++
          edges.set(c.edge,uses)
          for(const v of tripTopology.edges[c.edge].vertices) vertices.add(v)
        }
      }
      for(const counts of edges.values()) assert.deepEqual(counts,[1,1])
      assert.equal(vertices.size-edges.size+shell.faces.length,2)
      const limits=[[2.25,11.25],[1.25,1.5],[2,2.125]][i]
      for(const id of vertices){
        const [zmin,zmax]=tripTopology.vertices[id].point[2]
        assert(zmin>=limits[0] && zmax<=limits[1])
      }
      const [lo,hi]=triple.componentVolumeBoundsMm3[i]
      assert(lo<=cutReferences[i][0] && hi>=cutReferences[i][1])
    }
    assert(triple.volumeBoundsMm3[1]-triple.volumeBoundsMm3[0]<=0.625)
    const brokenSplit=structuredClone(split.model)
    brokenSplit.topology.shells[1].closed=false
    const invalidSplit=call({...request,a:brokenSplit,b:input.middle,operation:'difference'})
    assert.equal(invalidSplit.ok,false)
    assert.match(JSON.stringify(invalidSplit.error),/topology replay/)
    const clipped=run(value.model,input.below,'difference')
    assert.deepEqual(run(input.above,value.model,'intersection'),clipped)
    assert.deepEqual(run(clipped.model,input.below,'difference'),clipped)
    const empty=run(clipped.model,request.b,'difference')
    assert.equal(empty.model.topology.bodies.length,0)
    assert.deepEqual(empty.volumeBoundsMm3,[0,0])
    const damaged=structuredClone(value.model)
    damaged.topology.shells[0].closed=false
    const rejected=call({...request,a:damaged,b:input.below,operation:'difference'})
    assert.equal(rejected.ok,false)
    assert.match(JSON.stringify(rejected.error),/topology replay/)
    const [lo,hi]=clipped.volumeBoundsMm3
    assert(lo<=163.44942747015244 && hi>=163.50817857709055 && hi-lo<=0.625)
    const outside=run(request.a,request.b,'difference')
    const clippedOutside=run(outside.model,input.below,'difference')
    const [leftLo,leftHi]=clippedOutside.volumeBoundsMm3
    const shortenedCylinder=Math.PI*25*(11.25-1.5)
    assert(leftLo<=shortenedCylinder-163.50817857709055 &&
           leftHi>=shortenedCylinder-163.44942747015244 && leftHi-leftLo<=0.625)
    assert(clippedOutside.model.topology.shells[0].closed)
    const t=clipped.model.topology
    assert.equal(t.bodies.length,1)
    assert(t.shells[0].closed)
    assert.equal(t.vertices.length,2)
    for (const v of t.vertices) assert.deepEqual(v.point[2],[1.5,1.5])
    console.log(JSON.stringify({volume:[lo,hi],clippedDifference:[leftLo,leftHi],crossingVolume:crossing.volumeBoundsMm3,deepPocketVolume:deep.volumeBoundsMm3,expandedPocketVolume:extended.volumeBoundsMm3,sidePocketVolume:pocket.volumeBoundsMm3,tripleVolume:triple.volumeBoundsMm3,tripleComponents:triple.componentVolumeBoundsMm3,splitVolume:split.volumeBoundsMm3,componentVolumes:split.componentVolumeBoundsMm3,ports:t.vertices}))
    return
  }
  if (fixture==='steinmetz-independent') {
    assert.equal(value.model.representation,'independentProfileBoundary')
    const t=value.model.topology
    assert.equal(t.bodies.length,1)
    assert.equal(t.shells.length,1)
    assert(t.shells[0].closed)
    assert.equal(t.vertices.length,2)
    assert.equal(t.faces.length,3)
    assert.equal(t.edges.length,3)
    const uses=t.edges.map(()=>[0,0])
    for (const f of t.shells[0].faces) for (const c of t.loops[t.faces[f.face].outer].coedges)
      uses[c.edge][Number(c.reversed!==f.reversed)]++
    assert(uses.every(([a,b]:number[])=>a===1 && b===1))
    const [lo,hi]=value.volumeBoundsMm3
    assert(lo<=177.584523017 && hi>=177.647584732 && hi-lo<=0.625)
    const swapped=call({...request,a:request.b,b:request.a})
    assert(swapped.ok,JSON.stringify(swapped.error))
    assert.deepEqual(swapped.value,value)
    console.log(JSON.stringify({ports:t.vertices,volume:[lo,hi],orders:2}))
    return
  }
  if (fixture === 'steinmetz-three-cutters') {
    const difference=(a:typeof value.model,b:typeof value.model) => {
      const reply=call({...request,operation:'difference',a,b})
      assert(reply.ok,JSON.stringify(reply.error))
      return reply.value
    }
    if (leaningPair) {
      for (const [i,steep] of input.tilted.entries()) {
        const shallow=input.shallow[i]
        const one=difference(difference(value.model,shallow).model,steep)
        const two=difference(difference(value.model,steep).model,shallow)
        assert.deepEqual(one.model.topology,two.model.topology)
        assert.deepEqual(one.volumeBoundsMm3,two.volumeBoundsMm3)
        assert.equal(one.model.topology.faces.length,12)
        assert(one.model.topology.shells[0].closed)
        const t=one.model.topology
        const ridges=t.edges.flatMap((edge:{curve:string},id:number)=>edge.curve==='plane-plane:section'?[id]:[])
        assert.equal(ridges.length,1)
        const slopes:number[]=[]
        for (const face of t.faces) {
          const ring=t.loops[face.outer].coedges
          if (!ring.some((c:{edge:number})=>c.edge===ridges[0])) continue
          const points=(face.surface.controlPoints as number[][][]).flat()
          const a=points.reduce((a,b)=>a[0]<b[0]?a:b)
          const b=points.reduce((a,b)=>a[0]>b[0]?a:b)
          const k=(b[1]-a[1])/(b[0]-a[0])
          slopes.push(k)
          for (const c of ring) for (const id of t.edges[c.edge].vertices) {
            const [x,y]=t.vertices[id].point
            const ends=[k*x[0],k*x[1]]
            assert(y[0]<=Math.max(...ends) && y[1]>=Math.min(...ends))
          }
        }
        assert.deepEqual(slopes.sort((a,b)=>a-b),i===0?[-1/8,-1/16]:[1/16,1/8])
        const [lo,hi]=one.volumeBoundsMm3
        assert(lo<=5.960005282478207 && hi>=5.960277966304503 && hi-lo<=request.volumeErrorMm3)
        console.log(JSON.stringify({steepSlope:i===0?-1/8:1/8,volume:[lo,hi]}))
      }
      return
    }
    if (centralPair) {
      const [a,b]=input.tilted
      const result=difference(difference(value.model,a).model,b)
      const reversed=difference(difference(value.model,b).model,a)
      assert.deepEqual(result.model.topology,reversed.model.topology)
      assert.deepEqual(result.volumeBoundsMm3,reversed.volumeBoundsMm3)
      assert.equal(result.model.topology.faces.length,12)
      assert(result.model.topology.shells[0].closed)
      const [lo,hi]=result.volumeBoundsMm3
      assert(lo<=5.261252852501812 && hi>=5.261523561951314 && hi-lo<=request.volumeErrorMm3)
      // The horizontal plane touches only their common ridge.
      assert.deepEqual(difference(result.model,input.cutter),result)
      console.log(JSON.stringify({centralPair:result.volumeBoundsMm3}))
      return
    }
    const flat=difference(value.model,input.cutter)
    let previousThree: typeof value | undefined
    for (const tilt of input.tilted) {
      const crossed=difference(flat.model,tilt)
      // A weaker horizontal cut and an identical inclined cut preserve both
      // proven faces. A tighter horizontal cut moves their common edge.
      assert.deepEqual(difference(crossed.model,input.moved[1]),crossed)
      assert.deepEqual(difference(crossed.model,tilt),crossed)
      const tighter=difference(crossed.model,input.moved[0])
      const direct=difference(difference(value.model,input.moved[0]).model,tilt)
      assert.deepEqual(tighter.model.topology,direct.model.topology)
      assert.deepEqual(tighter.volumeBoundsMm3,direct.volumeBoundsMm3)
      // Both slopes and the lower flat cut expose distinct boundary faces.
      const opposite = tilt === input.tilted[0] ? input.tilted[1] : input.tilted[0]
      const three = difference(tighter.model,opposite)
      const t = three.model.topology
      assert.equal(t.bodies.length,1)
      assert.equal(t.shells.length,1)
      assert(t.shells[t.bodies[0].outerShell].closed)
      assert.equal(t.faces.length,13)
      const ridges=t.edges.filter((e:{curve:string})=>e.curve==='plane-plane:section')
      assert.equal(ridges.length,2)
      for (const x of [-0.5,0.5]) {
        const ridge=ridges.find((e:{vertices:number[]})=>e.vertices.every(id=>
          t.vertices[id].point[0].every((v:number)=>v===x)))
        assert(ridge)
        const ends = ridge.vertices.map((id:number)=>t.vertices[id].point).sort((a:number[][],b:number[][])=>a[2][0]-b[2][0])
        for (const point of ends) assert.deepEqual(point[1],[-1/16,-1/16])
        const bottom=-Math.sqrt(0.75**2-(1/16)**2)
        assert(ends[0][2][0]<=bottom && bottom<=ends[0][2][1])
        assert.deepEqual(ends[1][2],[2.25,2.25])
      }
      const uses=t.edges.map(()=>[0,0])
      for (const face of t.shells[0].faces) for (const c of t.loops[t.faces[face.face].outer].coedges)
        uses[c.edge][Number(c.reversed!==face.reversed)]++
      assert(uses.every(([a,b]:number[])=>a===1 && b===1))
      // Bound the union area of the two rectangular slices at s = -y.
      const area=(s:number,limit:number)=>{
        const w=2*Math.min(Math.sqrt(Math.max(0,1-s*s)),limit)
        const z=Math.sqrt(Math.max(0,0.75**2-s*s))
        return w*(2-Math.max(0,z-0.25))+2*z*Math.min(4,2*limit)
      }
      let lower=0, upper=0
      const step=(1-1/16)/65536
      for (let i=0;i<65536;i++) {
        const a=1/16+i*step, b=a+step
        lower+=step*area(b,8*a)
        upper+=step*area(a,8*b)
      }
      const [lo,hi]=three.volumeBoundsMm3
      assert(lo<=lower && upper<=hi && hi-lo<=request.volumeErrorMm3,JSON.stringify({lo,hi,lower,upper}))
      if (previousThree) {
        assert.deepEqual(t,previousThree.model.topology)
        assert.deepEqual(three.volumeBoundsMm3,previousThree.volumeBoundsMm3)
      }
      if (replayThree) {
        assert.deepEqual(difference(three.model,opposite),three)
        const clipped=difference(three.model,input.offsets[0])
        assert.deepEqual(clipped,difference(value.model,input.offsets[0]))
        const damaged=structuredClone(three.model)
        damaged.topology.shells[0].closed=false
        const bad=call({...request,operation:'difference',a:damaged,b:opposite})
        assert.equal(bad.ok,false)
        assert.match(JSON.stringify(bad.error),/topology replay/)
      }
      previousThree=three
      const final=difference(tighter.model,input.offsets[0])
      const single=difference(value.model,input.offsets[0])
      assert.deepEqual(final,single)
      const damaged=structuredClone(crossed.model)
      damaged.topology.shells[0].closed=false
      const rejected=call({...request,operation:'difference',a:damaged,b:tilt})
      assert.equal(rejected.ok,false)
      assert.match(JSON.stringify(rejected.error),/topology replay/)
      console.log(JSON.stringify({three:three.volumeBoundsMm3,faces:t.faces.length,moved:tighter.volumeBoundsMm3,final:final.volumeBoundsMm3}))
    }
    return
  }
  if (fixture === 'steinmetz-exact-wall') {
    for (const [i,tilted] of input.tilted.entries()) {
      const slope=[-0.125,0.125][i], h=9/64, z=Math.sqrt(0.75**2-h*h)
      for (const [a,b] of [[input.cutter,tilted],[tilted,input.cutter]]) {
        const one=call({...request,operation:'difference',a:value.model,b:a})
        assert(one.ok,JSON.stringify(one.error))
        const two=call({...request,operation:'difference',a:one.value.model,b})
        assert(two.ok,JSON.stringify(two.error))
        const t=two.value.model.topology
        assert.equal(t.bodies.length,1)
        assert(t.shells[t.bodies[0].outerShell].closed)
        const ridge=t.edges.find((e:{curve:string})=>e.curve==='plane-plane:section')
        for (const height of [-z,z]) {
          const ids=t.vertices.flatMap(({point:p}:{point:number[][]},id:number)=>
            p[0][0]===h/slope && p[0][1]===h/slope && p[1][0]===h && p[1][1]===h &&
            p[2][0]<=height && height<=p[2][1] ? [id] : [])
          assert.equal(ids.length,1)
          assert(ridge.vertices.includes(ids[0]))
        }
        const uses=t.edges.map(()=>[0,0])
        for (const use of t.shells[0].faces) for (const c of t.loops[t.faces[use.face].outer].coedges)
          uses[c.edge][Number(c.reversed!==use.reversed)]++
        assert(uses.every(([a,b]:number[])=>a===1 && b===1))
        const [lo,hi]=two.value.volumeBoundsMm3
        assert(lo<=6.7487586016683005 && 6.748909058963418<=hi && hi-lo<=request.volumeErrorMm3)
        console.log(JSON.stringify({slope,vertices:t.vertices.length,faces:t.faces.length,volumeBoundsMm3:two.value.volumeBoundsMm3}))
      }
    }
    return
  }
  if (['steinmetz-third-cutter','steinmetz-offset-third-cutter','steinmetz-inclined-third-cutter','steinmetz-crossed-third-cutters','steinmetz-moved-ridge'].includes(fixture)) {
    const cut = call({...request, a:value.model, b:input.cutter, operation:'difference'})
    assert(cut.ok, JSON.stringify(cut.error))
    const t = cut.value.model.topology
    assert.equal(t.bodies.length, 1)
    assert.equal(t.shells.length, 1)
    assert(t.shells[t.bodies[0].outerShell].closed)
    const uses = t.edges.map(() => [0, 0])
    for (const face of t.shells[0].faces) {
      for (const c of t.loops[t.faces[face.face].outer].coedges)
        uses[c.edge][Number(c.reversed !== face.reversed)]++
    }
    assert(uses.every(([a,b]: number[]) => a === 1 && b === 1))
    const points = t.vertices.map((v: {point:number[][]}) => v.point)
    assert(points.every((p: number[][]) => p[1][1] <= 0))
    const capEdges = t.edges.filter((e: {curve:string}) => e.curve === 'symmetry-plane:section')
    assert(capEdges.length >= 4)
    for (const edge of capEdges)
      for (const vertex of edge.vertices) assert.deepEqual(points[vertex][1], [0,0])
    // The plane y=0 bisects each source and their overlap by reflection.
    const [lo, hi] = cut.value.volumeBoundsMm3
    assert(lo <= (4.25*Math.PI - 0.969590417)/2)
    assert(hi >= (4.25*Math.PI - 0.9695049371)/2)
    assert(hi-lo <= request.volumeErrorMm3)
    console.log(JSON.stringify({level:0, solidCount:t.bodies.length, volumeBoundsMm3:[lo, hi]}))
    if (fixture === 'steinmetz-moved-ridge') {
      function reference(level:number) {
        // Above the horizontal plane, the inclined half contains the part of
        // each rectangle with x >= 8y (up to reflection). Bound its union at
        // each station using profile extents and the clipping coordinate.
        function area(absY:number, threshold:number) {
          const x=Math.sqrt(1-absY**2), z=Math.sqrt(0.75**2-absY**2)
          const a=Math.min(2*x,Math.max(0,x-threshold))
          const b=Math.min(4,Math.max(0,2-threshold))
          return 2*a+2*z*b-a*(z-0.25)
        }
        let lower=0,upper=0
        const stops=level<0?[level,0,0.25]:[level,0.25]
        for(let band=1;band<stops.length;band++) {
          const dy=(stops[band]-stops[band-1])/16384
          for(let j=0;j<16384;j++) {
            const a=stops[band-1]+j*dy,b=a+dy
            lower+=dy*area(Math.max(Math.abs(a),Math.abs(b)),8*b)
            upper+=dy*area(Math.min(Math.abs(a),Math.abs(b)),8*a)
          }
        }
        return [(4.25*Math.PI-0.969590417)/2-upper,(4.25*Math.PI-0.9695049371)/2-lower]
      }
      for (const [i,level] of [-0.0625,0.0625,-0.1875,0.1875].entries()) {
        const [refLo,refHi]=reference(level)
        const flat = input.moved[i]
        for (const [j,tilt] of input.tilted.entries()) {
          const slope = [-0.125,0.125][j]
          for (const [first, second] of [[flat,tilt],[tilt,flat]]) {
            const one = call({...request,operation:'difference',a:value.model,b:first})
            assert(one.ok,JSON.stringify(one.error))
            const two = call({...request,operation:'difference',a:one.value.model,b:second})
            assert(two.ok,JSON.stringify(two.error))
            const {model,volumeBoundsMm3:[lo,hi]} = two.value
            assert(lo<=refLo && hi>=refHi && hi-lo<=request.volumeErrorMm3)
            const t=model.topology
            assert.equal(t.bodies.length,1)
            assert(t.shells[t.bodies[0].outerShell].closed)
            const edge=t.edges.find((e:{curve:string})=>e.curve==='plane-plane:section')
            assert(edge)
            const roof=Math.sqrt(0.75**2-level**2)
            const top=Math.abs(level/slope)>Math.sqrt(1-level**2)?roof:2.25
            for (const z of [-roof,top])
              assert(edge.vertices.some((v:number)=>t.vertices[v].point.every(([a,b]:number[],d:number)=>{
                const target=[level/slope,level,z][d]
                return a<=target && target<=b && b-a<1e-7
              })))
            const ridgeId=t.edges.indexOf(edge)
            const incidence=t.edges.map(()=>[0,0])
            const planes=[]
            for (const use of t.shells[0].faces) {
              const face=t.faces[use.face]
              for (const c of t.loops[face.outer].coedges) {
                incidence[c.edge][Number(c.reversed!==use.reversed)]++
                if (c.edge===ridgeId) planes.push(face.surface.controlPoints.flat())
              }
            }
            assert(incidence.every(([a,b]:number[])=>a===1 && b===1))
            assert.equal(planes.length,2)
            assert(planes.some(points=>points.every((p:number[])=>p[1]===level)))
            assert(planes.some(points=>points.every((p:number[])=>p[1]===slope*p[0])))
            console.log(JSON.stringify({level,slope,faces:t.faces.length,volumeBoundsMm3:[lo,hi]}))
          }
        }
      }
      return
    }
    if (fixture === 'steinmetz-crossed-third-cutters') {
      // At y=-s the additional cut removes the part of the union lying
      // beyond |x|=8s on one side. These sections shrink by inclusion.
      const area = (s:number) => {
        const x = Math.sqrt(1-s*s), z = Math.sqrt(0.75**2-s*s)
        const a = Math.max(0,x-8*s), b = Math.max(0,2-8*s)
        return 2*a + 2*z*b - a*(z-0.25)
      }
      const step=0.25/65536
      let wedgeLo=0, wedgeHi=0
      for (let j=0;j<65536;j++) {
        wedgeLo+=step*area((j+1)*step)
        wedgeHi+=step*area(j*step)
      }
      for (const [i,tilted] of input.tilted.entries()) {
        const slope = [-0.125,0.125][i]
        for (const [first,second] of [[input.cutter,tilted],[tilted,input.cutter]]) {
          const one=call({...request,operation:'difference',a:value.model,b:first})
          assert(one.ok,JSON.stringify(one.error))
          const two=call({...request,operation:'difference',a:one.value.model,b:second})
          assert(two.ok,JSON.stringify(two.error))
          const [l,h]=two.value.volumeBoundsMm3
          assert(l <= (4.25*Math.PI-0.969590417)/2-wedgeHi)
          assert(h >= (4.25*Math.PI-0.9695049371)/2-wedgeLo)
          assert(h-l <= request.volumeErrorMm3)
          const t=two.value.model.topology
          assert.equal(t.bodies.length,1)
          assert.equal(t.shells.length,1)
          assert(t.shells[0].closed)
          const center=(vertex:number,z:number) => t.vertices[vertex].point.every(
            ([a,b]:number[],i:number) => a <= (i===2?z:0) && (i===2?z:0) <= b && b-a<1e-7)
          const seam=t.edges.findIndex(({vertices:[a,b]}:{vertices:number[]}) =>
            (center(a,-0.75)&&center(b,2.25))||(center(b,-0.75)&&center(a,2.25)))
          assert(seam>=0,'missing shared edge between the two section planes')
          const adjacent = t.faces.filter((f:{outer:number}) =>
            t.loops[f.outer].coedges.some((c:{edge:number})=>c.edge===seam))
          assert.equal(adjacent.length,2)
          for (const k of [0,slope]) assert(adjacent.some((f:{surface:{controlPoints:number[][][]}}) =>
            f.surface.controlPoints.flat().every(([x,y])=>y===k*x)))
          console.log(JSON.stringify({slope,closedBodies:t.bodies.length,faces:t.faces.length,volumeBoundsMm3:[l,h]}))
          const uses=t.edges.map(()=>[0,0])
          for (const f of t.shells[0].faces)
            for (const c of t.loops[t.faces[f.face].outer].coedges)
              uses[c.edge][Number(c.reversed!==f.reversed)]++
          assert(uses.every(([a,b]:number[])=>a===1 && b===1))
        }
      }
      return
    }
    if (fixture === 'steinmetz-inclined-third-cutter') {
      for (const [i,k] of [-0.125,0.125].entries()) {
        const inclined = call({...request, operation:'difference', a:value.model, b:input.tilted[i]})
        assert(inclined.ok, JSON.stringify(inclined.error))
        const t = inclined.value.model.topology
        assert.equal(t.bodies.length, 1)
        assert(t.shells[t.bodies[0].outerShell].closed)
        assert.deepEqual(inclined.value.volumeBoundsMm3, cut.value.volumeBoundsMm3)
        const x = 1/Math.sqrt(1+k*k), z = Math.sqrt(0.75**2-(k*x)**2)
        for (const sign of [-1,1]) {
          const corner = [sign*x, sign*k*x, z]
          assert(t.vertices.some(({point}:{point:number[][]}) =>
            point.every(([lo,hi],j) => lo <= corner[j] && corner[j] <= hi)))
        }
        const uses=t.edges.map(() => [0,0])
        for (const use of t.shells[0].faces)
          for (const coedge of t.loops[t.faces[use.face].outer].coedges)
            uses[coedge.edge][Number(coedge.reversed !== use.reversed)]++
        assert(uses.every(([a,b]:number[]) => a === 1 && b === 1))
        console.log(JSON.stringify({slope:k,closedBodies:t.bodies.length,volumeBoundsMm3:inclined.value.volumeBoundsMm3}))
        const mixed = call({...request,operation:'difference',a:inclined.value.model,b:input.cutter})
        assert(mixed.ok,JSON.stringify(mixed.error))
      }
    }
    if (fixture === 'steinmetz-offset-third-cutter') {
      assert.equal(input.offsets.length, 2)
      // At fixed y the material is a union of two shrinking rectangles.
      // Right and left endpoint sums enclose the added or removed slice.
      const step = 0.25 / 4096
      const area = (y: number) => {
        const x = Math.sqrt(1-y*y), z = Math.sqrt(0.75**2-y*y)
        return 4*x + 8*z - 2*x*(z-0.25)
      }
      let lowerSlice = 0, upperSlice = 0
      for (let j = 0; j < 4096; j++) {
        lowerSlice += step*area((j+1)*step)
        upperSlice += step*area(j*step)
      }
      const volumes = []
      const sections = []
      for (const [i, cutter] of input.offsets.entries()) {
        const level = i === 0 ? -0.25 : 0.25
        const result = call({...request, a:value.model, b:cutter, operation:'difference'})
        assert(result.ok, JSON.stringify(result.error))
        const v = result.value
        assert.equal(v.model.topology.bodies.length, 1)
        assert(v.model.topology.shells[0].closed)
        assert(v.model.topology.vertices.every((p:{point:number[][]}) => p.point[1][1] <= level))
        const [low, high] = v.volumeBoundsMm3
        assert(high-low <= request.volumeErrorMm3)
        assert(level < 0 ? high < lo : low > hi)
        const min = (4.25*Math.PI-0.969590417)/2 + (level < 0 ? -upperSlice : lowerSlice)
        const max = (4.25*Math.PI-0.9695049371)/2 + (level < 0 ? -lowerSlice : upperSlice)
        assert(low <= min && max <= high)
        // On y=level, both circular walls meet at these two upper corners.
        const x = Math.sqrt(1-level*level), z = Math.sqrt(0.75**2-level*level)
        for (const coordinate of [-x,x]) {
          assert(v.model.topology.vertices.some(({point:p}:{point:number[][]}) =>
            p[1][0] === level && p[1][1] === level &&
            p[0][0] <= coordinate && coordinate <= p[0][1] && p[2][0] <= z && z <= p[2][1]))
        }
        console.log(JSON.stringify({level, solidCount:v.model.topology.bodies.length, volumeBoundsMm3:[low, high]}))
        volumes.push([low, high])
        sections.push(v)
      }
      for (const [first, second] of [[0,1], [1,0], [0,0]]) {
        const next = call({...request, operation:'difference', a:sections[first].model, b:input.offsets[second]})
        assert(next.ok, JSON.stringify(next.error))
        assert.deepEqual(next.value, sections[0])
      }
      const damaged = structuredClone(sections[0].model)
      damaged.topology.shells[0].closed = false
      const invalid = call({...request, operation:'difference', a:damaged, b:input.cutter})
      assert.equal(invalid.ok, false)
      assert.match(JSON.stringify(invalid.error), /topology replay/)
      // Reflection maps the upper slice at +d onto the lower slice at -d.
      assert(volumes[0][0]+volumes[1][0] <= 4.25*Math.PI-0.969590417)
      assert(volumes[0][1]+volumes[1][1] >= 4.25*Math.PI-0.9695049371)
    }
    return
  }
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
  if (unequalMaterial) {
    const aVolume = (independentMaterial?250:2) * Math.PI, bVolume = (independentMaterial?281.25:2.25) * Math.PI
    const ref = independentMaterial ? [177.584523017,177.647584732] : [0.96950493,0.96959042]
    const intersection = (ref[0]+ref[1])/2
    const oracleRadius = (ref[1]-ref[0])/2
    type Body = typeof value.model
    function check(operation: string, result: typeof value, expected: number, count: number) {
      const {model, volumeBoundsMm3: [lo, hi]} = result
      expected *= materialScale
      const uncertainty = count * oracleRadius * materialScale
      assert(lo <= expected - uncertainty && expected + uncertainty <= hi && hi - lo <= request.volumeErrorMm3)
      const t = model.topology
      assert.equal(t.bodies.length, count)
      assert.equal(t.shells.length, count)
      const uses = t.edges.map(() => [0, 0])
      for (const shell of t.shells) {
        assert(shell.closed)
        if (independentMaterial) {
          const edges=new Set<number>(), vertices=new Set<number>()
          let holes=0
          for (const use of shell.faces) {
            const face=t.faces[use.face]
            holes+=face.holes.length
            for (const loop of [face.outer,...face.holes]) for (const coedge of t.loops[loop].coedges) {
              edges.add(coedge.edge)
              for (const v of t.edges[coedge.edge].vertices) vertices.add(v)
            }
          }
          assert.equal(vertices.size-edges.size+shell.faces.length-holes,2)
        }
        for (const face of shell.faces) {
          for (const ring of [t.faces[face.face].outer,...t.faces[face.face].holes]) for (const edge of t.loops[ring].coedges)
            uses[edge.edge][Number(edge.reversed !== face.reversed)]++
        }
      }
      assert(uses.every(([a,b]: number[]) => a === 1 && b === 1))
      console.log(JSON.stringify({operation, closedBodies:count, volumeBoundsMm3:[lo,hi]}))
      return model
    }
    function run(operation: string, a: Body, b: Body, expected: number, count: number) {
      const response = call({...request, operation, a, b})
      assert(response.ok, JSON.stringify(response.error))
      return check(operation, response.value, expected, count)
    }
    const common = check('intersection', value, intersection, 1)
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
