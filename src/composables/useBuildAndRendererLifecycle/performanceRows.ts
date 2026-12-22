import { type BuildPerformanceSample } from '../../app/buildPerformance'
import type { Language } from '../../i18n/appStrings'

export interface SweepViewportProgressSnapshot {
  sections: number
  deviation: number
  budget: number
  profileRegularityCertified?: boolean | undefined
  wallRegularityCertified?: boolean | null | undefined
  certifiedErrorUpper?: number | null | undefined
  continuousErrorUpper?: number | undefined
  phaseResolved?: boolean | undefined
  frameTransportCertified?: boolean | undefined
}

export const performanceMs = (value: number | null | undefined) => (value == null ? '—' : `${value.toFixed(1)} ms`)

/** Label and value pairs of the build performance panel for the latest published build. */
export function buildPerformanceRows(sample: BuildPerformanceSample | undefined, lang: Language) {
  if (!sample) return []
  const ru = lang === 'ru'
  return [
    [ru ? 'Разбор исходника' : 'Parse', performanceMs(sample.phases.parseMs)],
    [ru ? 'Инициализация ядра' : 'Kernel initialization', performanceMs(sample.phases.initializeMs)],
    [ru ? 'Вычисление геометрии' : 'Geometry evaluation', performanceMs(sample.phases.evaluateMs)],
    [ru ? 'Анализ геометрии' : 'Geometry analysis', performanceMs(sample.phases.analyzeMs)],
    [ru ? 'Вся работа в Worker' : 'Worker total', performanceMs(sample.workerMs)],
    [ru ? 'Запрос → проверенный результат' : 'Request → validated result', performanceMs(sample.hostMs)],
    [ru ? 'Публикация сцены (CPU)' : 'Scene publication (CPU)', performanceMs(sample.publicationMs)],
    [
      ru ? 'Публикация → отправка кадра' : 'Publication → frame submission',
      performanceMs(sample.publicationToSubmitMs),
    ],
    [ru ? 'Правка → отправка кадра' : 'Edit → frame submission', performanceMs(sample.editToSubmitMs)],
    [ru ? 'Переданные буферы' : 'Transferred buffers', `${(sample.transferBytes / 1024).toFixed(1)} KiB`],
    [
      ru ? 'Загрузка вершин и индексов на GPU' : 'Vertex/index GPU upload',
      sample.upload ? `${(sample.upload.geometryUploadBytes / 1024).toFixed(1)} KiB` : '—',
    ],
    [ru ? 'Новые буферы вершин и индексов' : 'New vertex/index buffers', sample.upload?.geometryBuffersCreated ?? '—'],
    [
      ru ? 'Объекты с повторно использованной геометрией' : 'Entities reusing geometry',
      sample.upload?.reusedEntities ?? '—',
    ],
  ]
}
