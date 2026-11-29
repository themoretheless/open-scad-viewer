import { SKADIS_VORONOI_BOX_DEFAULTS, type SkadisVoronoiBoxParams } from './schema'

export interface SkadisVoronoiPreset {
  id: string
  name: { ru: string; en: string }
  description: { ru: string; en: string }
  params: SkadisVoronoiBoxParams
}

export const SKADIS_VORONOI_PRESETS: readonly SkadisVoronoiPreset[] = [
  {
    id: 'skadis_dovetail_voronoi',
    name: {
      ru: 'SKÅDIS · паз + Вороной (120×75×80)',
      en: 'SKÅDIS · Dovetail + Voronoi (120×75×80)',
    },
    description: {
      ru: 'Классическая коробка с асимметричным пазом SKÅDIS и скруглённой органической сеткой Вороного, как в генераторе коробок.',
      en: 'Standard IKEA SKÅDIS box with bottom-insert dovetail channels and organic rounded box-style Voronoi lattice.',
    },
    params: { ...SKADIS_VORONOI_BOX_DEFAULTS },
  },
  {
    id: 'skadis_voronoi_liner',
    name: {
      ru: 'SKÅDIS · Вороной + сплошной вкладыш',
      en: 'SKÅDIS · Voronoi + solid inner liner',
    },
    description: {
      ru: 'Ажурный корпус Вороного со съёмной сплошной внутренней коробкой-вкладышем для мелкого крепежа.',
      en: 'Open Voronoi outer frame paired with a removable solid drop-in inner liner bin for small hardware.',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      inner_liner: true,
    },
  },
  {
    id: 'skadis_mod_s',
    name: {
      ru: 'Модуль S (1×) · малая + 1 корзинка',
      en: 'Module S (1×) · Small + 1 basket',
    },
    description: {
      ru: 'Малая внешняя корзина (85.6×75×80, проём 80 мм, 2 крючка SKÅDIS шаг 40 мм) с 1 корзинкой 79.4×68.8 мм (2 паза, взаимозаменяема с M и L).',
      en: 'Small outer bin (85.6×75×80 mm, 80 mm cavity, 2 SKÅDIS hooks @ 40 mm pitch) with 1 removable 79.4×68.8 mm basket (2 grooves, fits M & L).',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 85.6,
      skadis_spacing_steps: 1,
      inner_liner: true,
      liner_layout: '1',
    },
  },
  {
    id: 'skadis_mod_m_2s',
    name: {
      ru: 'Модуль M (2×) · средняя + 2 малые (S+S)',
      en: 'Module M (2×) · Medium + 2 small (S+S)',
    },
    description: {
      ru: 'Средняя внешняя корзина (165.6×75×80, проём 160 мм, 4 крючка шаг 40 мм) с 2 малыми корзинками по 79.4 мм (по 2 паза SKÅDIS).',
      en: 'Medium outer bin (165.6×75×80 mm, 160 mm cavity, 4 hooks @ 40 mm) with 2 interchangeable 79.4 mm small baskets (2 SKÅDIS grooves each).',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 165.6,
      skadis_spacing_steps: 1,
      inner_liner: true,
      liner_layout: '1+1',
    },
  },
  {
    id: 'skadis_mod_m_1m',
    name: {
      ru: 'Модуль M (2×) · средняя + 1 средняя (M)',
      en: 'Module M (2×) · Medium + 1 medium (M)',
    },
    description: {
      ru: 'Средняя внешняя корзина (165.6×75×80, 4 крючка шаг 40 мм) с 1 средней корзинкой 159.4 мм (4 паза SKÅDIS; подходит в длинную L с малой).',
      en: 'Medium outer bin (165.6×75×80 mm, 4 hooks @ 40 mm) with 1 medium 159.4 mm basket (4 SKÅDIS grooves; also pairs with 1 small in L).',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 165.6,
      skadis_spacing_steps: 1,
      inner_liner: true,
      liner_layout: '1',
    },
  },
  {
    id: 'skadis_mod_l_3s',
    name: {
      ru: 'Модуль L (3×) · длинная + 3 малые (S+S+S)',
      en: 'Module L (3×) · Long + 3 small (S+S+S)',
    },
    description: {
      ru: 'Длинная внешняя корзина (245.6×75×80, проём 240 мм, 6 крючков шаг 40 мм) с 3 малыми корзинками по 79.4 мм (по 2 паза).',
      en: 'Long outer bin (245.6×75×80 mm, 240 mm cavity, 6 SKÅDIS hooks @ 40 mm) with 3 small 79.4 mm baskets (2 grooves each).',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 245.6,
      skadis_spacing_steps: 1,
      inner_liner: true,
      liner_layout: '1+1+1',
    },
  },
  {
    id: 'skadis_mod_l_sm',
    name: {
      ru: 'Модуль L (3×) · длинная + малая и средняя (S+M)',
      en: 'Module L (3×) · Long + small & medium (S+M)',
    },
    description: {
      ru: 'Длинная внешняя корзина (245.6×75×80, 6 крючков шаг 40 мм) с 1 малой (79.4 мм, 2 паза) и 1 средней (159.4 мм, 4 паза) корзинками.',
      en: 'Long outer bin (245.6×75×80 mm, 6 hooks @ 40 mm) holding 1 small (79.4 mm, 2 grooves) + 1 medium (159.4 mm, 4 grooves) baskets.',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 245.6,
      skadis_spacing_steps: 1,
      inner_liner: true,
      liner_layout: '1+2',
    },
  },
  {
    id: 'skadis_mod_l_1l',
    name: {
      ru: 'Модуль L (3×) · длинная + 1 большая (L)',
      en: 'Module L (3×) · Long + 1 large (L)',
    },
    description: {
      ru: 'Длинная внешняя корзина (245.6×75×80, 6 крючков шаг 40 мм) с 1 большой сплошной корзинкой 239.4 мм (6 пазов SKÅDIS) во всю ширину.',
      en: 'Long outer bin (245.6×75×80 mm, 6 hooks @ 40 mm) holding 1 full-width 239.4 mm large basket (6 SKÅDIS grooves).',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 245.6,
      skadis_spacing_steps: 1,
      inner_liner: true,
      liner_layout: '1',
    },
  },
  {
    id: 'skadis_mod_m_stack',
    name: {
      ru: 'Модуль M (2×) · стек 2 яруса (M + 2×S)',
      en: 'Module M (2×) · 2-tier stack (M + 2×S)',
    },
    description: {
      ru: 'Средняя корзина (165.6×75×80) с двухъярусным стеком вкладышей: снизу средняя M (159.4 мм), сверху 2 малые S+S (по 79.4 мм) в посадочном пазу.',
      en: 'Medium outer bin (165.6×75×80 mm) with a 2-tier nested basket stack: 1 medium M tray on the bottom and 2 small S+S trays stacked on top.',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 165.6,
      skadis_spacing_steps: 1,
      inner_liner: true,
      liner_stackable: true,
      liner_tiers: 2,
      liner_layout: '1',
      liner_upper_layout: '1+1',
    },
  },
  {
    id: 'skadis_mod_l_stack',
    name: {
      ru: 'Модуль L (3×) · стек 2 яруса (L + S+M)',
      en: 'Module L (3×) · 2-tier stack (L + S+M)',
    },
    description: {
      ru: 'Длинная корзина (245.6×75×80) с двухъярусным стеком: снизу большая L (239.4 мм), сверху малая S + средняя M, взаимно совместимые по сетке 80 мм.',
      en: 'Long outer bin (245.6×75×80 mm) with a 2-tier nested stack: 1 full-width L tray below and S + M modular trays stacked above on the 80 mm grid.',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 245.6,
      skadis_spacing_steps: 1,
      inner_liner: true,
      liner_stackable: true,
      liner_tiers: 2,
      liner_layout: '1',
      liner_upper_layout: '1+2',
    },
  },
  {
    id: 'skadis_mixed_lattice',
    name: {
      ru: 'SKÅDIS · Вороной стены + соты дно',
      en: 'SKÅDIS · Voronoi walls + Honeycomb floor',
    },
    description: {
      ru: 'Комбинированное заполнение: органическая решётка Вороного на стенках и жёсткие шестиугольные соты на дне.',
      en: 'Mixed infill: organic Voronoi wall lattice paired with regular honeycomb hexagons on the floor.',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      lattice_mode: 'trabecular',
      floor_lattice_mode: 'honeycomb',
      floor_cell_size: 14,
      floor_rib: 2.2,
    },
  },
  {
    id: 'skadis_compact',
    name: {
      ru: 'SKÅDIS · узкая 72×50×55 (шаг 40)',
      en: 'SKÅDIS · Compact 72×50×55 (40 mm pitch)',
    },
    description: {
      ru: 'Компактный органайзер на два соседних отверстия SKÅDIS через 40 мм.',
      en: 'Compact bin spanning two adjacent 40 mm SKÅDIS slots.',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 72,
      depth: 50,
      height: 55,
      corner_radius: 4,
      skadis_spacing_steps: 1,
      skadis_top_offset: 12,
      cell_size: 13,
      floor_cell_size: 13,
    },
  },
  {
    id: 'skadis_wide',
    name: {
      ru: 'SKÅDIS · широкая 220×100×110 (3 крючка)',
      en: 'SKÅDIS · Wide 220×100×110 (3 hooks)',
    },
    description: {
      ru: 'Широкий лоток с тремя крючками через 80 мм, двумя перегородками и наклонным передом.',
      en: 'Wide tray with three 80 mm spaced hooks, two open Voronoi dividers and 10° tilted front.',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      width: 220,
      depth: 100,
      height: 110,
      front_angle: 10,
      dividers: 2,
      hook_count: 3,
      skadis_spacing_steps: 2,
      cell_size: 18,
      floor_cell_size: 18,
    },
  },
  {
    id: 'skadis_print_plate',
    name: {
      ru: 'SKÅDIS · стол для печати (корпус + крючки)',
      en: 'SKÅDIS · Full print plate (box + hooks)',
    },
    description: {
      ru: 'Раскладка на стол принтера: корпус дном вниз и крючки на плоском боку (z = 0).',
      en: 'Ready-to-slice bed layout: upright box plus flat-lying dovetail hooks on z = 0.',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      skadis_part: 3,
      print_optimized: true,
    },
  },
  {
    id: 'rail_voronoi',
    name: {
      ru: 'Универсальная рейка · Вороной + съёмные крючки',
      en: 'Universal Rail · Voronoi + dovetail hooks',
    },
    description: {
      ru: 'Коробка под произвольную рейку с точками Бесселя и раздельными крючками.',
      en: 'Generic rail bin with Bessel-spaced dovetail hooks and Voronoi lattice walls.',
    },
    params: {
      ...SKADIS_VORONOI_BOX_DEFAULTS,
      mount_system: 'rail_dovetail',
      corner_radius: 6,
      front_angle: 12,
    },
  },
]
