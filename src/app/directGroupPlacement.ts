import { invertMatrixF64 } from '../kernel/geometry/matrixInverse'
import type { DirectGroup } from './directModeling'

type Matrix = number[][]
export const identityGroupPlacement = (): Matrix => [
  [1, 0, 0, 0],
  [0, 1, 0, 0],
  [0, 0, 1, 0],
  [0, 0, 0, 1],
]

export function inverse(matrix: Matrix): Matrix {
  const values = invertMatrixF64(matrix.flat())
  if (!values) throw Error('Singular or unrepresentable group placement.')
  return [0, 1, 2].map(i => Array.from(values.slice(i * 4, i * 4 + 4))).concat([[0, 0, 0, 1]])
}

export function multiply(a: Matrix, b: Matrix): Matrix {
  return a.map(row => row.map((_, c) => row.reduce((sum, x, k) => sum + x * b[k]![c]!, 0)))
}

export function validateGroupPlacement(matrix: Matrix): void {
  if (
    !Array.isArray(matrix) ||
    matrix.length !== 4 ||
    !matrix.every(row => Array.isArray(row) && row.length === 4 && row.every(Number.isFinite)) ||
    matrix[3]!.some((value, i) => value !== (i === 3 ? 1 : 0))
  )
    throw Error('Invalid group placement matrix.')
  inverse(matrix)
}

export function worldGroupPlacement(groups: readonly DirectGroup[], name?: string): Matrix {
  const chain = new Set<string>()
  let placement = identityGroupPlacement()
  while (name !== undefined) {
    const group = groups.find(candidate => candidate.name === name)
    if (!group || chain.has(name)) throw Error('Invalid group hierarchy: missing parent or cycle.')
    chain.add(name)
    if (group.matrix) placement = multiply(group.matrix, placement)
    name = group.parent
  }
  validateGroupPlacement(placement)
  return placement
}

export function groupLocalPlacement(groups: readonly DirectGroup[], parent: string | undefined, world: Matrix): Matrix {
  const local = multiply(inverse(worldGroupPlacement(groups, parent)), world)
  validateGroupPlacement(local)
  return local
}

export function moveGroupFrame(groups: readonly DirectGroup[], name: string, edit: Matrix): DirectGroup[] {
  const group = groups.find(candidate => candidate.name === name)
  if (!group) throw Error('Select a saved group.')
  const matrix = groupLocalPlacement(groups, group.parent, multiply(edit, worldGroupPlacement(groups, name)))
  return groups.map(candidate => (candidate === group ? { ...group, matrix } : candidate))
}
