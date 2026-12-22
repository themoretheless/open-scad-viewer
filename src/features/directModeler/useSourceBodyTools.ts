import { useSourceSeam } from './useSourceBodyTools/seam'
import { useSourceWall } from './useSourceBodyTools/wall'
import { type SourceBodyResult } from '../../kernel/sourceBody'
import type { Pane } from './helpers'
import { useSolidStepTools, type StepToolsOptions } from './useSolidStepTools'
import { type Point2 } from '../../app/directModeling'
import { type ShallowRef } from 'svet'

export interface SourceBodyToolsOptions extends StepToolsOptions {
  objectInView: (id: string) => boolean
  objectSelectable: (id: string) => boolean
  project: (p: ArrayLike<number>, pane: Pane) => Point2
  sourceDisplayResults: ShallowRef<Record<string, SourceBodyResult>>
  isExpressionFaceHighlighted: (body: string, face: number) => boolean
}

export function useSourceBodyTools(options: SourceBodyToolsOptions) {
  const step = useSolidStepTools(options)
  return {
    ...step,
    ...useSourceSeam(options, step.selectedSourceBody),
    ...useSourceWall(options, step.selectedSourceBody),
  }
}
