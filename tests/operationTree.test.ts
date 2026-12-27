import { beforeAll, expect, it } from 'vitest'
import {
  MAX_TREE_OPERATIONS,
  OperationRecorder,
  validOperationTree,
  type OperationTree,
} from '../src/core/operationTree'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { parseOpenSCAD } from '../src/language/openscadParser'

beforeAll(() => warmGeometryKernel())

const source = `module peg(h) { translate([5, 0, 0]) cylinder(h = h, r = 2, $fn = 16); }
difference() {
  cube([20, 20, 5]);
  peg(6);
  for (i = [0:2]) translate([10 + 4 * i, 10, -1]) sphere(1);
}
if (false) cube(1); else peg(3);`

const drawn = ({ operations }: OperationTree, parent = -1): string =>
  operations
    .flatMap((operation, index) =>
      operation.parent === parent
        ? [
            `${operation.name}${operation.count > 1 ? `*${operation.count}` : ''}${`(${drawn({ operations, truncated: false }, index)})`.replace('()', '')}`,
          ]
        : [],
    )
    .join(' ')

it('records the evaluated calls as a tree and counts the passes of a loop', async () => {
  const { operations: tree } = await parseOpenSCAD(source, { recordOperations: true })
  expect(drawn(tree!)).toBe(
    'difference(cube peg(translate(cylinder)) for(translate*3(sphere*3))) if(peg(translate(cylinder)))',
  )
  expect(validOperationTree(tree)).toBe(true)
  const sphere = tree!.operations.find(operation => operation.name === 'sphere')!
  expect(source.slice(...sphere.span!)).toMatch(/^sphere\(1\)/)
  expect(await parseOpenSCAD('cube(1);')).not.toHaveProperty('operations')
})

it('stops at the limit and says so', () => {
  const recorder = new OperationRecorder(10)
  for (let start = 0; start <= MAX_TREE_OPERATIONS; start++) recorder.enter(-1, 'cube', start, start + 1)
  expect(recorder.tree).toMatchObject({ truncated: true })
  expect(recorder.tree.operations).toHaveLength(MAX_TREE_OPERATIONS)
  expect(recorder.tree.operations[10]!.span).toBeNull()
  expect(validOperationTree(recorder.tree)).toBe(true)
  expect(validOperationTree({ ...recorder.tree, operations: [{ name: 'a', span: null, parent: 0, count: 1 }] })).toBe(
    false,
  )
})
