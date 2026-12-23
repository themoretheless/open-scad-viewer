import { inverse, multiply } from './directGroupPlacement'

type Matrix = number[][]

/** The movement that takes geometry placed by `from` to the place given by `to`. */
export const relativePlacement = (from: Matrix, to: Matrix): Matrix => multiply(to, inverse(from))
export const composePlacements = (parent: Matrix, child: Matrix): Matrix => multiply(parent, child)

export const isIdentityPlacement = (matrix: Matrix): boolean =>
  matrix.every((row, r) => row.every((value, c) => value === (r === c ? 1 : 0)))

/** Rotation and translation only: the frames that STEP can store for a group. */
export function isRigidPlacement(matrix: Matrix): boolean {
  const [a, b, c] = [0, 1, 2].map(column => [0, 1, 2].map(row => matrix[row]![column]!)) as [
    number[],
    number[],
    number[],
  ]
  const dot = (u: number[], v: number[]) => u[0]! * v[0]! + u[1]! * v[1]! + u[2]! * v[2]!
  const cross = [b[1]! * c[2]! - b[2]! * c[1]!, b[2]! * c[0]! - b[0]! * c[2]!, b[0]! * c[1]! - b[1]! * c[0]!]
  return (
    [dot(a, a), dot(b, b), dot(c, c), dot(a, cross)].every(value => Math.abs(value - 1) < 1e-9) &&
    [dot(a, b), dot(b, c), dot(a, c)].every(value => Math.abs(value) < 1e-9)
  )
}
