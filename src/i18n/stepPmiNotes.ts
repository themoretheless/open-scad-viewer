import type { StepPmiReport } from '../kernel/cadStepPmi'

type Note = NonNullable<StepPmiReport['pmi']>['diagnostics'][number]

const kinds: Record<string, string> = {
  PresentationOnly: 'В файле только рисунок обозначений: сами допуски не записаны',
  PresentationWithoutSemanticLink: 'Нарисованная выноска не связана с допуском',
  SemanticWithoutPresentation: 'К требованию в файле нет нарисованной выноски',
  UnsupportedPresentation: 'Рисунок обозначения из треугольников не показан',
  AmbiguousFaceBinding: 'Обозначение относится к нескольким граням, или часть граней не найдена',
}
/** Part of a kernel message and its translation, the first match wins. */
const patterns: [RegExp, string][] = [
  [/no unique persistent face binding/, 'Допуск не относится ни к одной грани тела'],
  [/^Datum (\S+) names no face/, 'База $1 не относится ни к одной грани тела'],
  [/datum feature names no face/, 'Базовый элемент не относится ни к одной грани тела'],
  [/^UNEQUALLY_DISPOSED/, 'Допуск прочитан без смещения поля'],
  [/^GEOMETRIC_TOLERANCE_WITH_DEFINED_/, 'Допуск прочитан без единичного участка'],
  [/without a single value/, 'У размера нет значения'],
  [/nominal value of a dimension is not clear/, 'У размера непонятно номинальное значение'],
  [/lower limit of a dimension is above/, 'Нижний предел размера выше верхнего'],
  [/^The value of the attribute "(.*)" is not/, 'Значение свойства «$1» не прочитано'],
  [/converted value of (\S+) mm/, 'Допуск записан не в единицах детали, проверьте значение $1 мм'],
  [/Both deviations of a dimension are the same/, 'Оба отклонения размера одинаковы'],
]

function translated({ kind, message }: Note): string {
  const known = kinds[kind]
  if (known) return known
  for (const [pattern, text] of patterns) {
    const match = pattern.exec(message)
    if (match) return text.replace('$1', match[1] ?? '')
  }
  return message
}

/** Notes with the same words become one, with all the entities that it is about. */
export function pmiNotes(notes: readonly Note[], ru: boolean): { text: string; about: string }[] {
  const groups = new Map<string, number[]>()
  for (const note of notes) {
    const text = ru ? translated(note) : note.message.replace(/ #\d+/, '')
    const list = groups.get(text) ?? []
    if (note.entity !== null) list.push(note.entity)
    groups.set(text, list)
  }
  return [...groups].map(([text, ids]) => ({
    text,
    about: ids.length
      ? ids
          .slice(0, 6)
          .map(id => '#' + id)
          .join(', ') + (ids.length > 6 ? ` … (${ids.length})` : '')
      : '',
  }))
}

/** Why a tolerance or a size was not written, by a part of the kernel message. */
const refusals: [string, string][] = [
  ['diameter needs a cylindrical face', 'Диаметр и радиус есть только у цилиндрической грани'],
  ['angle needs two flat faces', 'Углу нужны две плоские грани'],
  ['faces of a STEP distance are not parallel', 'Для расстояния грани или оси должны быть параллельны'],
  ['needs a flat or a cylindrical face', 'Размеру нужна плоская или цилиндрическая грань'],
  ['must not be zero', 'Размер между этими гранями равен нулю'],
  ['size needs one face', 'Диаметру нужна одна грань, расстоянию и углу — две'],
  ['must lie on one part', 'Обе грани размера должны быть на одной детали'],
  ['lower deviation of a STEP dimension', 'Нижнее отклонение должно быть меньше верхнего'],
  ['requires an AP242 document', 'Требования записываются только в файл AP242'],
  ['must lie on the same part', 'База должна быть на той же детали, что и грань с допуском'],
  ['already identifies another face', 'Такая буква базы в файле уже занята другой гранью'],
  ['requires a datum reference', 'Этому допуску нужна база'],
  ['one unambiguous product shape', 'Не удалось однозначно найти деталь этой грани в файле'],
]

/** The reason in plain words, or nothing for a refusal of another kind. */
export function pmiRefusal(error: unknown, ru: boolean): string | undefined {
  const message = error instanceof Error ? error.message : ''
  const known = refusals.find(([part]) => message.includes(part))
  return known && (ru ? known[1] : message)
}
