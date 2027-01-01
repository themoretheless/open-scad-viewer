import { defineAsyncComponent, h } from 'svet'

// Shown in place of a command panel while its module loads for the first time.
function PanelLoading(props: unknown) {
  const ru = (props as { locale?: string } | null)?.locale === 'ru'
  return h('small', { role: 'status', 'aria-busy': 'true', 'data-panel-loading': '' }, ru ? 'Загрузка…' : 'Loading…')
}

const ExpressionShellCheck = defineAsyncComponent(() => import('../../components/ExpressionShellCheck.svt'))
const SurfacePairChecks = defineAsyncComponent(() => import('../../components/SurfacePairChecks.svt'))
const ShellOpeningControls = defineAsyncComponent(() => import('../../components/ShellOpeningControls.svt'))
const StepPmiPanel = defineAsyncComponent(() => import('../../components/StepPmiPanel.svt'))
const DirectEditPanel = defineAsyncComponent(() => import('../../components/DirectEditPanel.svt'))
const RetainedFeaturePanel = defineAsyncComponent(() => import('../../components/RetainedFeaturePanel.svt'))
const SurfaceBodyPanel = defineAsyncComponent(() => import('../../components/SurfaceBodyPanel.svt'))
const SurfaceInspectionPanel = defineAsyncComponent(() => import('../../components/SurfaceInspectionPanel.svt'))
const SurfaceMapPanel = defineAsyncComponent(() => import('../../components/SurfaceMapPanel.svt'))
const BodyCheckPanel = defineAsyncComponent(() => import('../../components/BodyCheckPanel.svt'))
const SmoothBodyPanel = defineAsyncComponent(() => import('../../components/SmoothBodyPanel.svt'))
const BodySeamsPanel = defineAsyncComponent(() => import('../../components/BodySeamsPanel.svt'))
const SurfaceShapePanel = defineAsyncComponent(() => import('../../components/SurfaceShapePanel.svt'))
const MaterialTextureControls = defineAsyncComponent(() => import('../../components/MaterialTextureControls.svt'))
const SurfaceDeviationCheck = defineAsyncComponent(() => import('../../components/SurfaceDeviationCheck.svt'))
const SurfaceDistanceCheck = defineAsyncComponent(() => import('../../components/SurfaceDistanceCheck.svt'))
const ProfileBridgeCheck = defineAsyncComponent(() => import('../../components/ProfileBridgeCheck.svt'))
const FrozenGraphBodyPanel = defineAsyncComponent(() => import('../../components/FrozenGraphBodyPanel.svt'))
const SourceGraphG2Preview = defineAsyncComponent(() => import('../../components/SourceGraphG2Preview.svt'))
const SourceBodyFailureNotice = defineAsyncComponent(() => import('../../components/SourceBodyFailureNotice.svt'))
const CadDimensionOverlay = defineAsyncComponent(() => import('../../components/CadDimensionOverlay.svt'))
const SolidGcodePanel = defineAsyncComponent(() => import('../GcodePanel.svt'))
const SolidLaserPanel = defineAsyncComponent(() => import('../LaserCamPanel.svt'))
const VrControls = defineAsyncComponent(() => import('../../components/VrControls.svt'))
const SceneVirtualList = defineAsyncComponent(() => import('../../components/SceneVirtualList.svt'))
const SketchDimensionPanel = defineAsyncComponent(() => import('../../components/SketchDimensionPanel.svt'))
const ProfileIntersectionPresentation = defineAsyncComponent(
  () => import('../../components/ProfileIntersectionPresentation.svt'),
)
const CurvePointTrimControls = defineAsyncComponent(() => import('../../components/CurvePointTrimControls.svt'))
const CurveOffsetPreview = defineAsyncComponent(() => import('../../components/CurveOffsetPreview'))
const CurveOffsetConstructionInfo = defineAsyncComponent(() => import('../../components/CurveOffsetConstructionInfo'))
const CurveOffsetControls = defineAsyncComponent(() => import('../../components/CurveOffsetControls'))
const CoonsPreparationControls = defineAsyncComponent(() => import('../../components/CoonsPreparationControls'))
const ShellDistanceSummary = defineAsyncComponent(() => import('../../components/ShellDistanceSummary.svt'))
const SolidVolumeWitness = defineAsyncComponent(() => import('../../components/SolidVolumeWitness.svt'))
const SolidVolumeDistance = defineAsyncComponent(() => import('../../components/SolidVolumeDistance.svt'))
const PinnedMeasurementsPanel = defineAsyncComponent(() => import('../../components/PinnedMeasurementsPanel.svt'))
const BodyArrayRoundControls = defineAsyncComponent({
  loader: () => import('../../components/BodyArrayRoundControls.svt'),
  loadingComponent: PanelLoading,
})
const NurbsSweepRebuildControls = defineAsyncComponent({
  loader: () => import('../../components/NurbsSweepRebuildControls.svt'),
  loadingComponent: PanelLoading,
})
const HoleControls = defineAsyncComponent({
  loader: () => import('../../components/HoleControls.svt'),
  loadingComponent: PanelLoading,
})
const SolidStrengthPanel = defineAsyncComponent(() => import('../../components/SolidStrengthPanel.svt'))
const MaterialPathCheck = defineAsyncComponent(() => import('../../components/MaterialPathCheck.svt'))

const panels = {
  ExpressionShellCheck,
  SurfacePairChecks,
  ShellOpeningControls,
  StepPmiPanel,
  SurfaceBodyPanel,
  DirectEditPanel,
  RetainedFeaturePanel,
  SurfaceInspectionPanel,
  BodyCheckPanel,
  BodySeamsPanel,
  SmoothBodyPanel,
  SurfaceMapPanel,
  SurfaceShapePanel,
  MaterialTextureControls,
  SurfaceDeviationCheck,
  SurfaceDistanceCheck,
  ProfileBridgeCheck,
  FrozenGraphBodyPanel,
  SourceGraphG2Preview,
  SourceBodyFailureNotice,
  CadDimensionOverlay,
  SolidGcodePanel,
  SolidLaserPanel,
  VrControls,
  SceneVirtualList,
  SketchDimensionPanel,
  ProfileIntersectionPresentation,
  CurvePointTrimControls,
  CurveOffsetPreview,
  CurveOffsetConstructionInfo,
  CurveOffsetControls,
  CoonsPreparationControls,
  ShellDistanceSummary,
  SolidVolumeWitness,
  SolidVolumeDistance,
  PinnedMeasurementsPanel,
  MaterialPathCheck,
  SolidStrengthPanel,
  BodyArrayRoundControls,
  HoleControls,
  NurbsSweepRebuildControls,
}

export function createAsyncPanels() {
  return panels
}
