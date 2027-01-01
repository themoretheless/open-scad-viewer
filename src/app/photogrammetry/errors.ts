import { PhotoExportError } from './export'
import { PhotoInputError } from './input'

/** A message that follows the language of the page, also after it was shown. */
export type PhotoText = (ru: boolean) => string

const INPUT: Record<PhotoInputError['code'], string> = {
  limit: 'В этой версии можно добавить до 24 фотографий.',
  size: 'файл больше 40 МБ.',
  focal: 'Эквивалентное фокусное расстояние должно быть от 8 до 1000 мм.',
  format: 'этот браузер не открывает такой формат. Сохраните снимок как JPG.',
  decode: 'снимок не открывается. Сохраните его как JPG заново или уберите.',
  small: 'снимок слишком маленький или узкий, нужно не меньше 48 пикселей по каждой стороне.',
  pixels: 'снимок больше 50 мегапикселей.',
}
const EXPORT: Record<PhotoExportError['code'], readonly [string, string]> = {
  width: ['Сначала задайте размер.', 'Set the size first.'],
  solid: [
    'Тело получилось незамкнутым, в документ его добавить нельзя.',
    'The body is not closed and cannot go into the document.',
  ],
  extent: ['У модели нет ширины.', 'The model has no width.'],
  budget: [
    'Тело не помещается в текст документа. Скачайте STL.',
    'The body does not fit into the document text. Download the STL.',
  ],
}
/** Fixed messages of the kernel and of the STL reader, found by a part of their text. */
const KNOWN: readonly (readonly [part: string, russian: string])[] = [
  [
    'Could not initialize 3D',
    'Не удалось связать снимки. Нужны резкие снимки с перекрытием, сделанные с разных мест, и верное фокусное расстояние.',
  ],
  [
    'Insufficient multi-view depth agreement',
    'Снимки слишком мало согласуются, поверхность построить не удалось. Остались только точки.',
  ],
  ['transport limits', 'Результат слишком большой для передачи. Возьмите меньше снимков или детализацию «Черновик».'],
  ['planning budget', 'Не хватает памяти на столько снимков. Возьмите меньше снимков или детализацию «Черновик».'],
  [
    'budget exceeded',
    'Поверхность слишком большая для этого шага. Возьмите меньше снимков или детализацию «Черновик».',
  ],
  ['allocation failed', 'Не хватило памяти. Возьмите меньше снимков.'],
  ['too large for the photo kernel', 'Не хватило памяти. Возьмите меньше данных.'],
  [
    'chessboard is visible in',
    'Доску целиком видно меньше чем на трёх снимках. Проверьте число углов и снимите её ещё раз.',
  ],
  ['vary the board tilt', 'Снимки доски слишком похожи. Снимите её под разными наклонами.'],
  ['above the base plane', 'Над столом ничего не нашлось. Выключите «Предмет стоит на столе» и попробуйте ещё раз.'],
  ['triangles face away', 'Поверхность вывернута, замкнуть её не удалось.'],
  ['No valid body with at most', 'Простая копия тела не получилась.'],
  ['Texture needs', 'Для текстуры нужен хотя бы один связанный снимок.'],
  ['simplify the surface', 'Поверхность слишком сложная для текстуры.'],
  ['exceeds 64 MiB', 'Файл STL больше 64 МБ.'],
  ['STL triangle count', 'Слишком много треугольников для текстового STL. Сохраните файл как двоичный STL.'],
  ['no non-degenerate triangles', 'В файле STL нет ни одного треугольника с площадью.'],
  ['STL', 'Файл повреждён или это не STL.'],
  ['exceeds 128 KiB', 'Файл калибровки больше 128 КБ.'],
  ['photo-calibration version 1', 'Это не файл измеренной калибровки.'],
]

/** What went wrong, in the language of the page. Rare kernel messages stay as they are. */
export function photoErrorText(error: unknown, ru: boolean): string {
  if (error instanceof PhotoExportError) return EXPORT[error.code][ru ? 0 : 1]
  const text = error instanceof Error ? error.message : String(error)
  if (!ru) return text
  if (error instanceof PhotoInputError) return `${error.filename ? `${error.filename}: ` : ''}${INPUT[error.code]}`
  return KNOWN.find(([part]) => text.includes(part))?.[1] ?? text
}
