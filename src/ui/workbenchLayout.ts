import {
  workbenchLayout as rustLayout,
  type WorkbenchInput,
  type WorkbenchLayout,
} from '../forma/paletteKernel.mjs'
import solidWorkbench from '../../forma-studio/project/viewport/solid-workbench.json'

export type { WorkbenchInput, WorkbenchLayout }

/**
 * Column budget for the direct modeler workbench (roadmap C5): sketch pane,
 * viewport, command panel and the side dock that holds the scene tree and the
 * inspector. The numbers are exposed to CSS as `--dm-*` custom properties on
 * `.direct-workspace`; the stylesheet only reads them.
 */
export const WORKBENCH_TOKENS = solidWorkbench.dimensions

export function workbenchLayout(input: WorkbenchInput): WorkbenchLayout {
  return rustLayout(input, WORKBENCH_TOKENS)
}

/** CSS custom properties consumed by `direct-modeler.css`. */
export function workbenchCssVars(layout: WorkbenchLayout): Record<string, string> {
  const t = WORKBENCH_TOKENS
  return {
    '--dm-dock-w': `${t.dockWidth}px`,
    '--dm-dock-rail': `${t.dockRail}px`,
    '--dm-command-w': `${t.commandWidth}px`,
    '--dm-viewport-min': `${t.viewportMin}px`,
    '--split': `${layout.split}%`,
  }
}
