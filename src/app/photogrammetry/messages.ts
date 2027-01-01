import { photoErrorText } from './errors'
import type { PhotoFitStatus } from './measure'
import type { PhotoSolidReport } from './solid'
import type { PhotoWorkerEvent } from './workerProtocol'

type Pair = readonly [russian: string, english: string]
const choose = (pair: Pair, ru: boolean) => pair[ru ? 0 : 1]

const STAGES: Record<string, Pair> = {
  decode: ['Подготовка фотографий', 'Preparing photos'],
  calibration: ['Исправление оптики по измеренной калибровке', 'Applying measured calibration'],
  chessboard: ['Измерение объектива по шахматке', 'Measuring the lens from the chessboard'],
  cameras: ['Поиск деталей и восстановление камер', 'Features and camera reconstruction'],
  depth: ['Восстановление глубины и поверхности', 'Depth and surface reconstruction'],
  solid: ['Замыкание тела', 'Closing the body'],
  texture: ['Перенос фотографий на поверхность', 'Putting the photos on the surface'],
  compare: ['Сравнение с эталоном', 'Comparing with the reference'],
  scale: ['Расчёт масштаба', 'Finding the scale'],
}
export function photoStage(stage: string, ru: boolean): string {
  return STAGES[stage] ? choose(STAGES[stage], ru) : stage
}

const WARNINGS: Record<'solid' | 'document' | 'texture', Pair> = {
  solid: ['Замкнуть тело не удалось. Поверхность сохранена.', 'The body could not be closed. The surface is kept.'],
  document: [
    'Малая копия для документа не получилась. Тело можно скачать в STL.',
    'The small copy for the document failed. The body can be downloaded as STL.',
  ],
  texture: [
    'Построить текстуру не удалось. Остальной результат сохранён.',
    'The texture could not be made. The other results are kept.',
  ],
}
const NO_GPU: Pair = [
  'Видеокарта не справилась, этот шаг посчитал процессор. На результат это не влияет.',
  'The graphics card could not do this step, so the processor did it. The result is not affected.',
]
/** Kernel messages are English; the plain sentence before them says what it means for the user. */
export function photoWarning(event: Extract<PhotoWorkerEvent, { type: 'warning' }>, ru: boolean): string {
  // The cause would only alarm: the step was done all the same.
  if (event.message.startsWith('WebGPU')) return choose(NO_GPU, ru)
  const detail = photoErrorText(event.message, ru)
  return event.stage ? `${choose(WARNINGS[event.stage], ru)} (${detail})` : detail
}

/** Kernel tests keep good bodies below this share and bodies hollowed by mistake above one half. */
export const DOUBTFUL_CARVED_SHARE = 0.15
/** A body seen from one side only has 45 to 65 % of its skin filled. */
export const DOUBTFUL_FILLED_SHARE = 0.45
/** Good bodies keep less than this share of the space seen empty inside. */
export const DOUBTFUL_EMPTY_SHARE = 0.01

/** Fewer photos than this share in one model means that the others were thrown away. */
export const FEW_REGISTERED_SHARE = 0.7

export function photoNumber(value: number, ru: boolean, digits = 2): string {
  return value.toLocaleString(ru ? 'ru' : 'en', { maximumFractionDigits: digits })
}

/** Never says all or nothing of a share that only comes close to it. */
export function photoPercent(share: number, ru: boolean): string {
  const percent = share * 100
  if (percent > 0 && percent < 0.1) return `< ${photoNumber(0.1, ru)} %`
  if (percent >= 99 && percent < 100) return `${photoNumber(Math.floor(percent * 10) / 10, ru)} %`
  return `${photoNumber(percent, ru, percent < 10 ? 1 : 0)} %`
}

/** Advice when many photos did not find their place in the model. */
export function photoFewRegistered(registered: number, photos: number, ru: boolean): string | null {
  if (photos === 0 || registered >= photos * FEW_REGISTERED_SHARE) return null
  return ru
    ? `Связано только ${registered} из ${photos} снимков, остальные не использованы. Снимайте чаще, с шагом 15–20°, чтобы соседние снимки перекрывались.`
    : `Only ${registered} of ${photos} photos fit together, and the others were not used. Take photos more often, every 15–20°, so that neighbours overlap.`
}

/** What is known besides the report of the body. */
export interface PhotoBodyContext {
  /** Share of the skin filled in, not counting the underside. */
  unseen?: number
  /** The cameras stand all round the body. */
  around?: boolean
  fewPhotos?: boolean
}

/** Reasons to doubt a closed body, in plain words. */
export function photoSolidDoubts(report: PhotoSolidReport, ru: boolean, context: PhotoBodyContext = {}): string[] {
  const doubts: Pair[] = []
  if (report.carvedShare > DOUBTFUL_CARVED_SHARE) {
    const share = photoPercent(report.carvedShare, ru)
    doubts.push([
      `${share} объёма вырезано, потому что камеры видели там пустоту. Если в предмете нет такого отверстия, форма неверна.`,
      `${share} of the volume was cut away because cameras saw empty space there. If the object has no such opening, the shape is wrong.`,
    ])
  }
  const unseen = context.unseen ?? report.filledShare
  if (unseen > DOUBTFUL_FILLED_SHARE) {
    const share = photoPercent(unseen, ru)
    const advice: Pair = context.fewPhotos
      ? ['Сначала добейтесь, чтобы связались все снимки.', 'First get all the photos to fit together.']
      : context.around
        ? [
            'Снимите ниже и чаще, чтобы были видны боковые стенки.',
            'Take photos from lower down and more often, so that the side walls are seen.',
          ]
        : ['Снимите предмет с остальных сторон.', 'Photograph the other sides too.']
    const under: Pair = report.base ? [' (без нижней стороны)', ' (not counting the underside)'] : ['', '']
    doubts.push([
      `${share} поверхности достроено без фотографий${under[0]}. ${advice[0]}`,
      `${share} of the surface was filled in without photos${under[1]}. ${advice[1]}`,
    ])
  }
  if (report.camerasInside > 0) {
    doubts.push([
      `Камер внутри тела: ${report.camerasInside}. Так не бывает, форма неверна.`,
      `Cameras inside the body: ${report.camerasInside}. That cannot be, the shape is wrong.`,
    ])
  }
  if (report.emptyInsideShare > DOUBTFUL_EMPTY_SHARE) {
    doubts.push([
      'Часть места, которое камеры видели пустым, оказалась внутри тела.',
      'Some space that the cameras saw empty ended up inside the body.',
    ])
  }
  if (report.bodyVolumes.length > 1) {
    doubts.push([
      `Получилось отдельных тел: ${report.bodyVolumes.length}. Среди них может быть фон.`,
      `Separate bodies: ${report.bodyVolumes.length}. Some may be background.`,
    ])
  }
  return doubts.map(pair => choose(pair, ru))
}

const FITS: Record<PhotoFitStatus, Pair> = {
  reliable: ['Совмещение надёжно.', 'The fit is reliable.'],
  unchecked: [
    'Совмещение не подтверждено: части эталона нет в модели, и проверить положение нечем. Числа могут быть неверны.',
    'The fit is not confirmed: a part of the reference is missing in the model, so nothing checks the position. The numbers may be wrong.',
  ],
  ambiguous: [
    'Подходит несколько положений, и какая сторона где, неизвестно. Расстояния одинаковы для всех этих положений.',
    'Several positions fit, and which side is which is not known. The distances are the same for all of them.',
  ],
  poor: [
    'Плохое совпадение: формы сильно расходятся. Проверьте файл, единицы и масштаб.',
    'Poor match: the shapes differ a lot. Check the file, its units and the scale.',
  ],
  'scale-at-limit': [
    'Размер не сошёлся: модель и эталон отличаются больше чем вдвое. Числам нельзя верить.',
    'The size did not settle: model and reference differ by more than two times. Do not trust the numbers.',
  ],
  'not-converged': [
    'Совмещение не закончилось. Числам нельзя верить.',
    'The fit did not finish. Do not trust the numbers.',
  ],
  'not-fitted': ['Совмещения не было.', 'No fit was made.'],
}
export function photoFitText(status: PhotoFitStatus, ru: boolean): string {
  return choose(FITS[status], ru)
}
