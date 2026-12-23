import { computed, type Ref } from 'svet'
import type { MainSolidJob, MainSolidProgress } from '../../../kernel/mainSolidProtocol'

/** Words for the running mesh task: its stage, progress bar and cancel button. */
export function describeMeshTask(
  meshTaskKind: Readonly<Ref<MainSolidJob['kind'] | null>>,
  meshTaskProgress: Readonly<Ref<MainSolidProgress | null>>,
  label: (ru: string, en: string) => string,
) {
  const meshTaskStage = computed(() => {
    const progress = meshTaskProgress.value
    if (meshTaskKind.value === 'meshBoolean')
      return `${label('Булева операция manifold', 'Manifold Boolean operation')} · ${progress?.completed ?? 0}/${progress?.total ?? 1}`
    if (meshTaskKind.value === 'meshTool') return label('Обработка меша', 'Processing mesh')
    if (meshTaskKind.value === 'meshExport') {
      const phase =
        progress?.phase === 'export'
          ? label('Экспорт файла', 'Exporting file')
          : label('Анализ меша', 'Inspecting mesh')
      return `${phase} · ${progress?.completed ?? 0}/${progress?.total ?? 2}`
    }
    if (meshTaskKind.value === 'meshImport') {
      const phase =
        progress?.phase === 'decode'
          ? label('Разбор файла', 'Decoding file')
          : progress?.phase === 'finalize'
            ? label('Сварка и индексация', 'Welding and indexing')
            : progress?.phase === 'check'
              ? label('Проверка manifold', 'Checking manifold topology')
              : progress?.phase === 'repair'
                ? label('Исправление топологии', 'Repairing topology')
                : label('Повторная проверка', 'Verifying the result')
      return `${phase} · ${progress?.completed ?? 0}/${progress?.total ?? 5}`
    }
    const phase =
      progress?.phase === 'repair'
        ? label('Исправление топологии', 'Repairing topology')
        : progress?.phase === 'verify'
          ? label('Повторная проверка', 'Verifying the result')
          : label('Проверка исходного меша', 'Checking the source mesh')
    return `${phase} · ${progress?.completed ?? 0}/${progress?.total ?? 3}`
  })
  const meshTaskPresentation = computed(() => {
    if (meshTaskKind.value === 'meshBoolean')
      return {
        className: 'boolean-progress',
        total: 1,
        progressLabel: label('Прогресс булевой операции', 'Boolean operation progress'),
        cancelLabel: label('Отменить булеву операцию', 'Cancel Boolean'),
      }
    if (meshTaskKind.value === 'meshTool')
      return {
        className: 'mesh-tool-progress',
        total: 1,
        progressLabel: label('Прогресс обработки меша', 'Mesh tool progress'),
        cancelLabel: label('Отменить обработку меша', 'Cancel mesh tool'),
      }
    if (meshTaskKind.value === 'meshImport')
      return {
        className: 'import-progress',
        total: 5,
        progressLabel: label('Прогресс импорта', 'Mesh import progress'),
        cancelLabel: label('Отменить импорт', 'Cancel import'),
      }
    if (meshTaskKind.value === 'meshExport')
      return {
        className: 'export-progress',
        total: 2,
        progressLabel: label('Прогресс экспорта', 'Mesh export progress'),
        cancelLabel: label('Отменить экспорт', 'Cancel export'),
      }
    return {
      className: 'repair-progress',
      total: 3,
      progressLabel: label('Прогресс manifold repair', 'Manifold repair progress'),
      cancelLabel: label('Отменить repair', 'Cancel repair'),
    }
  })
  return { meshTaskStage, meshTaskPresentation }
}
