import { sourceBodyRecordOptions } from '../../../kernel/sourceBodyArchive'
import { useSolidStepTools } from '../useSolidStepTools'

import type { SourceBodyToolsOptions } from '../useSourceBodyTools'
import { useSourceWallDisplay } from './wallDisplay'
import { sourceWallRequest } from './wallRequest'
import { useSourceWallState } from './wallState'

/** Qualify wall thickness of the selected exact body between chosen sides, by scan, or over all face pairs. */
export function useSourceWall(
  options: SourceBodyToolsOptions,
  selectedSourceBody: ReturnType<typeof useSolidStepTools>['selectedSourceBody'],
) {
  const { document, objectSelectable, props, isRestoreDisposed, restoringDraft } = options
  const state = useSourceWallState(options, selectedSourceBody)
  const { controls } = state
  const {
    sourceWallPending,
    sourceWallError,
    sourceWallResult,
    sourceWallOpen,
    sourceWallCoverageResult,
    sourceWallCoverageMode,
    sourceWallScanResult,
    sourceWallScanMode,
    sourceWallGroups,
    sourceWallMinimum,
    sourceWallTolerance,
    sourceWallInputError,
  } = controls
  async function qualifySourceWall(scan = false, coverage = false) {
    sourceWallScanMode.value = scan
    sourceWallCoverageMode.value = coverage
    state.clearSourceWall()
    const record = selectedSourceBody.value,
      source = document.value,
      generation = state.generation()
    if (
      !record ||
      !props.open ||
      !sourceWallOpen.value ||
      restoringDraft.value ||
      !objectSelectable(record.id) ||
      (!scan && !coverage && sourceWallGroups.value.some(g => !g.length))
    )
      return
    if (sourceWallInputError.value) {
      sourceWallError.value = sourceWallInputError.value
      return
    }
    sourceWallPending.value = true
    try {
      const {
        faceDisplay: _faceDisplay,
        stepExchange: _stepExchange,
        seamQualification: _seamQualification,
        ...recordOptions
      } = sourceBodyRecordOptions(record)
      const result = await state.worker.run({
        kind: 'sourceBodyRestore',
        options: {
          ...recordOptions,
          displaySegments: 0,
          ...sourceWallRequest(
            coverage ? 'coverage' : scan ? 'scan' : 'sides',
            sourceWallGroups.value,
            sourceWallMinimum.value,
            sourceWallTolerance.value,
          ),
        },
      })
      if (
        generation !== state.generation() ||
        document.value !== source ||
        selectedSourceBody.value !== record ||
        !props.open ||
        !sourceWallOpen.value ||
        isRestoreDisposed()
      )
        return
      if (!result.admitted || (coverage ? !result.wallCoverage : scan ? !result.wallScan : !result.wallQualification))
        throw Error(result.diagnostics.reason)
      if (coverage) sourceWallCoverageResult.value = result.wallCoverage!
      else if (scan) sourceWallScanResult.value = result.wallScan!
      else sourceWallResult.value = result.wallQualification!
    } catch (e) {
      if (generation === state.generation()) sourceWallError.value = e instanceof Error ? e.message : String(e)
    } finally {
      if (generation === state.generation()) sourceWallPending.value = false
    }
  }
  return { ...controls, ...useSourceWallDisplay(options, selectedSourceBody, controls), qualifySourceWall }
}
