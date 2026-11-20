import {expect,it} from 'vitest'
import {mainSolidExpectation,mainSolidResult,type MainSolidJob} from '../src/kernel/mainSolidProtocol'
import {MainSolidWorkerClient} from '../src/kernel/mainSolidWorkerClient'

const mesh={positions:[0,0,0,1,0,0,0,1,0],indices:[0,1,2]}
const source={id:'source',brep:{topologyIds:{bodies:['b:source']}},mesh}
const job={kind:'cuboidBlendPreview',body:source,vertexSetbacks:Array.from({length:8},()=>[0.875,1,1.125])} as unknown as Extract<MainSolidJob,{kind:'cuboidBlendPreview'}>
const model={topologyIds:{bodies:['b:preview']}}
const result={
 sourceBodyIdentity:'b:source',
 body:{...source,brep:model},
 evidence:{model,qualification:{status:'preview-only',commitAllowed:false}},
}

it('requires the requested source identity, bounded display indices and preview-only qualification',()=>{
 const expectation=mainSolidExpectation(job)
 expect(mainSolidResult(expectation,result)).toBe(true)
 expect(mainSolidResult(expectation,null)).toBe(false)
 for(const invalid of [
  {...result,sourceBodyIdentity:'b:other'},
  {...result,body:{...result.body,id:'other'}},
  {...result,evidence:{...result.evidence,model:{topologyIds:{bodies:['b:other']}}}},
  {...result,evidence:{...result.evidence,qualification:{status:'qualified',commitAllowed:true}}},
  {...result,body:{...result.body,mesh:{...mesh,indices:[0,1,3]}}},
  {...result,body:{...result.body,mesh:{...mesh,positions:[Infinity,0,0,1,0,0,0,1,0]}}},
 ]) expect(mainSolidResult(expectation,invalid)).toBe(false)
})

it('discards a cancelled cuboid preview even after a replacement starts',async()=>{
 const ports:any[]=[]
 const client=new MainSolidWorkerClient(()=>{
  const port:any={onmessage:null,onerror:null,onmessageerror:null,postMessage(m:unknown){this.request=m},terminate(){}}
  ports.push(port)
  return port
 })
 try{
  const first=client.run(job)
  const cancelled=expect(first).rejects.toMatchObject({name:'AbortError'})
  const {request:old,onmessage:deliverLate}=ports[0]
  client.cancel()
  await cancelled
  const retry=client.run(job)
  let settled=false
  void retry.then(()=>{settled=true})
  deliverLate({data:{version:1,id:old.id,kind:job.kind,ok:true,result}})
  await Promise.resolve()
  expect(settled).toBe(false)
  const current=ports.at(-1)
  expect(current.request.job.vertexSetbacks).toEqual(job.vertexSetbacks)
  current.onmessage({data:{version:1,id:current.request.id,kind:job.kind,ok:true,result}})
  await expect(retry).resolves.toEqual(result)
 }finally{
  client.dispose()
 }
})

it('accepts qualified geometry only for a qualification request with complete proof counts',()=>{
 const qualified={...result,evidence:{model,qualification:{
  status:'qualified',commitAllowed:true,seams:96,faces:42,facePairs:861,curvatureUpper:9.99,
 }}}
 const expectation=mainSolidExpectation({...job,qualify:true})
 expect(mainSolidResult(expectation,qualified)).toBe(true)
 expect(mainSolidResult(expectation,result)).toBe(false)
 expect(mainSolidResult(mainSolidExpectation(job),qualified)).toBe(false)
 for(const invalid of [{curvatureUpper:10.01},{seams:95},{faces:41},{facePairs:860}]){
  expect(mainSolidResult(expectation,{...qualified,evidence:{model,qualification:{
   ...qualified.evidence.qualification,...invalid,
  }}})).toBe(false)
 }
})
