import { computed, ref, watch, type Ref } from 'svet'
import type { DirectBody } from '../../app/directModeling'
import { createDirectProjector, type OrbitCamera } from '../../app/directModelingTools'
import { cadCandidateActive } from '../../kernel/cadCandidate'

const roundKeys = ['fullRoundFaceA', 'fullRoundFaceB', 'fullRoundFaceC'] as const
type Key = (typeof roundKeys)[number]
type Read<T> = { readonly value: T }

/** Mesh triangle order can change independently of the source surface order.
 * Resolve only a complete map to unique, persistent B-rep face identifiers. */
export function retainedFaceBinding(body?: DirectBody | null) {
  if (!body?.brep) return null
  const mesh = body.mesh as DirectBody['mesh'] & { topologyFaceIds?: readonly string[] }
  const ids = mesh.topologyFaceIds,
    faces = body.brep.topologyIds?.faces
  if (!ids?.length || !faces || faces.length !== body.brep.faces.length || ids.length * 3 !== mesh.indices.length)
    return null
  const byId = new Map(faces.map((id, index) => [id, index]))
  if (byId.size !== faces.length || faces.some(id => !id) || ids.some(id => !byId.has(id))) return null
  return { ids, mesh, byId }
}

export function retainedFaceIndices(
  binding: ReturnType<typeof retainedFaceBinding>,
  groups: readonly (readonly number[])[],
) {
  if (!binding || !groups.length) return []
  const out = new Set<number>()
  for (const triangles of groups) {
    const owners = new Set(triangles.map(i => binding.byId.get(binding.ids[i]!)))
    if (owners.size !== 1 || owners.has(undefined)) return []
    out.add([...owners][0]!)
  }
  return [...out]
}

export function useRetainedFaceSelection<T extends Record<Key, number>>(
  selectedBody: Read<DirectBody | null | undefined>,
  advancedOp: Read<string | null>,
  advanced: Ref<T>,
  camera: Read<OrbitCamera>,
  objectSelectable: (id: string) => boolean,
) {
  const fullRoundPick = ref<Key | null>(null)
  const shellDirection = ref<'inward' | 'outward'>('inward')
  const shellOpenings = ref<number[]>([])
  const shellPick = ref(false)
  const shellActive = computed(() => cadCandidateActive && advancedOp.value === 'shell' && !!selectedBody.value?.brep)
  const binding = computed(() => {
    const body = selectedBody.value
    if ((advancedOp.value !== 'full-round' && !shellActive.value) || !body || !objectSelectable(body.id)) return null
    return retainedFaceBinding(body)
  })
  function reset() {
    shellOpenings.value = []
    shellPick.value = false
    fullRoundPick.value = null
  }
  watch(selectedBody, reset)
  function startShell(groups: readonly (readonly number[])[]) {
    reset()
    shellDirection.value = 'inward'
    shellOpenings.value = retainedFaceIndices(binding.value, groups)
  }
  function toggleOpening(index: number) {
    const set = new Set(shellOpenings.value)
    if (set.has(index)) set.delete(index)
    else set.add(index)
    shellOpenings.value = [...set]
  }
  const shellArgs = computed(() => {
    if (!shellActive.value) return null
    const openings = [...shellOpenings.value]
    const ids = selectedBody.value?.brep?.topologyIds?.faces
    return { openings, shellDirection: shellDirection.value, openingIds: ids ? openings.map(i => ids[i]!) : undefined }
  })
  const picking = computed(() => (shellActive.value ? shellPick.value : !!fullRoundPick.value))
  const targets = computed(() => {
    if (!binding.value) return []
    const { ids, mesh, byId } = binding.value
    const values = roundKeys.map(key => advanced.value[key])
    const duplicates = new Set(values.filter((value, i) => values.indexOf(value) !== i))
    const marked = shellActive.value ? new Set(shellOpenings.value) : duplicates
    if (!picking.value && !marked.size) return []
    const project = createDirectProjector(camera.value)
    return ids
      .flatMap((id, triangle) => {
        const face = byId.get(id)!
        const highlighted = marked.has(face)
        if (!picking.value && !highlighted) return []
        const vertices = [0, 1, 2].map(k => {
          const i = 3 * mesh.indices[3 * triangle + k]!
          return project([mesh.positions[i]!, mesh.positions[i + 1]!, mesh.positions[i + 2]!])
        })
        return [
          {
            triangle,
            face,
            highlighted,
            points: vertices.map(([x, y]) => x + ',' + y).join(' '),
            depth: vertices.reduce((n, v) => n + v[2], 0) / 3,
          },
        ]
      })
      .sort((a, b) => a.depth - b.depth)
  })
  function choose(face: number) {
    if (shellActive.value) {
      if (shellPick.value) toggleOpening(face)
      return
    }
    const key = fullRoundPick.value
    if (!key) return
    advanced.value = { ...advanced.value, [key]: face }
    fullRoundPick.value = null
  }
  return {
    fullRoundPick,
    shellDirection,
    shellOpenings,
    shellActive,
    shellPick,
    shellArgs,
    startShell,
    toggleOpening,
    fullRoundBinding: binding,
    facePicking: picking,
    retainedTargets: targets,
    chooseRetainedFace: choose,
  }
}
