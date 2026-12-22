import type { WebGPURenderer } from '../../render/webgpuRenderer'
import { getDisplayBudget } from '../../render/displayBudgetSetting'
import type { RendererOperationsContext } from './rendererOperationsContext'
/** Replay the viewport settings held by the app onto a new or recovered renderer. */
export function applyRendererAppearance(context: RendererOperationsContext, instance: WebGPURenderer) {
  instance.setDisplayMode(context.options.displayMode.value)
  instance.setDefaultShadingModel(context.options.shadingModel.value)
  instance.setDefaultMaterial(context.options.defaultMaterialState())
  void instance.setMatcapTexture(context.options.matcapId.value).catch(() => {})
  void instance.setEnvMap(context.options.envId.value).catch(() => {})
  instance.setShadowsEnabled(context.options.shadowsEnabled.value)
  instance.setDisplayBudget(getDisplayBudget())
  instance.setBackgroundColor(context.options.effectiveCanvasColor())
  // Applied after the app-theme background so a theme backgroundColor wins.
  instance.setTheme(context.options.renderThemeId.value)
  instance.setSelectionMode(context.options.selectionMode.value)
  instance.setGridVisible(context.options.gridVisible.value)
  instance.setGridStep(context.options.gridStep.value)
}
