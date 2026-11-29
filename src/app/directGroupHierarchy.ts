import { changeGroupParent, groupTree, validGroupHierarchy } from '../forma/paletteKernel.mjs'
import { groupLocalPlacement, validateGroupPlacement, worldGroupPlacement } from './directGroupPlacement'
import type { DirectGroup } from './directModeling'

function groupLinks(groups: readonly DirectGroup[], names = groups.map(group => group.name)) {
  const ids = new Map(names.map((name, i) => [name, i + 1]))
  const links = new Map(groups.map(group => [group.name, group.parent]))
  const parents = names.map(name => {
    const parent = links.get(name)
    return parent === undefined ? 0 : (ids.get(parent) ?? names.length + 1)
  })
  return { ids, parents }
}

export function validateDirectGroupHierarchy(groups: readonly DirectGroup[]): void {
  if (!validGroupHierarchy(groupLinks(groups).parents)) throw Error('Invalid group hierarchy: missing parent or cycle.')
}

export function editDirectGroupParent(groups: readonly DirectGroup[], name: string, parent: string): DirectGroup[] {
  const current = groups.find(group => group.name === name)
  if (!current) throw Error('Select a saved group.')
  if ((current.parent ?? '') === parent) return [...groups]
  const { ids, parents } = groupLinks(groups)
  if (!changeGroupParent(parents, ids.get(name)!, parent ? (ids.get(parent) ?? groups.length + 1) : 0))
    throw Error('Invalid group hierarchy: missing parent or cycle.')
  const next: DirectGroup[] = groups.map(group => {
    if (group.name !== name || (group.parent ?? '') === parent) return group
    const { parent: _, ...rest } = group
    return parent ? { ...rest, parent } : rest
  })
  if (!groups.some(group => group.matrix)) return next
  return next.map(group => {
    if (group.name !== name) return group
    const matrix = groupLocalPlacement(next, group.parent, worldGroupPlacement(groups, name))
    return { ...group, matrix }
  })
}

export function removeDirectGroup(groups: readonly DirectGroup[], name: string): DirectGroup[] {
  const parent = groups.find(group => group.name === name)?.parent
  let remaining = [...groups]
  for (const group of groups)
    if (group.parent === name) remaining = editDirectGroupParent(remaining, group.name, parent ?? '')
  return remaining.filter(group => group.name !== name)
}

export function directGroupBranch(groups: readonly DirectGroup[], name: string): Set<string> {
  const names = [...new Set([name, ...groups.map(group => group.name)])]
  const { ids, parents } = groupLinks(groups, names)
  return new Set([name, ...groupTree(parents, ids.get(name)).map(([id]) => names[id - 1]!)])
}

export function validateDirectGroups(groups: DirectGroup[] | undefined): void {
  // Absent rather than empty, so a document with no groups stays identical to one
  // written before groups existed.
  if (groups !== undefined && (!Array.isArray(groups) || groups.length > 64))
    throw new Error('Invalid group collection.')
  const groupNames = new Set<string>()
  for (const g of groups ?? []) {
    if (!g || typeof g.name !== 'string' || g.name.length === 0 || g.name.length > 100 || groupNames.has(g.name))
      throw new Error('Invalid group name.')
    if (typeof g.source !== 'string' || g.source.length > 100_000) throw new Error('Invalid group source.')
    if (g.matrix !== undefined) validateGroupPlacement(g.matrix)
    groupNames.add(g.name)
  }
  validateDirectGroupHierarchy(groups ?? [])
}

export function orderDirectGroups(names: Iterable<string>, groups?: readonly DirectGroup[]) {
  const members = [...names]
  const { parents } = groupLinks(groups ?? [], members)
  return groupTree(parents).map(([id, depth]) => ({ name: members[id - 1]!, depth }))
}
