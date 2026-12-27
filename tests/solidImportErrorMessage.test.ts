import { expect, it } from 'vitest'
import { BODY_MESH_TOO_LARGE } from '../src/core/directDocumentLimits'
import { solidImportErrorMessage } from '../src/exchange/solidImportErrorMessage'
it('localizes invalid mesh imports with concrete recovery guidance', () => {
  expect(solidImportErrorMessage(new Error('Invalid body mesh.'), 'ru')).toContain('индексы треугольников')
  expect(solidImportErrorMessage('Error: Invalid body mesh.', 'ru')).not.toContain('Invalid body mesh')
  expect(solidImportErrorMessage(new Error('Invalid body mesh.'), 'en')).toContain('export the project again')
})
it('tells a mesh that is too large from a broken one', () => {
  expect(solidImportErrorMessage(new Error(BODY_MESH_TOO_LARGE), 'ru')).toContain('больше 100 000 треугольников')
  expect(solidImportErrorMessage(new Error(BODY_MESH_TOO_LARGE), 'en')).toContain('exceeds 100000 triangles')
})
it('explains malformed JSON and preserves unrecognized diagnostic details', () => {
  expect(solidImportErrorMessage(new SyntaxError('unexpected token'), 'ru')).toContain('Исправьте синтаксис')
  expect(solidImportErrorMessage(new Error('BREP specific defect'), 'en')).toBe(
    'Project was not opened. BREP specific defect',
  )
})
