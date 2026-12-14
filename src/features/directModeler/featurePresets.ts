import type { DirectBody } from '../../app/directModeling'
import type { RidgeHistory, BoreHistory } from '../../app/directFeatureHistory'
import type { BorePlan, BoreEnd, RidgeStock, RidgeFillet } from '../../kernel/geometry/brep'

export function roofStock(sides: number, halfWidth: number, apexZ: number, rimZ: number): RidgeStock {
  if (!Number.isSafeInteger(sides) || sides < 3 || sides > 16) throw Error('Expected 3 to 16 rim vertices.')
  const rim: RidgeStock['rim'] = []
  for (let i = 0; i < sides; i++) {
    const angle = (2 * Math.PI * (i + 0.5)) / sides - Math.PI
    const radius = halfWidth / Math.cos(Math.PI / sides)
    const xy = (v: number) => (Math.abs(v) < 1e-14 ? 0 : Number(v.toPrecision(15)))
    rim.push([xy(radius * Math.cos(angle)), xy(radius * Math.sin(angle)), rimZ])
  }
  return { apex: [0, 0, apexZ], baseZMm: 0, toleranceMm: 1e-7, rim }
}
export function cornerPreset(): RidgeHistory {
  const plan: RidgeFillet = { radiiMm: [7, 1, 8, 0.75], transitionMm: [3, 8], trimToWalls: true }
  return { format: 'brep-feature/1', kind: 'ridge', stock: roofStock(4, 12, 18, 6), revisions: [plan], cursor: 0 }
}
export function spinnerPreset(): BoreHistory {
  return {
    format: 'brep-feature/1',
    kind: 'bore',
    cursor: 0,
    stock: {
      kind: 'gear',
      teeth: 32,
      module: 1.5,
      height: 10,
      helixAngle: -35,
      herringbone: true,
      bore: 42,
      clearance: 0.1,
      backlash: 0.05,
    },
    revisions: [
      {
        boreRadiusMm: 22,
        cutHeightMm: 10,
        ends: [
          { kind: 'round', radiusMm: 0.08 },
          { kind: 'round', radiusMm: 0.1 },
        ],
        channel: { radiiMm: [22.15, 22.25], zMm: [0.4, 9.6] },
      },
    ],
  }
}
export function sleevePreset(): BoreHistory {
  const plan: BorePlan = {
    boreRadiusMm: 5,
    ends: [
      { kind: 'round', radiusMm: 0.75 },
      { kind: 'chamfer', widthMm: 1, depthMm: 1 },
    ],
  }
  return {
    format: 'brep-feature/1',
    kind: 'bore',
    cursor: 0,
    stock: { kind: 'tube', origin: [0, 0, 0], axis: [0, 0, 1], innerRadius: 5, outerRadius: 12, height: 10 },
    revisions: [plan],
  }
}
export function eligibleFeatureBody(body?: DirectBody | null) {
  return (
    !!body?.brep &&
    !body.instance &&
    !body.livePattern &&
    !body.exactFullRound &&
    !body.directJournal &&
    body.brep.bodies.length === 1
  )
}

/** Offer only an initial dimension from rim vertices. The kernel verifies
 * every wall and both caps, including non-circular or eccentric holes. */
export function selectedBore(body: DirectBody): BoreHistory {
  if (!eligibleFeatureBody(body) || !body.brep) throw Error('Select an independent B-rep body.')
  const stock = body.brep
  const hole = stock.faces.find(f => f.holes.length === 1)?.holes[0]
  const coedge = hole === undefined ? undefined : stock.loops[hole]?.coedges[0]
  const edge = coedge && stock.edges[coedge.edge]
  const v = edge && stock.vertices[edge.vertices[0]]?.point
  const r = v ? Number(Math.hypot(v[0], v[1]).toPrecision(13)) : 5
  const d = Number((r / 100).toPrecision(4))
  return {
    format: 'brep-feature/1',
    kind: 'bore',
    cursor: 0,
    stock,
    revisions: [
      {
        boreRadiusMm: r,
        ends: [
          { kind: 'round', radiusMm: d },
          { kind: 'round', radiusMm: d },
        ],
      },
    ],
  }
}
export function endPreset(kind: BoreEnd['kind'], r: number): BoreEnd {
  const d = Number((r / 100).toPrecision(4))
  switch (kind) {
    case 'sharp':
      return { kind }
    case 'round':
      return { kind, radiusMm: d }
    case 'chamfer':
      return { kind, widthMm: d, depthMm: d }
    case 'counterbore':
      return { kind, radiusMm: r + d, depthMm: d }
  }
}
