import { isSkadisMount, SKADIS_CONSTANTS, type SkadisLayoutInfo, type SkadisVoronoiBoxParams } from './schema'

export function resolveEffectiveHookCount(p: SkadisVoronoiBoxParams): number {
  if (p.mount_system === 'none') return 0
  if (p.hook_count > 0) return p.hook_count
  if (p.mount_system === 'skadis_dovetail') {
    const step = SKADIS_CONSTANTS.boardPitch * p.skadis_spacing_steps
    const margin = Math.max(16, p.corner_radius + 9)
    return Math.max(2, Math.min(8, Math.floor((p.width - 2 * margin) / step) + 1))
  }
  if (p.mount_system === 'skadis_integral') {
    const step = SKADIS_CONSTANTS.boardPitch * p.skadis_spacing_steps
    const margin = Math.max(10, p.corner_radius + 6)
    return Math.max(1, Math.min(8, Math.floor((p.width - 2 * margin) / step) + 1))
  }
  return Math.max(2, Math.min(8, Math.round(p.width / 90)))
}

export function computeSkadisLayout(p: SkadisVoronoiBoxParams): SkadisLayoutInfo {
  const effCount = resolveEffectiveHookCount(p)
  let hookStep = 0
  if (isSkadisMount(p.mount_system)) {
    hookStep = effCount > 1 ? SKADIS_CONSTANTS.boardPitch * p.skadis_spacing_steps : 0
  } else if (p.mount_system !== 'none') {
    const span = p.width - 2 * p.corner_radius
    const besselSpan = Math.max(
      0,
      p.width - 2 * Math.max(p.corner_radius + p.hook_width / 2, p.corner_radius + 0.2071 * span),
    )
    hookStep =
      p.hook_spacing ||
      (effCount === 1
        ? 0
        : p.dividers === effCount && effCount > 1
          ? (p.width - 2 * Math.max(p.wall, p.corner_radius)) / (p.dividers + 1)
          : besselSpan >= (effCount - 1) * p.hook_width * 1.15
            ? besselSpan / (effCount - 1)
            : span / (effCount + 1))
  }
  const hookSpan = hookStep * Math.max(0, effCount - 1)
  const first = (p.width - hookSpan) / 2
  const positions = p.mount_system === 'none' ? [] : Array.from({ length: effCount }, (_, i) => first + i * hookStep)
  const minWidth =
    p.mount_system === 'skadis_dovetail'
      ? hookSpan + 2 * Math.max(16, p.corner_radius + 9)
      : p.mount_system === 'skadis_integral'
        ? hookSpan + 2 * Math.max(10, p.corner_radius + 6)
        : p.mount_system === 'none'
          ? 4 * p.wall + 4
          : Math.max(4 * p.wall + 4, hookSpan + p.hook_width + 2 * p.corner_radius)
  const ribLines = Math.floor((p.rib + 1e-6) / p.line_width)
  const wallsPrintable =
    (p.mount_system === 'skadis_dovetail' && (p.skadis_part === 4 || p.skadis_part === 5)) ||
    p.print_optimized ||
    p.lattice_mode === 'solid'
  const mountPrintable =
    p.mount_system === 'none' ||
    p.mount_system === 'rail_dovetail' ||
    (p.mount_system === 'skadis_dovetail' && p.skadis_part > 0)
  return { hookStep, hookSpan, positions, minWidth, ribLines, supportFree: wallsPrintable && mountPrintable }
}

const LATTICE_LABELS: Record<'ru' | 'en', Record<string, string>> = {
  ru: {
    voronoi: 'Вороной (Rust)',
    honeycomb: 'соты',
    isogrid: 'изосетка',
    triangles: 'треугольники',
    grid: 'сетка',
    trabecular: 'органическая (как в коробке)',
    circles: 'отверстия',
    solid: 'сплошное',
  },
  en: {
    voronoi: 'Voronoi (Rust)',
    honeycomb: 'honeycomb',
    isogrid: 'isogrid',
    triangles: 'triangles',
    grid: 'grid',
    trabecular: 'organic (box style)',
    circles: 'circles',
    solid: 'solid',
  },
}

const RUST_PATTERNS = new Set(['voronoi', 'honeycomb', 'isogrid', 'triangles', 'grid'])

const LINER_GRIP_LABELS: Record<'ru' | 'en', Record<string, string>> = {
  ru: {
    lip: 'бортик 45°',
    tabs_up: 'ушки вверх',
    tabs_in: 'ушки внутрь',
    rim_notch: 'выемки в корпусе',
    none: 'заподлицо',
  },
  en: {
    lip: '45° lip',
    tabs_up: 'top tabs',
    tabs_in: 'inward tabs',
    rim_notch: 'rim cutouts',
    none: 'flush',
  },
}

export function summarizeSkadisBox(p: SkadisVoronoiBoxParams, locale: 'ru' | 'en'): string {
  const layout = computeSkadisLayout(p)
  const posList = layout.positions.map(x => x.toFixed(1)).join(', ')
  const ru = locale === 'ru'
  const wallName = LATTICE_LABELS[locale][p.lattice_mode] ?? p.lattice_mode
  const floorName = LATTICE_LABELS[locale][p.floor_lattice_mode] ?? p.floor_lattice_mode
  const fillText = ru ? `стены: ${wallName} · дно: ${floorName}` : `walls: ${wallName} · floor: ${floorName}`
  const hasLiner =
    p.inner_liner || (p.mount_system === 'skadis_dovetail' && (p.skadis_part === 4 || p.skadis_part === 5))
  const gripLabel = LINER_GRIP_LABELS[locale][p.liner_grip] ?? p.liner_grip
  const cavW = Math.max(0, p.width - 2 * p.wall)
  const modUnit = cavW / 3 - 2 * p.liner_clearance
  const modHalf = cavW / 2 - 2 * p.liner_clearance
  const modFull = cavW - 2 * p.liner_clearance
  const modTwo = (cavW * 2) / 3 - 2 * p.liner_clearance
  const layoutDescFor = (lay: string) =>
    lay === '1+1+1'
      ? ru
        ? `3× малые по ${modUnit.toFixed(1)} мм`
        : `3× small @ ${modUnit.toFixed(1)} mm`
      : lay === '1+1'
        ? ru
          ? `2× половины по ${modHalf.toFixed(1)} мм`
          : `2× halves @ ${modHalf.toFixed(1)} mm`
        : lay === '1+2'
          ? ru
            ? `малая ${modUnit.toFixed(1)} + средняя ${modTwo.toFixed(1)} мм`
            : `small ${modUnit.toFixed(1)} + medium ${modTwo.toFixed(1)} mm`
          : lay === '2+1'
            ? ru
              ? `средняя ${modTwo.toFixed(1)} + малая ${modUnit.toFixed(1)} мм`
              : `medium ${modTwo.toFixed(1)} + small ${modUnit.toFixed(1)} mm`
            : lay === '1'
              ? ru
                ? `модульная ${modFull.toFixed(1)} мм`
                : `modular ${modFull.toFixed(1)} mm`
              : ''
  const baseLayoutDesc = layoutDescFor(p.liner_layout)
  const upperLayoutDesc =
    p.liner_tiers > 1 && p.liner_upper_layout !== 'same' && p.dividers === 0 ? layoutDescFor(p.liner_upper_layout) : ''
  const layoutDesc =
    upperLayoutDesc && baseLayoutDesc
      ? ru
        ? `низ: ${baseLayoutDesc} + верх: ${upperLayoutDesc}`
        : `base: ${baseLayoutDesc} + top: ${upperLayoutDesc}`
      : upperLayoutDesc || baseLayoutDesc
  const stackTag =
    p.liner_tiers > 1
      ? ru
        ? `, стек ${p.liner_tiers} яр.`
        : `, ${p.liner_tiers}-tier stack`
      : p.liner_stackable
        ? ru
          ? ', в стек'
          : ', stackable'
        : ''
  const linerText = hasLiner
    ? layoutDesc
      ? ru
        ? ` · корзинки: ${layoutDesc} (стенка ${p.liner_wall} мм, зазор ${p.liner_clearance} мм, ${gripLabel}${stackTag})`
        : ` · baskets: ${layoutDesc} (wall ${p.liner_wall} mm, gap ${p.liner_clearance} mm, ${gripLabel}${stackTag})`
      : ru
        ? ` · вкладыш ${p.liner_wall} мм (зазор ${p.liner_clearance} мм, ${gripLabel}${stackTag})`
        : ` · liner ${p.liner_wall} mm (${p.liner_clearance} mm gap, ${gripLabel}${stackTag})`
    : ''
  if (isSkadisMount(p.mount_system)) {
    const effCount = layout.positions.length
    const autoSuffix = p.hook_count === 0 ? (ru ? ' авто' : ' auto') : ''
    const gridText =
      effCount > 1
        ? ru
          ? `SKÅDIS ${effCount} шт.${autoSuffix}, шаг ${layout.hookStep} мм (отверстия 5×15 мм, X = ${posList} мм)`
          : `SKÅDIS ${effCount}${autoSuffix} hooks, ${layout.hookStep} mm grid (5×15 mm slots, X = ${posList} мм)`
        : ru
          ? `SKÅDIS 1 крючок (X = ${posList} мм)`
          : `SKÅDIS 1 hook (X = ${posList} mm)`
    const ribText =
      p.lattice_mode === 'solid'
        ? ''
        : ru
          ? `перемычка ${p.rib} мм (≈ ${layout.ribLines} линий × ${p.line_width} мм)`
          : `rib ${p.rib} mm (≈ ${layout.ribLines} lines × ${p.line_width} mm)`
    const printText =
      p.mount_system === 'skadis_dovetail'
        ? p.skadis_part === 4
          ? ru
            ? 'только сплошной вкладыш на столе (z = 0, фаска ≤45°)'
            : 'solid inner liner only on print bed (z = 0, ≤45° bevel)'
          : p.skadis_part === 5
            ? ru
              ? 'стек вкладышей в сборе без корпуса; для печати переключите деталь на 4'
              : 'assembled liner stack without outer box; switch part to 4 for printing'
            : p.skadis_part === 0
              ? ru
                ? 'режим сборки; для печати выберите деталь 1, 2, 3 или 4'
                : 'assembly preview; switch part to 1, 2, 3 or 4 for printing'
              : ru
                ? 'без поддержек (короткий 5 мм мост горловины паза)'
                : 'support-free (short ~5 mm throat bridge only)'
        : ru
          ? 'проверьте поддержки под зацепами крючков'
          : 'check slicer supports under integral hook lips'
    return `${gridText} · ${fillText}${ribText ? ` · ${ribText}` : ''}${linerText} · ${printText}.`
  }
  return ru
    ? `Универсальная рейка · ${fillText} · перемычка ${p.rib} мм (≈ ${layout.ribLines} линий)${linerText} · ${layout.supportFree ? 'ориентация под печать без поддержек' : 'проверьте поддержки в слайсере'}.`
    : `Generic rail · ${fillText} · rib ${p.rib} mm (≈ ${layout.ribLines} lines)${linerText} · ${layout.supportFree ? 'support-free print orientation' : 'check supports in slicer'}.`
}
