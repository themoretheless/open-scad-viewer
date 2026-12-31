import { expect, it } from 'vitest'
import { pmiNotes, pmiRefusal } from '../src/i18n/stepPmiNotes'

it('says the same note once, with what it is about', () => {
  const missing = Array.from({ length: 8 }, (_, i) => ({
    kind: 'SemanticWithoutPresentation',
    entity: i + 1,
    message: 'semantic PMI has no explicitly linked presentation polyline',
  }))
  const datum = { kind: 'Skipped', entity: 20, message: 'Datum K names no face of the body' }
  const value = { kind: 'UnreadAttribute', entity: 7, message: 'The value of the attribute "Angle" is not text' }
  const other = { kind: 'Skipped', entity: null, message: 'Something new' }
  expect(pmiNotes([...missing, datum, value, other] as never, true)).toEqual([
    { text: 'К требованию в файле нет нарисованной выноски', about: '#1, #2, #3, #4, #5, #6 … (8)' },
    { text: 'База K не относится ни к одной грани тела', about: '#20' },
    { text: 'Значение свойства «Angle» не прочитано', about: '#7' },
    { text: 'Something new', about: '' },
  ])
  expect(pmiNotes([datum] as never, false)).toEqual([{ text: datum.message, about: '#20' }])
})

it('names the reason why a size was not written', () => {
  const error = new Error('A STEP diameter needs a cylindrical face')
  expect(pmiRefusal(error, true)).toBe('Диаметр и радиус есть только у цилиндрической грани')
  expect(pmiRefusal(error, false)).toBe(error.message)
  expect(pmiRefusal(new Error('Something else'), true)).toBeUndefined()
})
