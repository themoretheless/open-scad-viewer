// Native Solid supplies these view models at runtime (forma-studio/src/viewport/viewport.rs).
// Match project::compose_layer with a centered popup in the preview window.
function overlayState(windowWidth, windowHeight, panelWidth, panelHeight) {
  return {
    windowWidth,
    windowHeight,
    panelWidth,
    panelHeight,
    panelColumns: [(windowWidth - panelWidth) / 2, panelWidth, '*'],
    panelRows: [(windowHeight - panelHeight) / 2, panelHeight, '*'],
    backdrop: true,
    backdropFill: { expr: '#00000066' },
  }
}

const examples = {
  'WorkspaceOverlay.ui': overlayState(880, 500, 480, 280),
  'ExportFormats.ui': {
    title: 'Формат экспорта',
    pending: false,
    contentWidth: 600,
    tracks: [150, 150, 150, 150],
    width: 600,
    height: 156,
    cardWidth: 144,
    cardHeight: 64,
    options: ['stl', 'stl_binary', '3mf', 'obj', 'ply', 'off', 'amf'].map((id, index) => ({
      id,
      selected: index === 0,
      label: ['STL (ASCII)', 'STL (binary)', '3MF', 'OBJ', 'PLY', 'OFF', 'AMF'][index],
      hint: ['obj', 'ply', 'off'].includes(id) ? 'Для CAD' : 'Для печати',
    })),
  },
  'WorkbenchShell.ui': {
    width: 880,
    height: 500,
    windowFill: { expr: '#1e1d1b' },
    headerHeight: 42,
    controlHeight: 30,
    rows: [42, '*'],
    headerRows: [6, 30, 5, 1],
    workspaceRow: 2,
    columns: [12, 136, 8, 64, 8, '*', 8, 110, 8, 140, 12],
    modeColumns: ['*', 118, '*'],
    fileName: 'OpenSCAD',
    fileWidth: 136,
    showChevron: true,
    showModeSwitch: true,
    workspaceMode: 'solid',
    showBadge: true,
    showStatusbar: true,
    statusHintWidth: 0,
    statusSummary: 'Плоскость: XY   Выбрано: 0',
  },
  'EdgeSelection.ui': {
    width: 428,
    height: 32,
    choiceWidth: 152,
    addWidth: 108,
    primaryLabel: 'Выбрать ребро',
    additionalLabel: 'Ещё одно ребро',
    addLabel: 'Добавить',
    addDisabled: true,
    countLabel: '0',
  },
  // Desktop control sizes from viewport::window_scene (1280px wide).
  'ShellActions.ui': {
    height: 28,
    width: 36 + 154 + 92 + 78 + 28 + 4 * 6,
    sourceWidth: 36,
    commandWidth: 154,
    commandTextWidth: 92,
    generatorsWidth: 92,
    exportWidth: 78,
    showNativeSettings: true,
    compactActions: false,
  },
  'HistoryTools.ui': {
    width: 64,
    buttonWidth: 32,
    height: 28,
    canUndo: true,
    canRedo: false,
    undoTitle: 'Отменить · Ctrl/⌘ Z',
    redoTitle: 'Повторить · Ctrl/⌘ Shift Z',
  },
  'LoftPanel.ui': {
    width: 260,
    showTitle: true,
    title: 'Лофт',
    listHeight: 140,
    curves: [
      { id: 'a', label: 'Эскиз 1', active: true },
      { id: 'b', label: 'Эскиз 2', active: false },
    ],
  },
  'CanvasHud.ui': { width: 520, snapEnabled: true, snapText: 'Привязка' },
}

// The Studio vector text primitive consumes plain strings. Native controls use styled runs.
const runs = text => text
const labels = {
  apply: 'Применить',
  cancel: 'Отмена',
  open: 'Открыть',
  save: 'Сохранить',
  label: 'Размер',
  title: 'Параметры',
  heading: 'Сцена',
  edge: 'Ребро',
  body: 'Тело',
  face: 'Грань',
  point: 'Точка',
  count: '1',
  primary: 'Выбрать ребро',
  additional: 'Ещё одно',
  add: 'Добавить',
  input: 'Ввод',
  snap: 'Привязка',
  tools: 'Инструменты',
  create: 'Создать',
  move: 'Переместить',
  isolate: 'Изолировать',
  group: 'Группа',
  source: 'Код',
  commands: 'Команды',
  export: 'Экспорт',
  generators: 'Генераторы',
  render: 'Построить',
  auto: 'Авто',
  reset: 'Сбросить',
  split: 'Разделить по группам',
  zip: 'Архив ZIP',
  quality: 'Качество',
  qualityHint: '0,1 мм',
  hint: 'Выберите объект',
  name: 'Корпус',
  empty: 'Нет объектов',
  axis: 'Ось',
  angle: 'Угол',
  length: 'Длина',
  width: 'Ширина',
  height: 'Высота',
  offset: 'Смещение',
  section: 'Параметры',
  order: 'Порядок',
  fit: 'Вписать',
  grid: 'Сетка',
  projection: 'Проекция',
  shaded: 'Заливка',
  edges: 'Рёбра',
  plane: 'Плоскость',
  pick: 'Выбрать грань',
  planePlaceholder: 'Выберите плоскость',
  bodyPlaceholder: 'Выберите тело',
  summary: '1 тело',
  statusSummary: 'Готово',
  backend: 'Metal',
  result: 'Результат',
  x: 'X',
  y: 'Y',
  area: 'Площадь',
  volume: 'Объём',
  meshes: 'Сетки',
  triangles: 'Треугольники',
  focus: 'В фокус',
  deselect: 'Снять выбор',
  exportFormat: 'STL',
  search: 'Поиск',
}
function sampleRows(names) {
  return names.map((label, i) => ({
    names: label,
    id: 'item' + i,
    key: 'item' + i,
    label,
    name: label,
    title: label,
    text: label,
    caption: label,
    value: String(i + 1),
    initial: '12',
    inputKey: 'input' + i,
    active: i === 0,
    selected: i === 0,
    checked: i === 0,
    disabled: false,
    invalid: false,
    header: false,
    reversed: false,
    side: i ? 'b' : 'a',
    mark: '◆',
    nameWidth: 180,
    swatch: { expr: '#f2853a' },
    labelRuns: runs(label),
    nameRuns: runs(label),
    runs: runs(label),
    captionRuns: runs(label),
    namesRuns: runs('Корпус'),
    subRuns: runs('Модель'),
    col: i + 1,
    row: 1,
    index: i,
    position: i + 1,
    tab: i ? -1 : 0,
    domId: 'row-' + i,
    description: 'row-' + i,
    hasDetail: false,
    hasShortcut: false,
    className: '',
    width: 100,
  }))
}
function designData(files, entry) {
  const name = entry
    .split('/')
    .at(-1)
    .slice(0, -3)
    .replace(/^Native/, '')
  const title =
    {
      ExportModal: 'Экспорт',
      ExportSurface: 'Экспорт',
      GeneratorModal: 'Генератор',
      PaletteModal: 'Команды',
      MaterialInspector: 'Материал',
      TransformInspector: 'Преобразование',
      SketchAuthoring: 'Эскиз',
      SubtractPanel: 'Вычитание',
      ScenePanel: 'Сцена',
      PlanarEdit: 'Редактирование',
      ProfileOperation: 'Профиль',
      EmptyPane: 'Нет модели',
      LoftPanel: 'Лофт',
      ExportSettings: 'Качество',
      PrimitiveBar: 'Примитивы',
      ExtrusionModes: 'Выдавливание',
      SweepOrientation: 'Ориентация',
      CurveMatch: 'Сопряжение',
      ComputeInspector: 'Вычисления',
    }[name] ?? labels.title
  const state = {
    width: 320,
    height: 180,
    innerWidth: 296,
    inputWidth: 128,
    inputInnerWidth: 112,
    labelWidth: 124,
    buttonWidth: 92,
    panelWidth: 600,
    panelHeight: 480,
    contentWidth: 564,
    headerTextWidth: 480,
    halfWidth: 144,
    quarterWidth: 70,
    rowHeight: 32,
    cardHeight: 56,
    cardWidth: 132,
    listHeight: 144,
    listWidth: 320,
    viewportHeight: 144,
    scrollHeight: 260,
    barWidth: 360,
    barHeight: 36,
    textHeight: 184,
    headerHeight: 48,
    footerHeight: 48,
    formatsHeight: 156,
    settingsHeight: 84,
    groupsHeight: 96,
    resultsHeight: 180,
    trackWidth: 500,
    tickWidth: 140,
    pad: 12,
    spacer: 8,
    iconWidth: 26,
    col2A: 142,
    col2B: 142,
    col3A: 94,
    col3B: 94,
    col3C: 94,
    row1W: 92,
    row2W: 92,
    thumbLeft: 120,
    index: 1,
    max: 3,
    size: 2,
    segments: 32,
    minSegments: 3,
    maxSegments: 128,
    conversionMax: 100,
    conversionValue: 50,
    widthText: '20',
    heightText: '10',
    lengthText: '40',
    angleText: '90',
    value: '12',
    angle: 90,
    offset: 0,
    tolerance: '0.01',
    scale: '1',
    endRadius: '2',
    axis: 'x',
    pickMode: 'body',
    selectionMode: 'face',
    edgesAvailable: true,
    controlPointsAvailable: true,
    displayMode: 'shaded',
    workspaceMode: 'solid',
    gizmoMode: 'move',
    navigationMode: 'orbit',
    dockTab: 'scene',
    mode: 'round',
    current: 'Корпус',
    parentLabel: 'Сборка',
    listId: 'commands',
    title,
    heading: 'Сцена',
    titleRuns: runs(title),
    sectionRuns: runs(title),
    query: '',
    source: 'cube(20);',
    detail: 'Откройте файл или создайте модель',
    reason: 'Выберите объект',
    report: 'Готово',
    description: 'Выберите операцию',
    backendSummary: 'Metal',
    areaPrefix: 'Площадь ',
    areaValue: '600 мм²',
    volumeValue: '1000 мм³',
    trianglesValue: '12',
    meshesValue: '1',
    note: 'Готово',
    zipHint: 'Один архив',
    splitHint: 'Отдельные файлы',
    commandHelp: 'Поиск команд',
    toolbarClass: 'toolbar',
    gpuDotClass: 'ready',
    statusClass: 'ready',
    sampleRuns: runs('OpenSCAD'),
    toggleSource: 'icons/chevron.svg',
  }
  for (const [, key] of files[entry].matchAll(/\bstate\.(\w+)/g)) {
    if (Object.hasOwn(state, key)) continue
    const stem = key.replace(/(?:Label|Title|Runs|Text|Title\d)$/, '')
    const label = labels[stem] ?? stem.replace(/([A-Z])/g, ' $1')
    if (/Width$/.test(key)) state[key] = 100
    else if (/Height$/.test(key)) state[key] = 36
    else if (/Runs$/.test(key)) state[key] = runs(label)
    else if (
      /^(?:pending|busy|disabled|rendering|picking|boxSelect|editorOpen|smoothDisplay|gridVisible|moveDisabled|createIn|sketchOpen|openPeriodic|split|zip|snapEnabled|autoRender|isolated|reverse|addDisabled|saveDisabled|toolsOpen|createOpen|isOrthographic)$/.test(
        key,
      )
    )
      state[key] = false
    else if (/(?:Tracks|Rows|Columns)$/.test(key)) state[key] = ['*', '*', '*', '*']
    else if (/(?:Label|Title|Text|Title\d|Placeholder|Path|Icon)$/.test(key) || key in labels) state[key] = label
  }
  return state
}

let catalog = {}
function toDesignValue(value, key = '') {
  if (Array.isArray(value)) {
    if (/Runs$/.test(key)) return value.map(run => run.text).join('')
    return value.map(item => toDesignValue(item))
  }
  if (value && typeof value === 'object')
    return Object.fromEntries(
      Object.entries(value)
        .filter(([, item]) => item != null)
        .map(([k, item]) => [k, toDesignValue(item, k)]),
    )
  if (!['initial', 'value', 'text'].includes(key) && /^#[a-f0-9]{6,8}$/i.test(value)) return { expr: value }
  return value
}
export function setCatalog(data) {
  catalog = toDesignValue(data)
  // The vector editor expands scrollable lists and cannot mount the GPU underlay.
  for (const file of ['EdgeChoices.ui', 'GroupChoices.ui']) {
    const menu = catalog[file]?.state
    if (menu)
      menu.items = menu.items
        .slice(0, Math.floor(menu.height / 32) - Number(menu.isEdgeMenu))
        .map(item => ({ ...item, label: item.runs[0].text }))
  }
  const palette = catalog['NativePaletteModal.ui']?.state
  if (palette) {
    palette.items = palette.items.slice(0, Math.floor(palette.resultsHeight / 48))
    palette.listHeight = palette.resultsHeight
  }
  const workspace = catalog['SolidWorkspace.ui']?.state
  if (workspace) workspace.hasSceneMesh = false
}
export function sceneFor(file) {
  const owner = {
    'LeftText.component.ui': 'NativeExportModal.ui',
    'SolidButton.component.ui': 'NativeExportModal.ui',
    'SketchIcon.component.ui': 'ShellActions.ui',
    'SurfaceBox.component.ui': 'ShellActions.ui',
    'PanelFill.component.ui': 'WorkspaceOverlay.ui',
    'SolidCanvasLayer.component.ui': 'SolidWorkspace.ui',
    'ToolButton.component.ui': 'HistoryTools.ui',
  }[file]
  return catalog[owner ?? file]?.scene
}
export function previewState(files, entry) {
  if (!entry.startsWith('project/')) return {}
  const state = designData(files, entry)
  const source = files[entry]
  // Only infer direct boolean guards and iteration inputs, never change the compiler.
  for (const [, key] of source.matchAll(/\bin\s+state\.(\w+)/g)) state[key] = []
  for (const [, key] of source.matchAll(/(?:\bif\s+|!\s*|&&\s*|\|\|\s*)state\.(\w+)\b(?!\s*(?:[!=<>]=|\.))/g))
    state[key] = false
  for (const [, key] of source.matchAll(/state\.(\w+)\s*\?/g)) state[key] = false
  const rows = sampleRows
  const fields = rows(['X', 'Y', 'Z'])
  const quality = rows(['Черновик', 'Обычное', 'Точное', 'Максимум'])
  const tabs = rows(['Сцена', 'Свойства']).map((row, i) => ({
    ...row,
    source: i ? 'icons/grid.svg' : 'icons/pick-body.svg',
    path: 'M4 4h16v16H4z',
    iconPath: 'M4 4h16v16H4z',
  }))
  const panels = {
    CommandList: { items: rows(['Создать эскиз', 'Вписать в окно']), rowHeight: 40 },
    PaletteModal: { items: rows(['Создать эскиз', 'Вписать в окно']), itemTextWidth: 340, panelHeight: 300 },
    SceneObjects: { items: rows(['Корпус', 'Крышка']) },
    EdgeChoices: { items: rows(['Ребро 1', 'Ребро 2']) },
    GroupChoices: { items: rows(['Корпус', 'Крепёж']) },
    ScenePanel: { empty: true },
    DockBody: { showProperties: true },
    MenuChoices: { isFileMenu: true, itemWidth: 312, textWidth: 260 },
    ExtrusionModes: { modes: rows(['Добавить', 'Вычесть', 'Отдельно']) },
    ExtrusionTargets: { planeChoice: '', planePlaceholder: 'Плоскость XY', picking: false },
    Topbar: { modes: rows(['Solid', 'Mesh']).map((r, i) => ({ ...r, id: i ? 'mesh' : 'solid', hint: r.label })) },
    SketchTools: { tools: tabs, barWidth: 180, buttonWidth: 36 },
    SolidDockRail: { tabs },
    DockRail: {
      tabs: tabs.map((tab, i) => ({ ...tab, shown: !i })),
      canPair: true,
      pairLabel: 'Сцена и инспектор вместе',
    },
    SketchAuthoring: { fields },
    TransformInspector: { fields },
    MaterialInspector: { fields, hasMaterial: true },
    SubtractPanel: { fields: rows(['Тело A', 'Тело B']) },
    SurfaceDirections: { sections: rows(['Сечение 1', 'Сечение 2']) },
    ProfileContours: { options: rows(['Контур 1', 'Контур 2']) },
    LoftPanel: { curves: rows(['Эскиз 1', 'Эскиз 2']) },
    ExportQuality: { options: quality, contentWidth: 560, width: 560 },
    ExportModal: {
      options: quality,
      cardColumns: [136, 136, 136, 136],
      cardRows: [60, 60],
      cardsGridHeight: 120,
      formatCards: examples['ExportFormats.ui'].options.map((o, i) => ({
        ...o,
        col: (i % 4) + 1,
        row: 1 + Math.floor(i / 4),
        labelRuns: runs(o.label),
        hintRuns: runs(o.hint),
      })),
    },
    WorkspaceActionBar: {
      cubeLabel: '+ Куб',
      cylinderLabel: '+ Цилиндр',
      sphereLabel: '+ Сфера',
      booleanLabel: 'Вычитание CSG',
    },
    ViewerToolbar: { projectionLabel: 'Перспектива' },
    ComputeInspector: { verificationNote: 'Проверка геометрии', computeButtonLabel: 'Рассчитать', canRunCompute: true },
    SourcePanel: { height: 260 },
    SolidDockBody: { showProperties: true },
    SweepOrientation: { modes: rows(['Авто', 'По нормали']), results: rows(['Тело', 'Поверхность']) },
  }
  Object.assign(
    state,
    panels[
      entry
        .split('/')
        .at(-1)
        .slice(0, -3)
        .replace(/^Native/, '')
    ],
  )
  if (entry === 'project/editor/SourceWorkspace.ui')
    Object.assign(state, {
      width: 900,
      height: 480,
      columns: [420, 4, '*'],
      panelWidth: 420,
      editorInnerWidth: 396,
      editorInnerHeight: 340,
      viewportWidth: 476,
      bottomReserve: 44,
    })
  if (entry === 'project/viewport/SolidWorkspace.ui')
    Object.assign(state, {
      workspaceWidth: 900,
      workspaceHeight: 480,
      workspaceTracks: ['*', 48],
      paneTracks: [300, 4, '*'],
      dockTracks: [48, '*'],
      hasDockRail: true,
      railWidth: 48,
    })
  if (entry === 'project/modeling/surfaces/RevolveSettings.ui')
    Object.assign(state, { angle: '90', segments: '32', offset: '0' })
  const file = entry.split('/').at(-1)
  return { ...state, ...examples[file], ...catalog[file]?.state }
}

// The Rust host links sibling components and constructs the toolbar SVGs in memory.
export function previewFiles(files, entry) {
  if (!entry.startsWith('project/')) return files
  const linked = { ...files }
  for (const name of Object.keys(files)) {
    if (name.startsWith('project/') && name.endsWith('.component.ui'))
      linked['components/' + name.split('/').at(-1).slice(0, -13) + '.ui'] = files[name]
    if (name.startsWith('project/icons/')) linked[name.slice(8)] = files[name]
  }
  const icon = (path, color) =>
    `<svg viewBox="0 0 24 24"><path d="${path}" fill="none" stroke="${color}" stroke-width="1.8"/></svg>`
  const rail = catalog['SolidDockRail.ui']?.state
  if (rail) {
    for (const tab of rail.tabs) linked[tab.source] = icon(tab.path, '#d8d4ce')
    linked[rail.toggleSource] = icon(rail.togglePath, '#d8d4ce')
  }
  linked['icons/chevron.svg'] ??= icon('m6 9 6 6 6-6', '#8c877f')
  for (const [, name, path] of files[entry].matchAll(
    /source:\s*"(icons\/[\w-]+\.svg)";\s*path:\s*"([Mm][\dA-Za-z., -]+)"/g,
  ))
    linked[name] ??= icon(path, name === 'icons/redo.svg' ? '#817d78' : '#edeae4')
  linked['components/LeftText.ui'] = linked['components/LeftText.ui']
    .replace('runs: [];', 'runs: "";')
    .replace('runs: props.runs;', 'text: props.runs;')
  const { icons, framing } = JSON.parse(files['project/viewport/solid-workbench.json'])
  for (const [key, path] of Object.entries({
    ...icons,
    fit: framing.fit.path,
    split: framing.split.path,
    close: 'M6 6l12 12M18 6 6 18',
    search: 'M16 16l5 5M18 10a8 8 0 1 1-16 0a8 8 0 0 1 16 0',
    smooth: 'M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0',
  })) {
    const prefix = ['move', 'rotate', 'scale'].includes(key) ? 'gizmo-' : ['orbit', 'grip'].includes(key) ? 'nav-' : ''
    linked['icons/' + prefix + key + '.svg'] ??= icon(path, '#d8d4ce')
  }
  for (const key of ['body', 'face', 'edge']) {
    const file = 'icons/pick-' + key + '.svg'
    linked[file] = linked[file].replace(/ (?:stroke-linejoin|fill-opacity)="[^"]+"/g, '')
  }
  // Web-only structural tags map to the corresponding Forma layout or text primitive.
  let source = files[entry]
    .replace(/\b(?:Footer|Span)\s*\{/g, 'Row {')
    .replace(/\b(?:Fieldset|SelectField)\s*\{/g, 'Column {')
    .replace(/\b(?:Strong|Small|Paragraph|SelectOption)\s*\{/g, 'CommandText {')
    .replace(/\b(?:Slot|Spacer|Divider|StatusDot)\s*\{/g, 'Frame {')
    .replace(/\bSvgIcon\s*\{/g, 'SketchIcon { source: "icons/pick-body.svg";')
    .replace(/gap: "(\d+)px";/g, 'gap: $1;')
  if (entry === 'project/export/ExportQuality.ui')
    source = source.replace('class: "quality-slider-box";', 'width: state.contentWidth;')
  if (entry === 'project/modeling/surfaces/ExtrusionTargets.ui')
    source = source.replace(/value: "";|value: option.value;/g, '')
  if (entry === 'project/modeling/surfaces/ExtrusionTargets.ui')
    source =
      source
        .replace(/Label \{([^{]*?)text: ([^;]+);/g, 'Column {$1 CommandText { text: $2; }')
        .replace('component ExtrusionTargets {', 'component ExtrusionTargets { Column {') + '\n}'
  if (entry === 'project/export/ExportSettings.ui')
    source = source.replace('disabled: state.pending;', 'width: state.contentWidth;')
  const webControls = [
    'Topbar',
    'ViewerToolbar',
    'SelectionModes',
    'DockRail',
    'EditorStats',
    'ExportSettings',
    'WorkspaceActionBar',
    'Statusbar',
    'ComputeInspector',
    'ExtrusionTargets',
  ]
  const viewName = entry.split('/').at(-1).slice(0, -3)
  if (webControls.includes(viewName)) {
    source = source
      .replace(/\b(?:IconButton|Button|PrimaryButton|SegmentButton)\s*\{/g, 'SolidButton {')
      .replace(/\b(?:Text|Label|Badge)\s*\{/g, 'CommandText {')
      .replace(/\btext: (state\.\w+) \|\| "[^"]*";/g, 'text: $1;')
      .replace(/\b(?:aria\w+|labelFor|tabindex|dataAttribute|role|id|unstyled):[^;]*;|keydown -> [^;]*;/g, '')
    if (viewName === 'Topbar') source = source.replace('  Row {', '  Row { width: 660; height: 48; Row {') + '\n}'
    if (viewName === 'SelectionModes')
      source = source.replace(/Row \{\s*class: "mode-(\w+)";\s*\}/g, 'text: state.$1Label;')
    if (viewName === 'DockRail') source = source.replace(/SketchIcon \{[^}]*\}/g, 'text: tab.label;')
  }
  source = source.replace(/keydown -> [^;]*;/g, '')
  source = source.replace(/(component \w+\s*\{\s*)Scroll\s*\{/, '$1Frame {')
  // Strip DOM attributes only on the root layout. Preserve source offsets for selection.
  linked[entry] = source.replace(
    /(\b(?:Row|Column|Frame|Stack|Grid)\s*\{)([^{}]*)/,
    (_, prefix, props) =>
      prefix +
      props.replace(/\b(?:tag|class|unstyled|role|ariaLabel|key|id):\s*(?:"[^"]*"|true|false|state\.\w+);/g, match =>
        ' '.repeat(match.length),
      ),
  )
  // WASM Frame has no fieldset disabled property. Apply it to the radio cards instead.
  if (entry === 'project/export/ExportFormats.ui')
    linked[entry] = linked[entry]
      .replace('disabled: state.pending;', 'width: 600; height: 156;')
      .replace('capture: true;', 'capture: true; disabled: state.pending;')
  if (entry.endsWith('.component.ui')) {
    const name = entry.split('/').at(-1).slice(0, -13)
    const props =
      {
        LeftText: 'runs: state.sampleRuns;',
        CommandText: 'text: "Команда";',
        SolidHint: 'text: "Выберите объект";',
        SolidButton: 'text: "Применить";',
        SurfaceBox: 'width: 160; height: 48;',
        PanelFill: 'width: 260; height: 56;',
        PickIcon: 'source: "icons/pick-body.svg";',
        SketchIcon: 'source: "icons/fit.svg";',
        ToolButton: 'source: "icons/grid.svg";',
        SolidCanvasLayer: 'width: 64; height: 64; source: "icons/pick-body.svg";',
      }[name] ?? ''
    const [width, height] = {
      PickIcon: [34, 34],
      ToolButton: [30, 34],
      SketchIcon: [32, 32],
      SolidHint: [240, 26],
      LeftText: [100, 18],
      CommandText: [300, 20],
      SolidButton: [100, 40],
      SurfaceBox: [160, 48],
      PanelFill: [260, 56],
      SolidCanvasLayer: [64, 64],
    }[name] ?? [320, 64]
    linked[entry] = `component Preview { Frame { width: ${width}; height: ${height}; ${name} { ${props} } } }`
  }
  return linked
}
