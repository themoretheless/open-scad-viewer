import { matchesDirectJournal, journalSteps, priorEditKey } from '../../../app/directJournal'
import { sameFeatureData as same } from '../../../app/directFeatureHistory'
import type { DirectEditRequest, DirectEditPreview } from '../../directEditPreview'
import type { DirectChange, DirectDocument, DirectReport, DirectOperation } from '../../geometry/brep/directEdit'
import type { NurbsBrep } from '../../geometry/brep/core'
import { assertBrepMeshBounds } from '../../brepMeshBounds'
import { toothMatches } from './gearTooth'
import { roundsMatch } from './roundEdit'
import { closedModel, previewMesh } from './retainedCad'

function changeMatches(change: DirectChange, record: DirectChange<string>, model: NurbsBrep) {
  if (change.type === 'revise' && record.type === 'revise') {
    const { dependents, ...own } = record
    return same(change, own) && (dependents === undefined || Array.isArray(dependents))
  }
  if (change.type !== 'append') return same(change, record)
  if (record.type !== 'append' || record.id !== change.id || !record.dependsOn || !change.edit) return false
  const edit = { ...change.edit }
  if ('face' in edit && typeof edit.face === 'number') edit.face = model.topologyIds?.faces[edit.face] ?? ''
  if ('edge' in edit && typeof edit.edge === 'number') edit.edge = model.topologyIds?.edges[edit.edge] ?? ''
  const vertex = (x: string | number) => (typeof x === 'string' ? x : (model.topologyIds?.vertices[x] ?? ''))
  if (edit.kind === 'merge-grid' || edit.kind === 'reface' || edit.kind === 'resize-round')
    edit.faceIds = edit.faceIds.map(id => (typeof id === 'number' ? (model.topologyIds?.faces[id] ?? '') : id))
  if (edit.kind === 'blend')
    edit.edges = edit.edges.map(item => {
      const edge = typeof item.edge === 'string' ? item.edge : (model.topologyIds?.edges[item.edge] ?? '')
      if (item.kind === 'round') return { ...item, edge }
      const face = typeof item.face === 'string' ? item.face : (model.topologyIds?.faces[item.face] ?? '')
      return { ...item, edge, face }
    })
  if (edit.kind === 'split-face') edit.vertices = edit.vertices.map(vertex)
  if (edit.kind === 'join-edges') edit.vertex = vertex(edit.vertex)
  return same(edit, record.edit) && (change.dependsOn ?? []).every(s => record.dependsOn!.includes(s))
}

function matches(req: DirectEditRequest, p: DirectEditPreview, d: DirectDocument) {
  const { events, cursor, source } = d
  if (req.action !== 'edit') {
    if (p.targetId !== null || p.prior !== null || p.analysis !== null) return false
    if (req.action === 'open') return same(req.journal, d)
    return req.action === 'create' && events.length === 0 && cursor === 0 && same(source, req.stock)
  }
  if (!req.id || p.targetId !== req.id || p.prior !== priorEditKey(req.model, req.journal)) return false
  const { command: c, journal: old } = req
  if (old ? d.root !== old.root || !same(old.source, source) : !same(req.model, source)) return false
  const start = old?.cursor ?? 0,
    priorEvents = old?.events ?? []
  if (c.action === 'commit') {
    return (
      p.analysis === null &&
      cursor === start + 1 &&
      events.length === cursor &&
      same(events.slice(0, start), priorEvents.slice(0, start)) &&
      changeMatches(c.change, events[start]!.change, req.model)
    )
  }
  if (!same(priorEvents, events)) return false
  const next =
    c.action === 'undo' ? start - 1 : c.action === 'redo' ? start + 1 : c.action === 'checkout' ? c.cursor : start
  if (cursor !== next) return false
  if (c.action === 'recognize' || c.action === 'estimate') {
    const a = p.analysis
    if (
      !a ||
      !a.closed ||
      a.sourceFaces !== p.model.faces.length ||
      a.resultFaces !== a.sourceFaces ||
      !same(p.model, req.model)
    )
      return false
    if (c.action === 'recognize') {
      return (
        Array.isArray(a.features) &&
        a.features.length <= 16384 &&
        a.features.every(
          f =>
            ['hole', 'pocket', 'fillet'].includes(f.kind) &&
            f.size &&
            Array.isArray(f.faces) &&
            Array.isArray(f.faceIds) &&
            f.faces.length > 0 &&
            f.faces.length === f.faceIds.length &&
            new Set(f.faces).size === f.faces.length &&
            f.faces.every(
              (n, i) =>
                Number.isSafeInteger(n) &&
                n >= 0 &&
                n < p.model.faces.length &&
                f.faceIds[i] === p.model.topologyIds!.faces[n],
            ),
        )
      )
    }
    const ids = new Set(p.model.topologyIds!.faces)
    return (
      a.dryRun === true &&
      Array.isArray(a.removedFeatures) &&
      a.removedFeatures.every(
        f =>
          (f.kind === 'hole' ? c.holes : f.kind === 'pocket' ? c.pockets : f.kind === 'fillet' && c.fillets) &&
          Array.isArray(f.faceIds) &&
          f.faceIds.length > 0 &&
          f.faceIds.every(id => ids.has(id)),
      )
    )
  }
  return p.analysis === null && (c.action !== 'replay' || same(p.model, req.model))
}

function reportValid(r: DirectReport | null, tolerance: number) {
  if (!r || !r.closed || ![r.sourceFaces, r.resultFaces].every(n => Number.isSafeInteger(n) && n > 0 && n <= 4096))
    return false
  if (
    r.supportErrorMm !== undefined &&
    (!Number.isFinite(r.supportErrorMm) || r.supportErrorMm < 0 || r.supportErrorMm > tolerance)
  )
    return false
  for (const mass of [r.volumeBeforeMm3, r.volumeAfterMm3]) {
    if (mass !== undefined && (!Number.isFinite(mass) || mass <= 0)) return false
  }
  return true
}

function lighteningMatches(
  edit: Extract<DirectOperation<string>, { kind: 'lighten' }>,
  r: DirectReport,
  model?: NurbsBrep,
) {
  const {
    cutCount: n,
    skipped,
    depthMm,
    closedCavities,
    removedMm3,
    volumeBeforeMm3: a,
    volumeAfterMm3: b,
    capFaceIds,
  } = r
  const skins = Number(edit.topMm > 0) + Number(edit.bottomMm > 0)
  if (
    r.capability !== 'exact-prismatic-lightening/1' ||
    r.rails !== undefined ||
    r.minRemainingMm !== undefined ||
    !n ||
    !Number.isSafeInteger(n) ||
    n < 1 ||
    typeof skipped !== 'number' ||
    !Number.isSafeInteger(skipped) ||
    skipped < 0 ||
    n + skipped > 288 ||
    r.through !== (skins === 0) ||
    closedCavities !== (skins === 2 ? n : 0) ||
    r.resultFaces < r.sourceFaces + n * (3 + skins) ||
    !depthMm ||
    !Number.isFinite(depthMm) ||
    depthMm < 0 ||
    !removedMm3 ||
    !Number.isFinite(removedMm3) ||
    removedMm3 <= 0 ||
    !a ||
    !b ||
    !Number.isFinite(r.addedAreaMm2) ||
    Math.abs(a - b - removedMm3) > 1e-7 * Math.max(a, 1) ||
    !Array.isArray(capFaceIds) ||
    capFaceIds.length !== 2 ||
    capFaceIds[0] === capFaceIds[1] ||
    !capFaceIds.every(id => /^f:[a-f0-9]{32}$/.test(id))
  )
    return false
  if (!model) return true
  return (
    model.bodies[0]?.innerShells.length === closedCavities &&
    capFaceIds.every((id, i) => {
      const face = model.faces[model.topologyIds?.faces.indexOf(id) ?? -1]
      return !!face && ((i ? edit.topMm : edit.bottomMm) > 0 || face.holes.length >= n)
    })
  )
}
type HoleEdit = Extract<DirectOperation<string>, { kind: 'hole' }>
/** The section of a single thread turns along the axis and keeps its area, so its volume is known. */
function threadSection(major: number, minor: number) {
  const [a, b] = [major / 2, minor / 2]
  return Math.PI * ((a * a) / 8 + (b * b) / 4 + (5 / 24) * (a * a + a * b + b * b))
}
/** Volume between a thread and the cone at its start, whose radius is `radius` at the mouth. The cone widens a
 * hole and narrows a boss. Every phase of the profile is met equally often at each depth. */
function leadInVolume(major: number, minor: number, radius: number, slope: number) {
  const inner = radius > major / 2
  const zone = Math.abs(radius - (inner ? minor : major) / 2) / slope
  const steps = 64
  let sum = 0
  for (let i = 0; i < steps; i++) {
    const cone = radius + ((inner ? -1 : 1) * slope * zone * (i + 0.5)) / steps
    for (let j = 0; j < steps; j++) {
      const phase = ((j + 0.5) / steps) * 0.5
      const wall = (major + (minor - major) * Math.min(1, Math.max(0, (phase - 1 / 16) / (5 / 16)))) / 2
      sum += Math.max(0, (inner ? 1 : -1) * (cone * cone - wall * wall))
    }
  }
  return (Math.PI * zone * sum) / steps ** 2
}
/** Volume within the wall of a run-out: the cone between the plain wall and the far side of the profile. It
 * narrows a hole and widens a boss. */
function runOutVolume(major: number, minor: number, lengthMm: number, external: boolean) {
  const pick = external ? Math.max : Math.min
  const [from, to] = external ? [minor, major] : [major, minor]
  const steps = 64
  let sum = 0
  for (let i = 0; i < steps; i++) {
    const cone = from + ((to - from) * (i + 0.5)) / steps
    for (let j = 0; j < steps; j++) {
      const phase = ((j + 0.5) / steps) * 0.5
      sum += pick(cone, major + (minor - major) * Math.min(1, Math.max(0, (phase - 1 / 16) / (5 / 16)))) ** 2
    }
  }
  return ((Math.PI / 4) * lengthMm * sum) / steps ** 2
}
const near = (x: number, y: number) => Math.abs(x - y) <= 1e-9 * Math.max(1, Math.abs(y))
function designation(diameterMm: number, pitchMm: number, starts: number, left: boolean) {
  const lead = Math.round(starts * pitchMm * 1e9) / 1e9
  return `M${diameterMm}×${starts === 1 ? `${pitchMm}` : `Ph${lead}P${pitchMm}`}${left ? '-LH' : ''}`
}
function cutsVolume(r: DirectReport) {
  const { removedMm3: removed, volumeBeforeMm3: before, volumeAfterMm3: after } = r
  return (
    r.rails === undefined &&
    r.minRemainingMm === undefined &&
    !!before &&
    !!after &&
    !!removed &&
    removed > 0 &&
    Math.abs(before - after - removed) <= 1e-7 * Math.max(before, 1)
  )
}
/** Depth of the external and internal profile over the diameter. */
const profileMm = (pitchMm: number) => ((5 * Math.sqrt(3)) / 8) * pitchMm
function bossThreadMatches(edit: Extract<DirectOperation<string>, { kind: 'boss-thread' }>, r: DirectReport) {
  const found = r.thread
  const modeled = edit.form !== 'designation'
  if (r.capability !== 'exact-boss-thread/1' || !found?.external || !found.diameterMm) return false
  if (modeled ? !cutsVolume(r) : r.removedMm3 !== 0 || r.volumeBeforeMm3 !== r.volumeAfterMm3) return false
  const { diameterMm, minorDiameterMm } = found
  const crest = minorDiameterMm + profileMm(edit.pitchMm)
  const chamfer = edit.chamferMm ? leadInVolume(crest, minorDiameterMm, diameterMm / 2 - edit.chamferMm, 1) : 0
  const { runOutMm = 0 } = edit
  const runOut = (Math.PI / 4) * diameterMm ** 2 * runOutMm - runOutVolume(crest, minorDiameterMm, runOutMm, true)
  const volume =
    ((Math.PI / 4) * diameterMm ** 2 - threadSection(crest, minorDiameterMm)) * edit.lengthMm + chamfer + runOut
  return (
    found.designation === designation(diameterMm, edit.pitchMm, edit.starts, edit.left) &&
    found.modeled === modeled &&
    found.lengthMm === edit.lengthMm &&
    found.runOutMm === edit.runOutMm &&
    near(found.turns, edit.lengthMm / (edit.starts * edit.pitchMm)) &&
    minorDiameterMm > 0 &&
    (modeled ? crest < diameterMm && Math.abs(r.removedMm3! - volume) <= 0.02 * volume : near(crest, diameterMm))
  )
}
function threadMatches(edit: HoleEdit, r: DirectReport) {
  const { thread } = edit
  const found = r.thread
  if (!thread || !found) return !thread && !found
  const slope = Math.tan((edit.headAngleDeg * Math.PI) / 360)
  const head = {
    none: () => 0,
    counterbore: () => (Math.PI / 4) * edit.headDiameterMm ** 2 * edit.headDepthMm,
    countersink: () => leadInVolume(thread.diameterMm, found.minorDiameterMm, edit.headDiameterMm / 2, slope),
  }[edit.head]()
  const starts = thread.starts ?? 1
  const modeled = thread.form === 'modeled'
  const partial = modeled && thread.depthMm !== null
  // A modeled thread is measured from the floor of a counterbore, its depth from the face.
  const above = modeled && edit.head === 'counterbore' ? edit.headDepthMm : 0
  const { coreMm = 0 } = found
  const { runOutMm = 0 } = thread
  const rest = partial && !edit.through ? edit.depthMm - thread.depthMm! - runOutMm : coreMm
  const point =
    edit.through || !partial ? 0 : found.minorDiameterMm / 2 / Math.tan((edit.pointAngleDeg * Math.PI) / 360)
  const runOut = runOutVolume(thread.diameterMm, found.minorDiameterMm, runOutMm, false)
  const core = (Math.PI / 4) * found.minorDiameterMm ** 2 * (coreMm + point / 3)
  const volume = threadSection(thread.diameterMm, found.minorDiameterMm) * found.lengthMm + head + core + runOut
  return (
    !found.external &&
    found.designation === designation(thread.diameterMm, thread.pitchMm, starts, thread.left) &&
    found.modeled === modeled &&
    found.runOutMm === thread.runOutMm &&
    (partial ? coreMm > 0 && near(coreMm, rest) : found.coreMm === undefined) &&
    found.minRemainingMm !== undefined &&
    found.minRemainingMm >= 0 &&
    near(found.minorDiameterMm, thread.diameterMm - profileMm(thread.pitchMm)) &&
    near(found.turns, found.lengthMm / (starts * thread.pitchMm)) &&
    (thread.depthMm === null || near(found.lengthMm, thread.depthMm - above)) &&
    (!found.modeled || Math.abs(r.removedMm3! - volume) <= 0.01 * volume)
  )
}
function holeMatches(edit: HoleEdit, r: DirectReport) {
  return (
    r.capability === 'exact-drilled-hole/1' && r.through === edit.through && cutsVolume(r) && threadMatches(edit, r)
  )
}
function blendMatches(edit: DirectOperation<string>, r: DirectReport, model?: NurbsBrep) {
  if (edit.kind === 'hole') return holeMatches(edit, r)
  if (edit.kind === 'boss-thread') return bossThreadMatches(edit, r)
  if (edit.kind === 'lighten') return lighteningMatches(edit, r, model)
  if (
    [r.cutCount, r.skipped, r.through, r.closedCavities, r.depthMm, r.addedAreaMm2, r.capFaceIds].some(
      v => v !== undefined,
    )
  )
    return false
  if (edit.kind !== 'blend')
    return r.rails === undefined && r.removedMm3 === undefined && r.minRemainingMm === undefined
  const list = edit.edges
  const degree =
    Math.max(
      2,
      ...list.map(x => (x.kind === 'round' ? x.radiiMm.length : Math.max(x.firstMm.length, x.otherMm.length))),
    ) - 1
  const resolved = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n) && n > 0
  if (
    r.capability !== 'exact-prism-bernstein-finishes/1' ||
    !Array.isArray(r.rails) ||
    r.rails.length !== list.length ||
    r.resultFaces !== r.sourceFaces + list.length ||
    r.degree !== degree ||
    !resolved(r.removedMm3) ||
    !resolved(r.minRemainingMm)
  )
    return false
  const edges = new Map(list.map(x => [x.edge, x.kind]))
  const seen = new Set<string>()
  let sum = 0
  for (const rail of r.rails) {
    const kind = edges.get(rail.edgeId)
    if (
      !kind ||
      rail.continuity !== ({ round: 1, chamfer: 0, g2: 2, g3: 3 } as const)[kind] ||
      !resolved(rail.removedMm3)
    )
      return false
    if (
      !/^f:[a-f0-9]{32}$/.test(rail.faceId) ||
      !Array.isArray(rail.contacts) ||
      rail.contacts.length !== 2 ||
      !rail.contacts.every(id => /^e:[a-f0-9]{32}$/.test(id))
    )
      return false
    edges.delete(rail.edgeId)
    seen.add(rail.faceId)
    sum += rail.removedMm3
    for (const id of rail.contacts) seen.add(id)
    if (model) {
      const f = model.faces[model.topologyIds!.faces.indexOf(rail.faceId)]
      if (
        !f ||
        f.surface.degreeV !== degree ||
        f.surface.degreeU !== rail.continuity + 1 ||
        !rail.contacts.every(id => model.loops[f.outer]!.coedges.some(c => model.topologyIds!.edges[c.edge] === id))
      )
        return false
    }
  }
  return seen.size === 3 * list.length && edges.size === 0 && Math.abs(sum - r.removedMm3) <= sum * 1e-12
}

function gridMatches(edit: DirectOperation<string>, r: DirectReport, tolerance: number, model?: NurbsBrep) {
  if (edit.kind !== 'merge-grid') return r.mergedFaceIds === undefined && r.capability !== 'retained-tensor-grid/1'
  const joined = r.mergedFaceIds
  if (
    r.capability !== 'retained-tensor-grid/1' ||
    !Array.isArray(joined) ||
    !joined.length ||
    joined.length > edit.faceIds.length / 2 ||
    new Set(joined).size !== joined.length ||
    r.resultFaces !== r.sourceFaces - edit.faceIds.length + joined.length
  )
    return false
  if (
    !Number.isSafeInteger(r.workUsed) ||
    r.workUsed! <= 0 ||
    r.workUsed! > 1_000_000 ||
    !Number.isSafeInteger(r.insertedKnots) ||
    r.insertedKnots! < 0 ||
    !Number.isSafeInteger(r.checkedSeams) ||
    r.checkedSeams! < edit.faceIds.length - joined.length ||
    r.checkedSeams! > 2 * edit.faceIds.length ||
    !Number.isFinite(r.maxJetGapMm) ||
    r.maxJetGapMm! < 0 ||
    r.maxJetGapMm! > tolerance / 100
  )
    return false
  const keys = model?.topologyIds?.faces
  return (
    joined.every(
      id =>
        typeof id === 'string' &&
        /^f:[0-9a-f]{32}$/.test(id) &&
        !edit.faceIds.includes(id) &&
        (!model || keys?.includes(id)),
    ) &&
    (!model || edit.faceIds.every(id => !keys?.includes(id)))
  )
}

/** Every hole that the taken faces left has one new face, named in the result. */
function fillsMatch(edit: DirectOperation<string>, r: DirectReport, model?: NurbsBrep) {
  if (edit.kind !== 'reface') return r.filled === undefined
  const made = r.filled
  if (!Array.isArray(made) || r.resultFaces !== r.sourceFaces - edit.faceIds.length + made.length) return false
  const keys = model?.topologyIds?.faces
  return (
    new Set(made.map(f => f.faceId)).size === made.length &&
    made.every(
      f =>
        /^f:[0-9a-f]{32}$/.test(f.faceId) &&
        f.sides > 0 &&
        (edit.join === 'best' || f.smooth === (edit.join === 'smooth')) &&
        Number.isFinite(f.offMm) &&
        f.offMm >= 0 &&
        (!model || (keys?.includes(f.faceId) && f.offMm <= model.toleranceMm)),
    )
  )
}

function stepsMatch(p: DirectEditPreview) {
  const plan = journalSteps(p.document)
  if (!Array.isArray(p.steps) || p.steps.length !== plan.length) return false
  const last = plan.reduce((k, s, i) => (s.suppressed || s.dangling ? k : i), -1)
  const { source } = p.document
  let faces = 'faces' in source ? source.faces.length : undefined
  for (const [i, step] of p.steps.entries()) {
    const { report, ...rest } = step
    if (!same(rest, plan[i])) return false
    if (step.suppressed || step.dangling) {
      if (report !== null) return false
    } else {
      if (!reportValid(report, p.model.toleranceMm) || !report || (faces !== undefined && report.sourceFaces !== faces))
        return false
      const result = i === last ? p.model : undefined
      if (!gridMatches(step.edit, report, p.model.toleranceMm, result) || !fillsMatch(step.edit, report, result))
        return false
      if (!roundsMatch(step.edit, report, result)) return false
      if (!toothMatches(step.edit, report, source, result) || !blendMatches(step.edit, report, result)) return false
      faces = report.resultFaces
    }
  }
  return faces === undefined || faces === p.model.faces.length
}

function display(p: DirectEditPreview) {
  if (!previewMesh(p, p.model)) return false
  const { report, indices, positions, faceIds, topologyFaceIds } = p.mesh
  if (
    !report?.closed ||
    !(report.signedVolumeMm3 > 0) ||
    !Number.isFinite(report.signedVolumeMm3) ||
    report.triangleCount * 3 !== indices.length ||
    report.vertexCount * 3 !== positions.length ||
    !Array.isArray(faceIds) ||
    !Array.isArray(topologyFaceIds) ||
    faceIds.length * 3 !== indices.length ||
    topologyFaceIds.length !== faceIds.length ||
    new Set(faceIds).size !== p.model.faces.length ||
    !faceIds.every(
      (f, i) =>
        Number.isSafeInteger(f) &&
        f >= 0 &&
        f < p.model.faces.length &&
        topologyFaceIds[i] === p.model.topologyIds!.faces[f],
    )
  )
    return false
  assertBrepMeshBounds(p.model, positions)
  let j = 0
  for (const e of p.model.edges) {
    if (e.degenerate) continue
    const line = p.lines[j++]!
    if (
      !e.vertices.every((v, k) => {
        const point = p.model.vertices[v]!.point
        const q = line[k === 0 ? 0 : line.length - 1]!
        return Math.hypot(q[0] - point[0], q[1] - point[1], q[2] - point[2]) <= p.model.toleranceMm
      })
    )
      return false
  }
  return true
}

/** Compare worker geometry and identity against the same canonical SHA-256
 * digest as Rust. Verify the event prefix, step order and preview ownership. */
export function validDirectEdit(req: DirectEditRequest, value: unknown): value is DirectEditPreview {
  try {
    const p = value as DirectEditPreview
    if (
      !p ||
      !closedModel(p.model) ||
      p.model.bodies.length !== 1 ||
      typeof p.resultHash !== 'string' ||
      !matchesDirectJournal(p.document, p.model, p.resultHash)
    )
      return false
    const d = p.document
    if (!matches(req, p, d) || !stepsMatch(p)) return false
    return display(p)
  } catch {
    return false
  }
}
