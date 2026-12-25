// Only the Studio iframe uses these presentation overrides. Keep application
// refs, persistence, history and command dispatch untouched when browsing files.
export function sceneTemplate(code, html, shell) {
  const setup = `
const studioFile = ref(window.__studioFile || '')
const studioSelect = () => { studioFile.value = window.__studioFile || '' }
window.addEventListener('studio-select', studioSelect)
onUnmounted(() => window.removeEventListener('studio-select', studioSelect))
const studioSource = computed(()=>['SourcePanel','EditorToolbar','EditorStats','ComputeInspector','ViewerToolbar','SelectionModes','DockRail'].includes(studioFile.value))
const studioProfile = computed(()=>['ExtrusionModes','ExtrusionTargets','ProfileContours','RevolveSettings','ProfileOperation','CommandActions'].includes(studioFile.value))
const studioDock = computed(()=>['ScenePanel','SceneObjects','GroupParent','TransformInspector','SlotDimensions','MaterialInspector','SolidDockBody'].includes(studioFile.value))
`
  if (shell) {
    html = html
      .replace(':open="exportDialogOpen"', ':open="exportDialogOpen || studioFile.startsWith(\'Export\')"')
      .replace(
        ':group-count="exportGroupCount"',
        ':group-count="studioFile===\'ExportGroups\' ? Math.max(2,exportGroupCount) : exportGroupCount"',
      )
      .replace(
        ':open="paletteOpen"',
        ":open=\"paletteOpen || studioFile==='PaletteSurface' || studioFile==='CommandList'\"",
      )
      .replace(':open="directModelerOpen &&', ':open="!studioSource && directModelerOpen &&')
      .replace(':open="meshModelerOpen &&', ':open="!studioSource && meshModelerOpen &&')
      .replace(':inert="!editorOpen', ':inert="!studioSource && !editorOpen')
      .replace('v-if="dockOpen"', 'v-if="dockOpen || studioSource"')
      .replace('v-if="dockTab === \'scene\'"', "v-if=\"dockTab === 'scene' && studioFile !== 'ComputeInspector'\"")
      .replace(
        'v-else-if="dockTab === \'inspect\'"',
        "v-else-if=\"dockTab === 'inspect' || studioFile === 'ComputeInspector'\"",
      )
  } else {
    code = code.replace(
      'dockOpen: dockOpen.value, sketchPane:',
      'dockOpen: studioDock.value || dockOpen.value, sketchPane:',
    )
    html = html
      .replace('collapsed: !dockOpen', 'collapsed: !dockOpen && !studioDock')
      .replace("pickMode==='edge' && selectedBody", "studioFile==='EdgeSelection' || pickMode==='edge' && selectedBody")
      .replace(
        'v-if="savedActiveGroup"',
        `v-if="savedActiveGroup || studioFile==='GroupParent'" :open="studioFile==='GroupParent'"`,
      )
      .replaceAll('savedActiveGroup.parent', 'savedActiveGroup?.parent')
      .replace(
        'v-if="selectedSketch || selectedBody" class="dock-props"',
        `v-if="selectedSketch || selectedBody || ['TransformInspector','MaterialInspector','SlotDimensions'].includes(studioFile)" class="dock-props"`,
      )
      .replace('v-if="selectedSlot" :key=', `v-if="selectedSlot || studioFile==='SlotDimensions'" :key=`)
      .replace('selectedSketch!.id', 'selectedSketch?.id')
      .replace('selectedSlot.length', 'selectedSlot?.length ?? 12')
      .replace('selectedSlot.width', 'selectedSlot?.width ?? 4')
      .replace('<template #primary><label>', '<template #primary><label data-studio-region="EdgeSelection">')
      .replace(
        '<template #distance><FormaRegion :source="planarDistanceUi" :state="{}"><template #quantity><label>',
        '<template #distance><FormaRegion :source="planarDistanceUi" :state="{}"><template #quantity><label data-studio-region="PlanarDistance">',
      )
      .replace(
        `<template #mode><label>{{ label('Тип скругления`,
        `<template #mode><label data-studio-region="FilletSettings">{{ label('Тип скругления`,
      )
      .replace("pane === '3d' && solidActive", "pane === '3d' && (solidActive || studioProfile)")
      .replace(
        "operation==='extrude' && profileChoices.length>1",
        "studioFile==='ProfileContours' || operation==='extrude' && profileChoices.length>1",
      )
      .replace(
        'options: profileChoices.map',
        "options: (studioFile==='ProfileContours' && profileChoices.length<2 ? [{id:'outer',name:label('Внешний контур','Outer contour')},{id:'inner',name:label('Отверстие','Hole')}] : profileChoices).map",
      )
      .replace(
        'v-if="operation === \'extrude\'" :source="extrusionTargetsUi"',
        'v-if="operation === \'extrude\' || studioFile===\'ExtrusionTargets\'" :source="extrusionTargetsUi"',
      )
      .replace(
        'v-if="operation === \'revolve\'" :source="revolveSettingsUi"',
        'v-if="operation === \'revolve\' || studioFile===\'RevolveSettings\'" :source="revolveSettingsUi"',
      )
      .replace(
        "operation === 'revolve' ? label('Вращение",
        "(operation === 'revolve' || studioFile==='RevolveSettings') ? label('Вращение",
      )
      .replace("pane === '3d' && subtract", "pane === '3d' && (subtract || studioFile==='SubtractPanel')")
      .replace(
        "pane === '3d' && selectedBody && !commandActive",
        "pane === '3d' && (studioFile==='WorkspaceActionBar' || selectedBody && !commandActive)",
      )
      .replace("selectedBody.name || label('Тело'", "selectedBody?.name || label('Тело'")
      .replace(
        "tool==='rectangle' && pane===mode",
        "(tool==='rectangle' || studioFile==='SketchAuthoring') && pane===mode",
      )
      .replace(
        'v-if="dockOpen" class="dock-body"',
        'v-if="dockOpen || studioDock" :key="studioDock ? studioFile : 0" class="dock-body"',
      )
      .replace(
        'showScene:dockStacked',
        "showScene:studioDock ? !['TransformInspector','MaterialInspector','SlotDimensions'].includes(studioFile) : dockStacked",
      )
      .replace(
        'showProperties:dockStacked',
        "showProperties:studioDock ? ['TransformInspector','MaterialInspector','SlotDimensions'].includes(studioFile) : dockStacked",
      )
      .replace(
        "(['push','shell','split','chamfer'].includes(advancedOp)",
        "(['PlanarDistance','PlanarEdit'].includes(studioFile) || ['push','shell','split','chamfer'].includes(advancedOp)",
      )
      .replace(
        'v-else-if="advancedOp && pane ===',
        "v-else-if=\"(['FilletSettings','LoftPanel','SurfaceDirections','CurveMatch','SweepOrientation'].includes(studioFile) && pane==='3d') || advancedOp && pane ===",
      )
      .replace(
        "advancedOp==='edge-fillet' && selectedBody?.brep\" :source",
        "studioFile==='FilletSettings' || advancedOp==='edge-fillet' && selectedBody?.brep\" :source",
      )
      .replace(
        "advancedOp==='nurbs-curve-match'\" :source",
        "studioFile==='CurveMatch' || advancedOp==='nurbs-curve-match'\" :source",
      )
      .replace(
        "advancedOp==='nurbs-loft'||advancedOp==='nurbs-sweep'||advancedOp==='nurbs-patch'\"",
        "['LoftPanel','SurfaceDirections','SweepOrientation'].includes(studioFile) || advancedOp==='nurbs-loft'||advancedOp==='nurbs-sweep'||advancedOp==='nurbs-patch'\"",
      )
      .replace(
        "advancedOp==='nurbs-sweep'\" op=",
        "studioFile==='SweepOrientation' || advancedOp==='nurbs-sweep'\" op=",
      )
      .replace(
        'v-if="selectedBody" :source="materialInspectorUi"',
        `v-if="selectedBody || studioFile==='MaterialInspector'" :source="materialInspectorUi"`,
      )
      .replaceAll('selectedBody.material', 'selectedBody?.material')
  }
  return code
    .replace('</script>', () => setup + '</script>')
    .replace(/<template src="[^"]+" \/>/, () => '<template>\n' + html + '\n</template>')
}
