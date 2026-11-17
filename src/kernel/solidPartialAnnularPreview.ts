import type {DirectBody} from '../app/directModeling'
import {normalizePolygonMesh} from './geometry/polygon'
import {type CuboidVertexSetbacks,cuboidBlendPreview,qualifyCuboidBlend,circularRimG2Preview,partialAnnularPreview,tessellateNurbsBrep} from './geometry/brep'

/** Construct display geometry and carry its unresolved qualification explicitly. */
export function solidPartialAnnularPreview(body: DirectBody, edge: number, radius: number) {
  if (!body.brep) throw Error('Select a B-rep body for a circular edge preview.')
  const evidence = partialAnnularPreview(body.brep, edge, radius)
  if (evidence.qualification.status !== 'preview-only' || evidence.qualification.commitAllowed !== false)
    throw Error('The partial circular preview returned an unexpected qualification status.')
  const previewBody: DirectBody = { ...body, brep: evidence.model, mesh: tessellateNurbsBrep(evidence.model, 12) }
  return { body: previewBody, evidence }
}

export function solidCircularRimG2Preview(body:DirectBody,edges:number[],setback:number) {
 const sourceBodyIdentity=body.brep?.topologyIds?.bodies[0]
 if(!body.brep||!sourceBodyIdentity)throw Error('Select an identified B-rep body for a circular rim preview.')
 const {displayMesh,...evidence}=circularRimG2Preview(body.brep,edges,setback)
 const qualification=evidence.qualification
 if (!(qualification.status==='preview-only' && qualification.commitAllowed===false
        && qualification.globalEmbeddingProof==='unqualified' && (qualification.boundaryAgreement==='within-tolerance'||qualification.boundaryAgreement==='exact'))
     && !(qualification.status==='qualified' && qualification.commitAllowed===true
        && qualification.globalEmbeddingProof==='proven' && qualification.boundaryAgreement==='exact'))
  throw Error('The G2 rim preview returned an unexpected qualification status.')
 const previewBody:DirectBody={...body,brep:evidence.model,mesh:displayMesh ? normalizePolygonMesh(displayMesh) : tessellateNurbsBrep(evidence.model,12)}
 return {body:previewBody,evidence,sourceBodyIdentity}
}

export function solidCuboidBlendPreview(body:DirectBody,vertexSetbacks:CuboidVertexSetbacks,qualify=false) {
 const sourceBodyIdentity=body.brep?.topologyIds?.bodies[0]
 if(!body.brep||!sourceBodyIdentity)throw Error('Select an identified B-rep body for a cuboid blend preview.')
 const {displayMesh,...evidence}=qualify?qualifyCuboidBlend(body.brep,vertexSetbacks):cuboidBlendPreview(body.brep,vertexSetbacks)
 if((evidence.qualification.status==='qualified')!==qualify||evidence.qualification.commitAllowed!==qualify)
  throw Error('The cuboid blend returned an unexpected qualification status.')
 const previewBody:DirectBody={...body,brep:evidence.model,mesh:normalizePolygonMesh(displayMesh)}
 return {body:previewBody,evidence,sourceBodyIdentity}
}
