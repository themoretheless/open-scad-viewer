//! Hook layout calculation and localized human-readable summary for SKÅDIS & Voronoi boxes.

use super::js_num;
use super::skadis_schema::{
    SKADIS_BOARD_PITCH, SkadisLayoutInfo, SkadisVoronoiBoxParams, is_skadis_mount,
};

pub fn resolve_effective_hook_count(p: &SkadisVoronoiBoxParams) -> i64 {
    if p.mount_system == "none" {
        return 0;
    }
    if p.hook_count > 0 {
        return p.hook_count;
    }
    if p.mount_system == "skadis_dovetail" {
        let step = SKADIS_BOARD_PITCH * p.skadis_spacing_steps as f64;
        let margin = 16.0_f64.max(p.corner_radius + 9.0);
        return (((p.width - 2.0 * margin) / step).floor() as i64 + 1).clamp(2, 8);
    }
    if p.mount_system == "skadis_integral" {
        let step = SKADIS_BOARD_PITCH * p.skadis_spacing_steps as f64;
        let margin = 10.0_f64.max(p.corner_radius + 6.0);
        return (((p.width - 2.0 * margin) / step).floor() as i64 + 1).clamp(1, 8);
    }
    ((p.width / 90.0).round() as i64).clamp(2, 8)
}

pub fn compute_skadis_layout(p: &SkadisVoronoiBoxParams) -> SkadisLayoutInfo {
    let eff_count = resolve_effective_hook_count(p);
    let mut hook_step = 0.0;
    if is_skadis_mount(&p.mount_system) {
        hook_step = if eff_count > 1 {
            SKADIS_BOARD_PITCH * p.skadis_spacing_steps as f64
        } else {
            0.0
        };
    } else if p.mount_system != "none" {
        let span = p.width - 2.0 * p.corner_radius;
        let bessel_span = (p.width
            - 2.0 * (p.corner_radius + p.hook_width / 2.0).max(p.corner_radius + 0.2071 * span))
        .max(0.0);
        hook_step = if p.hook_spacing != 0.0 {
            p.hook_spacing
        } else if eff_count == 1 {
            0.0
        } else if p.dividers == eff_count && eff_count > 1 {
            (p.width - 2.0 * p.wall.max(p.corner_radius)) / (p.dividers + 1) as f64
        } else if bessel_span >= (eff_count - 1) as f64 * p.hook_width * 1.15 {
            bessel_span / (eff_count - 1) as f64
        } else {
            span / (eff_count + 1) as f64
        };
    }
    let hook_span = hook_step * (eff_count - 1).max(0) as f64;
    let first = (p.width - hook_span) / 2.0;
    let positions = if p.mount_system == "none" {
        Vec::new()
    } else {
        (0..eff_count)
            .map(|i| first + i as f64 * hook_step)
            .collect()
    };
    let min_width = match p.mount_system.as_str() {
        "skadis_dovetail" => hook_span + 2.0 * 16.0_f64.max(p.corner_radius + 9.0),
        "skadis_integral" => hook_span + 2.0 * 10.0_f64.max(p.corner_radius + 6.0),
        "none" => 4.0 * p.wall + 4.0,
        _ => (4.0 * p.wall + 4.0).max(hook_span + p.hook_width + 2.0 * p.corner_radius),
    };
    let rib_lines = ((p.rib + 1e-6) / p.line_width).floor() as i64;
    let walls_printable = (p.mount_system == "skadis_dovetail"
        && (p.skadis_part == 4 || p.skadis_part == 5))
        || p.print_optimized
        || p.lattice_mode == "solid";
    let mount_printable = p.mount_system == "none"
        || p.mount_system == "rail_dovetail"
        || (p.mount_system == "skadis_dovetail" && p.skadis_part > 0);
    SkadisLayoutInfo {
        hook_step,
        hook_span,
        positions,
        min_width,
        rib_lines,
        support_free: walls_printable && mount_printable,
    }
}

fn lattice_label<'a>(mode: &'a str, ru: bool) -> &'a str {
    if ru {
        match mode {
            "voronoi" => "Вороной (Rust)",
            "honeycomb" => "соты",
            "isogrid" => "изосетка",
            "triangles" => "треугольники",
            "grid" => "сетка",
            "trabecular" => "органическая (как в коробке)",
            "circles" => "отверстия",
            "solid" => "сплошное",
            _ => mode,
        }
    } else {
        match mode {
            "voronoi" => "Voronoi (Rust)",
            "honeycomb" => "honeycomb",
            "isogrid" => "isogrid",
            "triangles" => "triangles",
            "grid" => "grid",
            "trabecular" => "organic (box style)",
            "circles" => "circles",
            "solid" => "solid",
            _ => mode,
        }
    }
}

fn liner_grip_label<'a>(grip: &'a str, ru: bool) -> &'a str {
    if ru {
        match grip {
            "lip" => "бортик 45°",
            "tabs_up" => "ушки вверх",
            "tabs_in" => "ушки внутрь",
            "rim_notch" => "выемки в корпусе",
            "none" => "заподлицо",
            _ => grip,
        }
    } else {
        match grip {
            "lip" => "45° lip",
            "tabs_up" => "top tabs",
            "tabs_in" => "inward tabs",
            "rim_notch" => "rim cutouts",
            "none" => "flush",
            _ => grip,
        }
    }
}

fn format_liner_summary(p: &SkadisVoronoiBoxParams, ru: bool) -> String {
    let has_liner = p.inner_liner
        || (p.mount_system == "skadis_dovetail" && (p.skadis_part == 4 || p.skadis_part == 5));
    if !has_liner {
        return String::new();
    }
    let grip_label = liner_grip_label(&p.liner_grip, ru);
    let cav_w = (p.width - 2.0 * p.wall).max(0.0);
    let mod_unit = cav_w / 3.0 - 2.0 * p.liner_clearance;
    let mod_half = cav_w / 2.0 - 2.0 * p.liner_clearance;
    let mod_full = cav_w - 2.0 * p.liner_clearance;
    let mod_two = (cav_w * 2.0) / 3.0 - 2.0 * p.liner_clearance;
    let layout_desc_for = |lay: &str| -> String {
        match lay {
            "1+1+1" if ru => format!("3× малые по {mod_unit:.1} мм"),
            "1+1+1" => format!("3× small @ {mod_unit:.1} mm"),
            "1+1" if ru => format!("2× половины по {mod_half:.1} мм"),
            "1+1" => format!("2× halves @ {mod_half:.1} mm"),
            "1+2" if ru => format!("малая {mod_unit:.1} + средняя {mod_two:.1} мм"),
            "1+2" => format!("small {mod_unit:.1} + medium {mod_two:.1} mm"),
            "2+1" if ru => format!("средняя {mod_two:.1} + малая {mod_unit:.1} мм"),
            "2+1" => format!("medium {mod_two:.1} + small {mod_unit:.1} mm"),
            "1" if ru => format!("модульная {mod_full:.1} мм"),
            "1" => format!("modular {mod_full:.1} mm"),
            _ => String::new(),
        }
    };
    let base_desc = layout_desc_for(&p.liner_layout);
    let upper_desc = if p.liner_tiers > 1 && p.liner_upper_layout != "same" && p.dividers == 0 {
        layout_desc_for(&p.liner_upper_layout)
    } else {
        String::new()
    };
    let layout_desc = if !upper_desc.is_empty() && !base_desc.is_empty() {
        if ru {
            format!("низ: {base_desc} + верх: {upper_desc}")
        } else {
            format!("base: {base_desc} + top: {upper_desc}")
        }
    } else if !upper_desc.is_empty() {
        upper_desc
    } else {
        base_desc
    };
    let stack_tag = if p.liner_tiers > 1 {
        if ru {
            format!(", стек {} яр.", p.liner_tiers)
        } else {
            format!(", {}-tier stack", p.liner_tiers)
        }
    } else if p.liner_stackable {
        if ru { ", в стек".into() } else { ", stackable".into() }
    } else {
        String::new()
    };
    let lw = js_num(p.liner_wall);
    let lc = js_num(p.liner_clearance);
    if !layout_desc.is_empty() {
        if ru {
            format!(" · корзинки: {layout_desc} (стенка {lw} мм, зазор {lc} мм, {grip_label}{stack_tag})")
        } else {
            format!(" · baskets: {layout_desc} (wall {lw} mm, gap {lc} mm, {grip_label}{stack_tag})")
        }
    } else if ru {
        format!(" · вкладыш {lw} мм (зазор {lc} мм, {grip_label}{stack_tag})")
    } else {
        format!(" · liner {lw} mm ({lc} mm gap, {grip_label}{stack_tag})")
    }
}

pub fn summarize_skadis_box(p: &SkadisVoronoiBoxParams, locale: &str) -> String {
    let layout = compute_skadis_layout(p);
    let pos_list = layout
        .positions
        .iter()
        .map(|x| format!("{x:.1}"))
        .collect::<Vec<_>>()
        .join(", ");
    let ru = locale == "ru";
    let wall_name = lattice_label(&p.lattice_mode, ru);
    let floor_name = lattice_label(&p.floor_lattice_mode, ru);
    let fill_text = if ru {
        format!("стены: {wall_name} · дно: {floor_name}")
    } else {
        format!("walls: {wall_name} · floor: {floor_name}")
    };
    let liner_text = format_liner_summary(p, ru);
    let rib_s = js_num(p.rib);
    let lw_s = js_num(p.line_width);
    if is_skadis_mount(&p.mount_system) {
        let eff_count = layout.positions.len();
        let auto_suffix = if p.hook_count == 0 {
            if ru { " авто" } else { " auto" }
        } else {
            ""
        };
        let step_s = js_num(layout.hook_step);
        let grid_text = if eff_count > 1 {
            if ru {
                format!("SKÅDIS {eff_count} шт.{auto_suffix}, шаг {step_s} мм (отверстия 5×15 мм, X = {pos_list} мм)")
            } else {
                format!("SKÅDIS {eff_count}{auto_suffix} hooks, {step_s} mm grid (5×15 mm slots, X = {pos_list} мм)")
            }
        } else if ru {
            format!("SKÅDIS 1 крючок (X = {pos_list} мм)")
        } else {
            format!("SKÅDIS 1 hook (X = {pos_list} mm)")
        };
        let rib_text = if p.lattice_mode == "solid" {
            String::new()
        } else if ru {
            format!(" · перемычка {rib_s} мм (≈ {} линий × {lw_s} мм)", layout.rib_lines)
        } else {
            format!(" · rib {rib_s} mm (≈ {} lines × {lw_s} mm)", layout.rib_lines)
        };
        let print_text = if p.mount_system == "skadis_dovetail" {
            match p.skadis_part {
                4 if ru => "только сплошной вкладыш на столе (z = 0, фаска ≤45°)",
                4 => "solid inner liner only on print bed (z = 0, ≤45° bevel)",
                5 if ru => "стек вкладышей в сборе без корпуса; для печати переключите деталь на 4",
                5 => "assembled liner stack without outer box; switch part to 4 for printing",
                0 if ru => "режим сборки; для печати выберите деталь 1, 2, 3 или 4",
                0 => "assembly preview; switch part to 1, 2, 3 or 4 for printing",
                _ if ru => "без поддержек (короткий 5 мм мост горловины паза)",
                _ => "support-free (short ~5 mm throat bridge only)",
            }
        } else if ru {
            "проверьте поддержки под зацепами крючков"
        } else {
            "check slicer supports under integral hook lips"
        };
        return format!("{grid_text} · {fill_text}{rib_text}{liner_text} · {print_text}.");
    }
    if ru {
        let pf = if layout.support_free {
            "ориентация под печать без поддержек"
        } else {
            "проверьте поддержки в слайсере"
        };
        format!(
            "Универсальная рейка · {fill_text} · перемычка {rib_s} мм (≈ {} линий){liner_text} · {pf}.",
            layout.rib_lines
        )
    } else {
        let pf = if layout.support_free {
            "support-free print orientation"
        } else {
            "check supports in slicer"
        };
        format!(
            "Generic rail · {fill_text} · rib {rib_s} mm (≈ {} lines){liner_text} · {pf}.",
            layout.rib_lines
        )
    }
}
