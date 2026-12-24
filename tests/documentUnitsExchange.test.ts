import { describe, it, expect } from 'vitest'
import { extrudeDirectSketch } from '../src/app/directModeling'
import {
  DOCUMENT_LENGTH_UNITS,
  fromMillimetres,
  formatDimensionValue,
  parseDocumentLengthUnit,
  stepLengthUnit,
  type DocumentLengthUnit,
} from '../src/app/documentUnits'
import { exportMesh } from '../src/exchange/meshConvert'
import { MESH_EXPORT_FORMATS } from '../src/exchange/meshFormats'
import { importMeshFile } from '../src/exchange/meshImport'
import { exportFacetedStep, importFacetedStep } from '../src/kernel/cadStep'

const box = () =>
  extrudeDirectSketch(
    {
      id: 's',
      name: 'Box',
      closed: true,
      points: [
        [0, 0],
        [12.7, 0],
        [12.7, 25.4],
        [0, 25.4],
      ],
    },
    10,
    'b',
  )

const extent = (positions: ArrayLike<number>) => {
  const xs = Array.from(positions).filter((_, i) => i % 3 === 0)
  return Math.max(...xs) - Math.min(...xs)
}

describe('N5 document units at import and export', () => {
  it('writes every mesh format without a unit field in the document unit and reads it back', async () => {
    const body = box()
    for (const unit of DOCUMENT_LENGTH_UNITS)
      for (const format of MESH_EXPORT_FORMATS) {
        const { data, extension } = await exportMesh(body.mesh, format, { unit })
        const name = `box.${extension}`
        // OFF has no place for a unit, so the reader is told the document unit.
        const back = await importMeshFile(name, data, format === 'off' ? { unit } : {})
        expect(extent(back.positions), `${format} ${unit}`).toBeCloseTo(12.7, 5)
        expect(back.manifold.after.isManifold).toBe(true)
        if (format === 'obj') {
          const xs = [...new TextDecoder().decode(data).matchAll(/^v (\S+)/gmu)].map(match => Number(match[1]))
          expect(Math.max(...xs) - Math.min(...xs)).toBeCloseTo(fromMillimetres(12.7, unit), 9)
        }
      }
  })

  it('believes the unit a file names and applies the document unit only to a silent file', async () => {
    const corner = 'v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nf 1 3 2\nf 1 2 4\nf 2 3 4\nf 3 1 4\n'
    const read = async (text: string, unit: DocumentLengthUnit) =>
      extent((await importMeshFile('part.obj', new TextEncoder().encode(text), { unit })).positions)
    expect(await read(corner, 'in')).toBeCloseTo(25.4, 12)
    expect(await read(`# RushGraph; units: millimeter\n${corner}`, 'in')).toBe(1)
    expect(await read(`# units: inch\n${corner}`, 'mm')).toBeCloseTo(25.4, 12)
    // The word in an object name is not a declaration.
    expect(await read(`o units inch\n${corner}`, 'mm')).toBe(1)
  })

  it('welds in millimetres whatever the unit of the file', async () => {
    // Two copies of a corner 0.005 inch apart: 0.127 mm.
    const text = 'v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nv 0.005 0 0\nf 1 3 2\nf 5 2 4\nf 2 3 4\nf 3 1 4\n'
    const count = async (weld: number) =>
      (await importMeshFile('part.obj', new TextEncoder().encode(text), { unit: 'in', weld, repair: 'none' }))
        .vertexCount
    expect(await count(0.01)).toBe(5)
    expect(await count(0.3)).toBe(4)
  })

  it('exports faceted STEP in each document unit and imports it back to the same millimetres', () => {
    const body = box()
    for (const unit of DOCUMENT_LENGTH_UNITS) {
      const text = exportFacetedStep([body], unit)
      expect(stepLengthUnit(text)).toBe(unit)
      const [imported] = importFacetedStep(text)
      expect(extent(imported!.mesh.positions)).toBeCloseTo(12.7, 9)
    }
    const inchText = exportFacetedStep([body], 'in')
    expect(inchText).toContain("CONVERSION_BASED_UNIT('INCH'")
    expect(inchText).toMatch(/CARTESIAN_POINT\('',\(0\.5,/)
    expect(exportFacetedStep([body], 'cm')).toContain('SI_UNIT(.CENTI.,.METRE.)')
  })

  it('refuses unknown units clearly', () => {
    expect(() => parseDocumentLengthUnit('ft')).toThrow(/Unknown document length unit "ft".*mm, cm, m, in/)
    expect(() => parseDocumentLengthUnit(undefined)).toThrow(/Unknown document length unit/)
    const text = exportFacetedStep([box()], 'mm')
    expect(() => importFacetedStep(text.replace('.MILLI.', '.MICRO.'))).toThrow(
      /Unknown STEP length unit prefix \.MICRO\./,
    )
    expect(() => importFacetedStep(exportFacetedStep([box()], 'in').replace("'INCH'", "'FOOT'"))).toThrow(
      /Unknown STEP length unit 'FOOT'/,
    )
    expect(() =>
      importFacetedStep(exportFacetedStep([box()], 'in').replace('LENGTH_MEASURE(25.4)', 'LENGTH_MEASURE(25.)')),
    ).toThrow(/INCH unit must be defined as 25.4 mm/)
  })

  it('formats dimension values in the document unit', () => {
    expect(formatDimensionValue(25.4, 'in')).toBe('1.00 in')
    expect(formatDimensionValue(1234, 'm')).toBe('1.23 m')
    expect(formatDimensionValue(45, 'in', true)).toBe('45.00°')
    expect(formatDimensionValue(null, 'cm')).toBe('—')
  })
})
