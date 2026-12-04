//! Canonical 15 presets for the SKÅDIS & Voronoi organizer box generator
//! (including solid drop-in inner liners, modular S/M/L baskets, and 2-tier stacks).

use super::skadis_schema::SkadisVoronoiBoxParams;
use value_codec::{Value, json};

#[derive(Clone, Debug)]
pub struct SkadisVoronoiPreset {
    pub id: &'static str,
    pub name_ru: &'static str,
    pub name_en: &'static str,
    pub desc_ru: &'static str,
    pub desc_en: &'static str,
    pub params: SkadisVoronoiBoxParams,
}

fn modular_liner_presets(base: &SkadisVoronoiBoxParams) -> Vec<SkadisVoronoiPreset> {
    vec![
        SkadisVoronoiPreset {
            id: "skadis_mod_s",
            name_ru: "Модуль S (1×) · малая + 1 корзинка",
            name_en: "Module S (1×) · Small + 1 basket",
            desc_ru: "Малая внешняя корзина (85.6×75×80, проём 80 мм, 2 крючка SKÅDIS шаг 40 мм) с 1 корзинкой 79.4×68.8 мм (2 паза, взаимозаменяема с M и L).",
            desc_en: "Small outer bin (85.6×75×80 mm, 80 mm cavity, 2 SKÅDIS hooks @ 40 mm pitch) with 1 removable 79.4×68.8 mm basket (2 grooves, fits M & L).",
            params: SkadisVoronoiBoxParams { width: 85.6, skadis_spacing_steps: 1, inner_liner: true, liner_layout: "1".into(), ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_mod_m_2s",
            name_ru: "Модуль M (2×) · средняя + 2 малые (S+S)",
            name_en: "Module M (2×) · Medium + 2 small (S+S)",
            desc_ru: "Средняя внешняя корзина (165.6×75×80, проём 160 мм, 4 крючка шаг 40 мм) с 2 малыми корзинками по 79.4 мм (по 2 паза SKÅDIS).",
            desc_en: "Medium outer bin (165.6×75×80 mm, 160 mm cavity, 4 hooks @ 40 mm) with 2 interchangeable 79.4 mm small baskets (2 SKÅDIS grooves each).",
            params: SkadisVoronoiBoxParams { width: 165.6, skadis_spacing_steps: 1, inner_liner: true, liner_layout: "1+1".into(), ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_mod_m_1m",
            name_ru: "Модуль M (2×) · средняя + 1 средняя (M)",
            name_en: "Module M (2×) · Medium + 1 medium (M)",
            desc_ru: "Средняя внешняя корзина (165.6×75×80, 4 крючка шаг 40 мм) с 1 средней корзинкой 159.4 мм (4 паза SKÅDIS; подходит в длинную L с малой).",
            desc_en: "Medium outer bin (165.6×75×80 mm, 4 hooks @ 40 mm) with 1 medium 159.4 mm basket (4 SKÅDIS grooves; also pairs with 1 small in L).",
            params: SkadisVoronoiBoxParams { width: 165.6, skadis_spacing_steps: 1, inner_liner: true, liner_layout: "1".into(), ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_mod_l_3s",
            name_ru: "Модуль L (3×) · длинная + 3 малые (S+S+S)",
            name_en: "Module L (3×) · Long + 3 small (S+S+S)",
            desc_ru: "Длинная внешняя корзина (245.6×75×80, проём 240 мм, 6 крючков шаг 40 мм) с 3 малыми корзинками по 79.4 мм (по 2 паза).",
            desc_en: "Long outer bin (245.6×75×80 mm, 240 mm cavity, 6 SKÅDIS hooks @ 40 mm) with 3 small 79.4 mm baskets (2 grooves each).",
            params: SkadisVoronoiBoxParams { width: 245.6, skadis_spacing_steps: 1, inner_liner: true, liner_layout: "1+1+1".into(), ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_mod_l_sm",
            name_ru: "Модуль L (3×) · длинная + малая и средняя (S+M)",
            name_en: "Module L (3×) · Long + small & medium (S+M)",
            desc_ru: "Длинная внешняя корзина (245.6×75×80, 6 крючков шаг 40 мм) с 1 малой (79.4 мм, 2 паза) и 1 средней (159.4 мм, 4 паза) корзинками.",
            desc_en: "Long outer bin (245.6×75×80 mm, 6 hooks @ 40 mm) holding 1 small (79.4 mm, 2 grooves) + 1 medium (159.4 mm, 4 grooves) baskets.",
            params: SkadisVoronoiBoxParams { width: 245.6, skadis_spacing_steps: 1, inner_liner: true, liner_layout: "1+2".into(), ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_mod_l_1l",
            name_ru: "Модуль L (3×) · длинная + 1 большая (L)",
            name_en: "Module L (3×) · Long + 1 large (L)",
            desc_ru: "Длинная внешняя корзина (245.6×75×80, 6 крючков шаг 40 мм) с 1 большой сплошной корзинкой 239.4 мм (6 пазов SKÅDIS) во всю ширину.",
            desc_en: "Long outer bin (245.6×75×80 mm, 6 hooks @ 40 mm) holding 1 full-width 239.4 mm large basket (6 SKÅDIS grooves).",
            params: SkadisVoronoiBoxParams { width: 245.6, skadis_spacing_steps: 1, inner_liner: true, liner_layout: "1".into(), ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_mod_m_stack",
            name_ru: "Модуль M (2×) · стек 2 яруса (M + 2×S)",
            name_en: "Module M (2×) · 2-tier stack (M + 2×S)",
            desc_ru: "Средняя корзина (165.6×75×80) с двухъярусным стеком вкладышей: снизу средняя M (159.4 мм), сверху 2 малые S+S (по 79.4 мм) в посадочном пазу.",
            desc_en: "Medium outer bin (165.6×75×80 mm) with a 2-tier nested basket stack: 1 medium M tray on the bottom and 2 small S+S trays stacked on top.",
            params: SkadisVoronoiBoxParams { width: 165.6, skadis_spacing_steps: 1, inner_liner: true, liner_stackable: true, liner_tiers: 2, liner_layout: "1".into(), liner_upper_layout: "1+1".into(), ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_mod_l_stack",
            name_ru: "Модуль L (3×) · стек 2 яруса (L + S+M)",
            name_en: "Module L (3×) · 2-tier stack (L + S+M)",
            desc_ru: "Длинная корзина (245.6×75×80) с двухъярусным стеком: снизу большая L (239.4 мм), сверху малая S + средняя M, взаимно совместимые по сетке 80 мм.",
            desc_en: "Long outer bin (245.6×75×80 mm) with a 2-tier nested stack: 1 full-width L tray below and S + M modular trays stacked above on the 80 mm grid.",
            params: SkadisVoronoiBoxParams { width: 245.6, skadis_spacing_steps: 1, inner_liner: true, liner_stackable: true, liner_tiers: 2, liner_layout: "1".into(), liner_upper_layout: "1+2".into(), ..base.clone() },
        },
    ]
}

pub fn skadis_voronoi_presets() -> Vec<SkadisVoronoiPreset> {
    let base = SkadisVoronoiBoxParams::default();
    let mut out = vec![
        SkadisVoronoiPreset {
            id: "skadis_dovetail_voronoi",
            name_ru: "SKÅDIS · паз + Вороной (120×75×80)",
            name_en: "SKÅDIS · Dovetail + Voronoi (120×75×80)",
            desc_ru: "Классическая коробка с асимметричным пазом SKÅDIS и скруглённой органической сеткой Вороного, как в генераторе коробок.",
            desc_en: "Standard IKEA SKÅDIS box with bottom-insert dovetail channels and organic rounded box-style Voronoi lattice.",
            params: base.clone(),
        },
        SkadisVoronoiPreset {
            id: "skadis_voronoi_liner",
            name_ru: "SKÅDIS · Вороной + сплошной вкладыш",
            name_en: "SKÅDIS · Voronoi + solid inner liner",
            desc_ru: "Ажурный корпус Вороного со съёмной сплошной внутренней коробкой-вкладышем для мелкого крепежа.",
            desc_en: "Open Voronoi outer frame paired with a removable solid drop-in inner liner bin for small hardware.",
            params: SkadisVoronoiBoxParams { inner_liner: true, ..base.clone() },
        },
    ];
    out.extend(modular_liner_presets(&base));
    out.extend([
        SkadisVoronoiPreset {
            id: "skadis_mixed_lattice",
            name_ru: "SKÅDIS · Вороной стены + соты дно",
            name_en: "SKÅDIS · Voronoi walls + Honeycomb floor",
            desc_ru: "Комбинированное заполнение: органическая решётка Вороного на стенках и жёсткие шестиугольные соты на дне.",
            desc_en: "Mixed infill: organic Voronoi wall lattice paired with regular honeycomb hexagons on the floor.",
            params: SkadisVoronoiBoxParams { lattice_mode: "trabecular".into(), floor_lattice_mode: "honeycomb".into(), floor_cell_size: 14.0, floor_rib: 2.2, ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_compact",
            name_ru: "SKÅDIS · узкая 72×50×55 (шаг 40)",
            name_en: "SKÅDIS · Compact 72×50×55 (40 mm pitch)",
            desc_ru: "Компактный органайзер на два соседних отверстия SKÅDIS через 40 мм.",
            desc_en: "Compact bin spanning two adjacent 40 mm SKÅDIS slots.",
            params: SkadisVoronoiBoxParams { width: 72.0, depth: 50.0, height: 55.0, corner_radius: 4.0, skadis_spacing_steps: 1, skadis_top_offset: 12.0, cell_size: 13.0, floor_cell_size: 13.0, ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_wide",
            name_ru: "SKÅDIS · широкая 220×100×110 (3 крючка)",
            name_en: "SKÅDIS · Wide 220×100×110 (3 hooks)",
            desc_ru: "Широкий лоток с тремя крючками через 80 мм, двумя перегородками и наклонным передом.",
            desc_en: "Wide tray with three 80 mm spaced hooks, two open Voronoi dividers and 10° tilted front.",
            params: SkadisVoronoiBoxParams { width: 220.0, depth: 100.0, height: 110.0, front_angle: 10.0, dividers: 2, hook_count: 3, skadis_spacing_steps: 2, cell_size: 18.0, floor_cell_size: 18.0, ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "skadis_print_plate",
            name_ru: "SKÅDIS · стол для печати (корпус + крючки)",
            name_en: "SKÅDIS · Full print plate (box + hooks)",
            desc_ru: "Раскладка на стол принтера: корпус дном вниз и крючки на плоском боку (z = 0).",
            desc_en: "Ready-to-slice bed layout: upright box plus flat-lying dovetail hooks on z = 0.",
            params: SkadisVoronoiBoxParams { skadis_part: 3, print_optimized: true, ..base.clone() },
        },
        SkadisVoronoiPreset {
            id: "rail_voronoi",
            name_ru: "Универсальная рейка · Вороной + съёмные крючки",
            name_en: "Universal Rail · Voronoi + dovetail hooks",
            desc_ru: "Коробка под произвольную рейку с точками Бесселя и раздельными крючками.",
            desc_en: "Generic rail bin with Bessel-spaced dovetail hooks and Voronoi lattice walls.",
            params: SkadisVoronoiBoxParams { mount_system: "rail_dovetail".into(), corner_radius: 6.0, front_angle: 12.0, ..base },
        },
    ]);
    out
}

pub fn skadis_voronoi_presets_json() -> Value {
    Value::Array(
        skadis_voronoi_presets()
            .into_iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": { "ru": p.name_ru, "en": p.name_en },
                    "description": { "ru": p.desc_ru, "en": p.desc_en },
                    "params": p.params.to_value(),
                })
            })
            .collect(),
    )
}
