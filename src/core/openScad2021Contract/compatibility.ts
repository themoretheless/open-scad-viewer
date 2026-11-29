import { meshSmoke, valueSmoke } from './valueSmoke'

export const OPENSCAD_2021_01_COMPATIBILITY_ALIASES = Object.freeze([
  {
    symbol: 'assign',
    kind: 'module',
    replacement: 'regular assignment or let',
    smoke: meshSmoke('assign(size = 1) cube(size)'),
  },
  {
    symbol: 'child',
    kind: 'module',
    replacement: 'children',
    smoke: meshSmoke('child(0)', 'module legacy_child_probe() { child(0); } legacy_child_probe() cube(1);'),
  },
  {
    symbol: 'dxf_linear_extrude',
    kind: 'module',
    replacement: 'linear_extrude',
    smoke: meshSmoke('dxf_linear_extrude(height = 1) square(1)'),
  },
  {
    symbol: 'dxf_rotate_extrude',
    kind: 'module',
    replacement: 'rotate_extrude',
    smoke: meshSmoke('dxf_rotate_extrude($fn = 12) translate([2, 0]) square(1)'),
  },
  {
    symbol: 'import_stl',
    kind: 'module',
    replacement: 'import',
    smoke: meshSmoke('import_stl(file = "fixtures/legacy-tetra.stl")', undefined, ['legacy-tetra-stl']),
  },
  {
    symbol: 'import_off',
    kind: 'module',
    replacement: 'import',
    smoke: meshSmoke('import_off(file = "fixtures/legacy-tetra.off")', undefined, ['legacy-tetra-off']),
  },
  {
    symbol: 'import_dxf',
    kind: 'module',
    replacement: 'import',
    smoke: meshSmoke(
      'import_dxf(file = "fixtures/legacy-square.dxf")',
      'linear_extrude(height = 1) import_dxf(file = "fixtures/legacy-square.dxf");',
      ['legacy-square-dxf'],
    ),
  },
  {
    symbol: 'dxf_dim',
    kind: 'function',
    replacement: 'no direct replacement; parse DXF dimension metadata externally',
    smoke: valueSmoke('dxf_dim(file = "fixtures/legacy-dimensioned.dxf", name = "contract_dimension")', undefined, [
      'legacy-dimensioned-dxf',
    ]),
  },
  {
    symbol: 'dxf_cross',
    kind: 'function',
    replacement: 'no direct replacement; parse DXF intersection metadata externally',
    smoke: valueSmoke('dxf_cross(file = "fixtures/legacy-dimensioned.dxf", layer = "contract_cross")', undefined, [
      'legacy-dimensioned-dxf',
    ]),
  },
] as const)

export const OPENSCAD_2021_01_COMPATIBILITY_TAIL = Object.freeze([
  {
    id: 'polyhedron-triangles-parameter',
    legacy: 'polyhedron(triangles = ...)',
    replacement: 'polyhedron(faces = ...)',
  },
  {
    id: 'import-filename-parameter',
    legacy: 'import(filename = ...)',
    replacement: 'import(file = ...)',
  },
  {
    id: 'import-layername-parameter',
    legacy: 'import(layername = ...)',
    replacement: 'import(layer = ...)',
  },
  {
    id: 'extrude-file-parameters',
    legacy: 'linear_extrude(file = ...) / rotate_extrude(file = ...)',
    replacement: 'extrusion module with an import() child',
  },
  {
    id: 'descending-implicit-range',
    legacy: '[begin:end] where begin > end',
    replacement: '[begin:-1:end]',
  },
  {
    id: 'document-root-asset-fallback',
    legacy: 'resolve a missing module-relative asset in the root document directory',
    replacement: 'place the asset relative to the referencing module',
  },
] as const)
