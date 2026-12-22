//! Customizer header and derived geometric expressions for the SKÅDIS & Voronoi box.

use super::js_num;
use super::skadis_mount_scad::emit_mount_variables;
use super::skadis_schema::SkadisVoronoiBoxParams;

fn emit_mount_derived_expressions(mount_system: &str) -> &'static [&'static str] {
    match mount_system {
        "skadis_dovetail" => &[
            "board_pitch = 40 * 1;",
            "hook_width_skadis = 4.4 * 1;",
            "skadis_step_raw = board_pitch * skadis_spacing_steps;",
            "skadis_side_margin = max(16, corner_radius + 9);",
            "max_fit_hooks = max(2, min(8, floor((width - 2*skadis_side_margin) / skadis_step_raw) + 1));",
            "eff_hook_count = hook_count > 0 ? min(8, max(2, hook_count)) : max_fit_hooks;",
            "hook_spacing_skadis = eff_hook_count > 1 ? skadis_step_raw : 0;",
            "hook_span_skadis = max(0, eff_hook_count - 1) * hook_spacing_skadis;",
            "hook_first_x = (width - hook_span_skadis) / 2;",
            "strip_step = hook_spacing_skadis;",
            "strip_pad_l = 5 * 1;",
            "strip_pad_r = 9 * 1;",
            "strips_merged = (eff_hook_count <= 1 || strip_step <= strip_pad_l + strip_pad_r + 2) ? 1 : 0;",
            "raw_first_s0 = max(cx, hook_first_x - strip_pad_l);",
            "first_s0 = (raw_first_s0 - cx <= 2) ? cx : raw_first_s0;",
            "hook_last_x = hook_first_x + max(0, eff_hook_count - 1) * strip_step;",
            "raw_last_s1 = min(width - cx, hook_last_x + strip_pad_r);",
            "last_s1 = ((width - cx) - raw_last_s1 <= 2) ? (width - cx) : raw_last_s1;",
            "first_s1 = strips_merged > 0 ? last_s1 : min(width - cx, hook_first_x + strip_pad_r);",
            "s_origin_x = eff_hook_count > 0 ? (first_s0 + first_s1) / 2 : cx;",
            "s_shift = max(0, min(span_x, s_origin_x - cx));",
        ],
        "skadis_integral" => &[
            "board_pitch = 40 * 1;",
            "skadis_step_raw = board_pitch * skadis_spacing_steps;",
            "skadis_side_margin = max(10, corner_radius + 6);",
            "max_fit_hooks = max(1, min(8, floor((width - 2*skadis_side_margin) / skadis_step_raw) + 1));",
            "eff_hook_count = hook_count > 0 ? min(8, max(2, hook_count)) : max_fit_hooks;",
            "hook_spacing_skadis = eff_hook_count > 1 ? skadis_step_raw : 0;",
            "hook_span_skadis = max(0, eff_hook_count - 1) * hook_spacing_skadis;",
            "hook_first_x = (width - hook_span_skadis) / 2;",
            "s_shift = 0 * 1;",
        ],
        "rail_dovetail" => &[
            "eff_hook_count = hook_count > 0 ? min(8, hook_count) : max(2, min(8, floor(width / 90 + 0.5)));",
            "hook_span_avail = width - 2*corner_radius;",
            "hook_bessel_span = max(0, width - 2*max(corner_radius + hook_width/2, corner_radius + 0.2071*hook_span_avail));",
            "eff_hook_step = hook_spacing > 0 ? hook_spacing : (eff_hook_count <= 1 ? 0 : (dividers == eff_hook_count ? divider_step : (hook_bessel_span >= (eff_hook_count - 1)*hook_width*1.15 ? hook_bessel_span/(eff_hook_count - 1) : hook_span_avail/(eff_hook_count + 1))));",
            "hook_span_rail = max(0, eff_hook_count - 1) * eff_hook_step;",
            "hook_first_x = (width - hook_span_rail) / 2;",
            "strip_step = eff_hook_step;",
            "strip_pad_l = hook_width/2 + hook_tolerance + max(2, wall);",
            "strip_pad_r = strip_pad_l;",
            "strips_merged = (eff_hook_count <= 1 || strip_step <= strip_pad_l + strip_pad_r + 2) ? 1 : 0;",
            "raw_first_s0 = max(cx, hook_first_x - strip_pad_l);",
            "first_s0 = (raw_first_s0 - cx <= 2) ? cx : raw_first_s0;",
            "hook_last_x = hook_first_x + max(0, eff_hook_count - 1) * strip_step;",
            "raw_last_s1 = min(width - cx, hook_last_x + strip_pad_r);",
            "last_s1 = ((width - cx) - raw_last_s1 <= 2) ? (width - cx) : raw_last_s1;",
            "first_s1 = strips_merged > 0 ? last_s1 : min(width - cx, hook_first_x + strip_pad_r);",
            "s_origin_x = eff_hook_count > 0 ? (first_s0 + first_s1) / 2 : cx;",
            "s_shift = max(0, min(span_x, s_origin_x - cx));",
        ],
        "rail_monolithic" | "rail_t_slot" => &[
            "eff_hook_count = hook_count > 0 ? min(8, hook_count) : max(2, min(8, floor(width / 90 + 0.5)));",
            "hook_span_avail = width - 2*corner_radius;",
            "hook_bessel_span = max(0, width - 2*max(corner_radius + hook_width/2, corner_radius + 0.2071*hook_span_avail));",
            "eff_hook_step = hook_spacing > 0 ? hook_spacing : (eff_hook_count <= 1 ? 0 : (dividers == eff_hook_count ? divider_step : (hook_bessel_span >= (eff_hook_count - 1)*hook_width*1.15 ? hook_bessel_span/(eff_hook_count - 1) : hook_span_avail/(eff_hook_count + 1))));",
            "hook_span_rail = max(0, eff_hook_count - 1) * eff_hook_step;",
            "hook_first_x = (width - hook_span_rail) / 2;",
            "s_shift = 0 * 1;",
        ],
        _ => &["eff_hook_count = 0 * 1;", "s_shift = 0 * 1;"],
    }
}

pub fn emit_box_header(p: &SkadisVoronoiBoxParams, locale: &str) -> String {
    let ru = locale == "ru";
    let mut lines = Vec::with_capacity(64);
    lines.push(if ru {
        "// Генератор коробки SKÅDIS и решётки Вороного. Все размеры в мм.".into()
    } else {
        "// SKÅDIS & Voronoi Box Generator. Dimensions in mm.".into()
    });
    lines.push(if ru {
        "// Единый движок Вороного и трабекулярной сетки (viewer_voronoi).".into()
    } else {
        "// Powered by unified Voronoi / trabecular lattice (viewer_voronoi).".into()
    });
    if p.bend_radius > 0.0 {
        lines.push(if ru {
            "// viewer_bend — расширение просмотрщика для цилиндрического изгиба сетки.".into()
        } else {
            "// viewer_bend is a viewer mesh extension.".into()
        });
    }
    let c = |r: &'static str, e: &'static str| -> &'static str { if ru { r } else { e } };
    lines.push(format!("$fn = 48; // {}", c("Число граней на дугах и скруглениях", "Curve tessellation segments for arcs and fillets")));
    lines.push("/* [Box dimensions] */".into());
    lines.push(format!("width = {}; // [50:0.2:300] {}", js_num(p.width), c("Ширина коробки снаружи (X), мм", "Outer box width (X), mm")));
    lines.push(format!("depth = {}; // [30:1:200] {}", js_num(p.depth), c("Глубина коробки снаружи (Y), мм", "Outer box depth (Y), mm")));
    lines.push(format!("height = {}; // [40:1:250] {}", js_num(p.height), c("Высота коробки снаружи (Z), мм", "Outer box height (Z), mm")));
    lines.push(format!("wall = {}; // [1.2:0.2:6] {}", js_num(p.wall), c("Толщина всех вертикальных стенок, мм", "Wall thickness (all sides), mm")));
    lines.push(format!("floor = {}; // [1.2:0.2:8] {}", js_num(p.floor), c("Толщина дна, мм", "Floor thickness, mm")));
    lines.push(format!("corner_radius = {}; // [0:0.5:20] {}", js_num(p.corner_radius), c("Наружный радиус скругления углов, мм (0 — прямые углы)", "Outer vertical corner radius, mm (0 = sharp corners)")));
    lines.push(format!("front_angle = {}; // [-45:1:45] {}", js_num(p.front_angle), c("Наклон передней стенки наружу, °", "Front wall outward tilt, °")));
    lines.push(format!("dividers = {}; // [0:1:8] {}", p.dividers, c("Количество внутренних перегородок", "Number of internal dividers")));
    lines.push(format!("bottom_fillet = {}; // {}", p.bottom_fillet, c("Скругление стыка со дном: внутренняя галтель стенок и углов", "Bottom inner fillet: concave gusset along floor-to-wall and corner seams")));
    lines.push(format!("edge_frame = {}; // {}", p.edge_frame, c("Каркас стенок: сплошные перемычки по краям стенок и вертикальным углам", "Wall and corner frame: solid vertical corners and wall perimeter rims")));
    lines.push("/* [Inner liner] */".into());
    lines.push(format!("inner_liner = {}; // {}", p.inner_liner, c("Сплошной съёмный вкладыш (внутренняя коробка внутри каркаса)", "Removable solid inner liner box inside the outer frame")));
    lines.push(format!("liner_stackable = {}; // {}", p.liner_stackable, c("Посадочная ступенька и гнездо для стыковки вкладышей стеком друг на друга (шаг 80 мм)", "Stackable stepped base and rim seat for nesting liner bins on top of each other (80 mm grid)")));
    lines.push(format!("liner_tiers = {}; // [1:1:4] {}", p.liner_tiers, c("Число ярусов вкладышей по высоте внутри коробки (1 — во всю высоту, 2–4 — стеком)", "Number of vertical stacked liner tiers inside the box (1 = full height, 2-4 = multi-tier stack)")));
    lines.push(format!("liner_layout = \"{}\"; // [\"auto\", \"1\", \"1+1\", \"1+1+1\", \"1+2\", \"2+1\"] {}", p.liner_layout, c("Раскладка корзинок-вкладышей: auto — по отсекам, 1 — одна большая, 1+1 — две малые/половины, 1+1+1 — три малые, 1+2 — малая+средняя, 2+1 — средняя+малая", "Liner basket layout: auto = per compartment, 1 = single full, 1+1 = two halves, 1+1+1 = three small, 1+2 = small+medium, 2+1 = medium+small")));
    lines.push(format!("liner_upper_layout = \"{}\"; // [\"same\", \"1\", \"1+1\", \"1+1+1\", \"1+2\", \"2+1\"] {}", p.liner_upper_layout, c("Раскладка верхних ярусов стека (при liner_tiers > 1): same — как нижний ярус, иначе своя модульная раскладка S/M/L", "Upper stack tier layout (when liner_tiers > 1): same = match base tier, or independent S/M/L modular layout")));
    lines.push(format!("liner_wall = {}; // [0.6:0.1:4] {}", js_num(p.liner_wall), c("Толщина стенок и дна сплошного вкладыша, мм", "Wall and floor thickness of the solid inner liner, mm")));
    lines.push(format!("liner_clearance = {}; // [0.1:0.05:1.5] {}", js_num(p.liner_clearance), c("Монтажный зазор вкладыша от стенок, дна и пазов, мм", "Fit clearance between inner liner and outer box, mm")));
    lines.push(format!("liner_grip = \"{}\"; // [\"lip\", \"tabs_up\", \"tabs_in\", \"rim_notch\", \"none\"] {}", p.liner_grip, c("Захват для вынимания вкладыша: lip — бортик 45°, tabs_up — ушки вверх, tabs_in — ушки внутрь, rim_notch — выемки в корпусе, none — заподлицо", "Liner pull grip: lip = 45-deg rim lip, tabs_up = top pull tabs, tabs_in = inward finger tabs, rim_notch = outer rim cutouts, none = flush")));
    lines.extend(emit_mount_variables(p, locale));
    lines.push("/* [Wall fill] */".into());
    lines.push(format!("wall_fill = \"{}\"; // [\"trabecular\", \"voronoi\", \"honeycomb\", \"isogrid\", \"triangles\", \"grid\", \"circles\", \"solid\"] {}", p.lattice_mode, c("Тип рисунка стенок", "Wall lattice pattern")));
    lines.push(format!("print_optimized = {}; // {}", p.print_optimized, c("Печать без поддержек: срезать своды ячеек по углу свеса", "Support-free upright FDM print: clip cell roofs to overhang angle")));
    lines.push(format!("overhang_angle = {}; // [15:1:65] {}", js_num(p.overhang_angle), c("Максимальный угол свеса от вертикали при print_optimized, °", "Maximum vertical overhang angle when print_optimized is true, °")));
    lines.push(format!("cell_size = {}; // [6:0.5:40] {}", js_num(p.cell_size), c("Базовый размер ячейки стенок, мм", "Wall lattice cell size, mm")));
    lines.push(format!("cell_radius = {}; // [0:0.5:12] {}", js_num(p.cell_radius), c("Радиус скругления внутренних углов ячеек стенок, мм", "Wall cell inner corner fillet radius, mm")));
    lines.push(format!("rib = {}; // [1:0.2:8] {}", js_num(p.rib), c("Толщина перемычек сетки стенок, мм", "Wall lattice rib thickness, mm")));
    lines.push(format!("voronoi_jitter = {}; // [0:0.05:1] {}", js_num(p.voronoi_jitter), c("Нерегулярность ячеек Вороного на стенках (0 — ровные, 1 — органика)", "Wall Voronoi jitter irregularity (0 = regular, 1 = organic)")));
    lines.push(format!("stress_gradient = {}; // [0:0.1:2] {}", js_num(p.stress_gradient), c("Градиент усиления перемычек к основанию (сопромат)", "Structural stress gradient thickening ribs near base")));
    lines.push(format!("mesh_density = {}; // [0.5:0.1:2] {}", js_num(p.mesh_density), c("Множитель плотности сетки (>1 — мельче ячейки)", "Lattice density multiplier (>1 = finer cells)")));
    lines.push(format!("pattern_seed = {}; // [1:1:1000] {}", p.pattern_seed, c("Случайное зерно генерации рисунка", "Random seed for lattice pattern generation")));
    lines.push("/* [Floor fill] */".into());
    lines.push(format!("floor_fill = \"{}\"; // [\"trabecular\", \"voronoi\", \"honeycomb\", \"isogrid\", \"triangles\", \"grid\", \"circles\", \"solid\"] {}", p.floor_lattice_mode, c("Тип рисунка дна", "Floor lattice pattern")));
    lines.push(format!("floor_frame = {}; // {}", p.floor_frame, c("Каркас дна: сплошные перемычки (рамка) по всему периметру дна", "Floor perimeter frame: solid border ribs around the floor cavity")));
    lines.push(format!("floor_cell_size = {}; // [6:0.5:40] {}", js_num(p.floor_cell_size), c("Базовый размер ячейки дна, мм", "Floor lattice cell size, mm")));
    lines.push(format!("floor_cell_radius = {}; // [0:0.5:12] {}", js_num(p.floor_cell_radius), c("Радиус скругления углов ячеек дна, мм", "Floor cell corner fillet radius, mm")));
    lines.push(format!("floor_rib = {}; // [1:0.2:8] {}", js_num(p.floor_rib), c("Толщина перемычек сетки дна, мм", "Floor lattice rib thickness, mm")));
    lines.push(format!("floor_jitter = {}; // [0:0.05:1] {}", js_num(p.floor_jitter), c("Нерегулярность ячеек Вороного на дне (0–1)", "Floor Voronoi jitter irregularity (0-1)")));
    lines.push(format!("hole_diameter = {}; // [2:0.5:20] {}", js_num(p.hole_diameter), c("Диаметр круглых отверстий (при режиме circles), мм", "Circular perforation hole diameter (circles mode), mm")));
    lines.push(format!("hole_pitch = {}; // [4:0.5:40] {}", js_num(p.hole_pitch), c("Шаг круглых отверстий (при режиме circles), мм", "Circular hole spacing pitch (circles mode), mm")));
    lines.push("/* [Arc bend] */".into());
    lines.push(format!("bend_radius = {}; // {}", js_num(p.bend_radius), c("Радиус изгиба коробки по дуге, мм (0 — прямая коробка; не для SKÅDIS)", "Arc bend radius, mm (0 = straight box; non-SKÅDIS only)")));
    lines.push(format!("bend_reverse = {}; // {}", p.bend_reverse, c("Направление изгиба: true — вогнуть внутрь, false — наружу", "Invert arc bend direction (concave vs convex)")));
    lines.push(format!("bend_segments = {}; // {}", p.bend_segments, c("Число сегментов дискретизации дуги при изгибе", "Arc bend mesh tessellation segments")));
    lines.join("\n")
}

pub fn emit_derived_settings(p: &SkadisVoronoiBoxParams) -> String {
    let has_skadis_strips = p.mount_system == "skadis_dovetail";
    let mut floor_clips = Vec::new();
    if has_skadis_strips {
        floor_clips.push("(eff_hook_count >= 1 && first_s1 > first_s0 + 0.05) ? [first_s0 - floor_rib/2, 0, first_s1 + floor_rib/2, slot_wall + floor_rib/2] : [0, 0, 0, 0]".to_string());
        for k in 1..=7 {
            floor_clips.push(format!(
                "(strips_merged == 0 && eff_hook_count > {k} && ({k} == eff_hook_count - 1 ? last_s1 : min(width - cx, hook_first_x + {k}*strip_step + strip_pad_r)) > max(cx, hook_first_x + {k}*strip_step - strip_pad_l) + 0.05) ? [max(cx, hook_first_x + {k}*strip_step - strip_pad_l) - floor_rib/2, 0, ({k} == eff_hook_count - 1 ? last_s1 : min(width - cx, hook_first_x + {k}*strip_step + strip_pad_r)) + floor_rib/2, slot_wall + floor_rib/2] : [0, 0, 0, 0]"
            ));
        }
    }
    for d in 1..=8 {
        floor_clips.push(format!(
            "dividers >= {d} ? [divider_margin + {d}*divider_step - wall/2 - floor_rib/2, 0, divider_margin + {d}*divider_step + wall/2 + floor_rib/2, depth] : [0, 0, 0, 0]"
        ));
    }
    let floor_clips_expr = format!("[{}]", floor_clips.join(", "));
    let front_notches_expr = format!(
        "[{}]",
        (0..9)
            .map(|k| {
                let div_x0 = if k == 0 {
                    "cx".to_string()
                } else {
                    format!("max(cx, divider_margin + {k}*divider_step + wall/2)")
                };
                let div_x1 = format!(
                    "((dividers <= {k}) ? (width - cx) : min(width - cx, divider_margin + {}*divider_step - wall/2))",
                    k + 1
                );
                let mod_xc = format!("(wall + ({k} + 0.5) * notch_bay_w)");
                let mod_ahw = format!(
                    "min({mod_xc} - max(cx, wall + {k}*notch_bay_w), min(width - cx, wall + {}*notch_bay_w) - {mod_xc})",
                    k + 1
                );
                let xc = format!("(dividers > 0 ? (({div_x0} + {div_x1}) / 2) : {mod_xc})");
                let span = format!("(dividers > 0 ? ({div_x1} - {div_x0}) : (2 * {mod_ahw}))");
                let raw_nw = format!("(dividers > 0 ? (({div_x1} - {div_x0}) * 0.34) : (notch_bay_w * 0.26))");
                let nwf = format!("min(20, max(11, {raw_nw}))");
                let active = format!("(dividers > 0 ? ({k} <= dividers) : ({k} < notch_unit_bays))");
                format!("(has_rim_notch > 0 && {active} && {span} > {nwf} + 4) ? [{xc} - cx, wall_height, {nwf}, nd_front, notch_pad] : [0, 0, 0, 0, 0]")
            })
            .collect::<Vec<_>>()
            .join(", ")
    );

    let mut lines = vec![
        "slope = tan(front_angle);".to_string(),
        "wall_height = height - floor;".into(),
        "back_wall = wall + 0;".into(),
        if has_skadis_strips {
            "slot_wall = max(wall, skadis_back_thickness);".into()
        } else {
            "slot_wall = wall + 0;".into()
        },
        "inner_r = max(0, corner_radius - wall);".into(),
        "cx = corner_radius > 0 ? max(wall, corner_radius) : wall;".into(),
        "cy_back = corner_radius > 0 ? max(wall, corner_radius) : wall;".into(),
        "cy_front = corner_radius > 0 ? max(wall, corner_radius) : wall;".into(),
        "side_span = depth - cy_back - cy_front;".into(),
        "use_bent_corners = !edge_frame && (corner_radius >= wall + 1.2) && (abs(slope) < 1e-6) && (bend_radius == 0) && (wall_fill != \"solid\") && (wall_fill != \"circles\");".into(),
        "open_seam = !edge_frame && (use_bent_corners || corner_radius == 0) && (abs(slope) < 1e-6) && (wall_fill != \"solid\") && (wall_fill != \"circles\") ? 1 : 0;".into(),
        "corner_arc = use_bent_corners ? corner_radius * PI / 2 : (corner_radius > 0 ? max(0, corner_radius - wall) * PI / 2 : 0);".into(),
        "span_x = max(0.5, width - 2*cx);".into(),
        "perim_s = 2*span_x + 2*side_span + 4*corner_arc;".into(),
        "divider_margin = max(wall, corner_radius);".into(),
        "divider_step = (width - 2*divider_margin)/(dividers + 1);".into(),
    ];
    for s in emit_mount_derived_expressions(&p.mount_system) {
        lines.push((*s).to_string());
    }
    lines.extend([
        "open_bl_seam = (s_shift > 0 || wall_fill == \"trabecular\") ? open_seam : 0;".into(),
        "eff_cell = max(rib*2.1, cell_size/mesh_density);".into(),
        "eff_floor_cell = max(floor_rib*2.1, floor_cell_size/mesh_density, sqrt((width * depth) / 420));".into(),
        "print_stretch = bend_radius > 0 ? max(1, 1 + (bend_reverse ? 0 : depth + wall_height*max(0, slope))/bend_radius) : 1;".into(),
        "eff_overhang = print_optimized ? max(10, atan(tan(overhang_angle)/print_stretch)) : 0;".into(),
        "front_overhang = print_optimized ? max(10, atan(sqrt(max(0.01, tan(overhang_angle)*tan(overhang_angle) - slope*slope))/print_stretch)) : 0;".into(),
        "eff_cell_radius = min(cell_radius, eff_cell * 0.48);".into(),
        "eff_floor_radius = min(floor_cell_radius, eff_floor_cell * 0.48);".into(),
        "couple_floor = !edge_frame && !floor_frame && (floor_fill == wall_fill) && (abs(eff_floor_cell - eff_cell) < 0.05) && (abs(slope) < 1e-6) && (bend_radius == 0) && (wall_fill != \"solid\") && (wall_fill != \"circles\") ? 1 : 0;".into(),
        "couple_vec = couple_floor > 0 ? [perim_s, s_shift, span_x, side_span, corner_arc, inner_r, cx, cy_back, cy_front, print_optimized ? eff_overhang : 0, eff_cell, rib, voronoi_jitter, pattern_seed, max(0.5, wall_height - wall), eff_cell_radius] : [];".into(),
        "raw_r_bot = inner_r > 0 ? min(2.8, inner_r - 0.35) : min(2.8, max(wall, rib));".into(),
        "r_bot = (bottom_fillet && (couple_floor > 0 || edge_frame || floor_frame || wall_fill == \"solid\") && abs(slope) < 1e-6 && bend_radius == 0 && raw_r_bot > 0.2) ? raw_r_bot : 0;".into(),
        "r_out_bot = (bottom_fillet && abs(slope) < 1e-6 && bend_radius == 0) ? min(0.8, floor * 0.4, wall * 0.3) : 0;".into(),
        "wall_top_pad = edge_frame ? max(wall, rib) : wall;".into(),
        "wall_bot_pad = edge_frame ? (r_bot + max(wall, rib)) : ((floor_frame && r_bot > 0.2) ? (r_bot + 0.4) : 0);".into(),
        "wall_side_pad = edge_frame ? max(rib * 0.5, wall + rib - cx) : 0;".into(),
        "floor_rim_pad = floor_frame ? (r_bot + max(wall, floor_rib)) : ((r_bot > 0.2 && couple_floor == 0) ? (r_bot + 0.2) : 0);".into(),
        "floor_box_inset = floor_frame ? max(0, floor_rim_pad - floor_rib * 0.45) : 0;".into(),
        "floor_clip_r = min(eff_floor_radius, floor_rib * 0.4);".into(),
        format!(
            "has_floor_obstacles = ({}) ? 1 : 0;",
            if has_skadis_strips { "eff_hook_count > 0 || dividers > 0" } else { "dividers > 0" }
        ),
        format!("floor_clips = {floor_clips_expr};"),
        "eff_liner_tiers = max(1, min(4, floor(liner_tiers + 0.5)));".into(),
        "eff_stackable = (liner_stackable || eff_liner_tiers > 1) ? 1 : 0;".into(),
        "eff_upper_layout = (dividers > 0 || liner_upper_layout == \"same\") ? liner_layout : liner_upper_layout;".into(),
        "is_mod_liner = (liner_layout != \"auto\") ? 1 : 0;".into(),
        "liner_count = (liner_layout == \"1+1+1\") ? 3 : ((liner_layout == \"1+1\" || liner_layout == \"1+2\" || liner_layout == \"2+1\") ? 2 : ((liner_layout == \"1\") ? 1 : (dividers + 1)));".into(),
        "upper_liner_count = (eff_upper_layout == \"1+1+1\") ? 3 : ((eff_upper_layout == \"1+1\" || eff_upper_layout == \"1+2\" || eff_upper_layout == \"2+1\") ? 2 : ((eff_upper_layout == \"1\") ? 1 : (dividers + 1)));".into(),
        "cav_w = width - 2*wall;".into(),
        "liner_total_h = max(liner_wall + 2, wall_height - liner_clearance);".into(),
        "liner_front_inset = slope < 0 ? (-wall_height * slope) : 0;".into(),
        "liner_comp_w_base = (liner_layout != \"auto\") ? ((liner_layout == \"1+1+1\" || liner_layout == \"1+2\" || liner_layout == \"2+1\") ? (cav_w / 3) : ((liner_layout == \"1+1\") ? (cav_w / 2) : ((cav_w >= 210) ? (cav_w / 3) : ((cav_w >= 135) ? (cav_w / 2) : cav_w)))) : (dividers > 0 ? (divider_step - wall) : cav_w);".into(),
        "liner_comp_w_up = (eff_liner_tiers > 1 && eff_upper_layout != \"auto\") ? ((eff_upper_layout == \"1+1+1\" || eff_upper_layout == \"1+2\" || eff_upper_layout == \"2+1\") ? (cav_w / 3) : ((eff_upper_layout == \"1+1\") ? (cav_w / 2) : ((cav_w >= 210) ? (cav_w / 3) : ((cav_w >= 135) ? (cav_w / 2) : cav_w)))) : liner_comp_w_base;".into(),
        "liner_comp_w = min(liner_comp_w_base, liner_comp_w_up);".into(),
        format!(
            "liner_comp_d = ({}) ? max(1, depth - wall - slot_wall - liner_front_inset) : (depth - 2*wall - liner_front_inset);",
            if has_skadis_strips { "eff_hook_count > 0" } else { "0 > 1" }
        ),
        "liner_max_bevel = max(0, min(liner_comp_w, liner_comp_d) / 2 - liner_clearance - liner_wall - 0.6);".into(),
        "est_tier_h = liner_total_h / eff_liner_tiers;".into(),
        "can_stack_profile = (eff_stackable > 0 && liner_max_bevel > liner_wall + 0.35 && est_tier_h > liner_wall + 6) ? 1 : 0;".into(),
        "stack_fit = min(0.4, max(0.1, liner_clearance * 0.85));".into(),
        "stack_s_in = can_stack_profile > 0 ? min(liner_wall + stack_fit, liner_max_bevel - 0.25) : 0;".into(),
        "raw_fillet_bevel = (r_bot > 0.2 && r_bot > liner_clearance - 0.1) ? min(liner_max_bevel, max(0, r_bot - liner_clearance + 0.1)) : 0;".into(),
        "stack_c_seat = can_stack_profile > 0 ? min(0.25 * liner_wall, 0.35) : 0;".into(),
        "stack_dz_seat = 1.15 * stack_c_seat;".into(),
        "stack_c_bot = can_stack_profile > 0 ? min(max(0, liner_max_bevel - 0.2), max(raw_fillet_bevel, stack_s_in + 2.15)) : 0;".into(),
        "stack_z_perim = 1.15 * stack_c_bot;".into(),
        "stack_z_gap = 0.2 * 1;".into(),
        "liner_nest_depth = can_stack_profile > 0 ? (1.15 * max(0, stack_c_bot - stack_s_in + stack_c_seat) + stack_z_gap) : 0;".into(),
        "liner_base_h = (eff_liner_tiers > 1) ? max(liner_wall + 2, (liner_total_h + (eff_liner_tiers - 1) * max(0, liner_nest_depth - stack_z_gap)) / eff_liner_tiers) : liner_total_h;".into(),
        "liner_tier_step = max(liner_wall + 1, liner_base_h - max(0, liner_nest_depth - stack_z_gap));".into(),
        "liner_lip_out = min(wall + 0.6, 3.4);".into(),
        "liner_lip_z0 = liner_base_h + 0.2;".into(),
        "liner_lip_band = 1.0 * 1;".into(),
        "liner_lip_dz = (is_mod_liner > 0) ? (liner_lip_out + 0.2) : (liner_lip_out + 0.15);".into(),
        "liner_tab_up_h = 6.0 * 1;".into(),
        "liner_height = (liner_grip == \"lip\") ? (liner_lip_z0 + liner_lip_dz + liner_lip_band) : ((liner_grip == \"tabs_up\") ? (liner_base_h + liner_tab_up_h) : liner_base_h);".into(),
        "liner_bevel = (can_stack_profile == 0 && r_bot > 0.2 && liner_base_h > r_bot + 1.5 && r_bot > liner_clearance - 0.1) ? min(liner_base_h * 0.35, liner_max_bevel, max(0, r_bot - liner_clearance + 0.1)) : 0;".into(),
        "has_rim_notch = (wall_height >= 24) ? 1 : 0;".into(),
        "notch_pad = rib;".into(),
        "nd_front = min(6.5, wall_height * 0.18);".into(),
        "notch_top_lay = (eff_liner_tiers > 1) ? eff_upper_layout : liner_layout;".into(),
        "notch_unit_bays = (dividers > 0) ? (dividers + 1) : ((notch_top_lay == \"1+1+1\" || notch_top_lay == \"1+2\" || notch_top_lay == \"2+1\") ? 3 : ((notch_top_lay == \"1+1\") ? 2 : max(1, min(8, floor((cav_w + 20) / 80)))));".into(),
        "notch_bay_w = cav_w / notch_unit_bays;".into(),
        format!("front_notches = {front_notches_expr};"),
        "top_span_side = max(1, side_span + wall_height * min(0, slope));".into(),
        "nw_side = min(18, max(11, top_span_side * 0.30));".into(),
        "nd_side = min(6.5, wall_height * 0.18);".into(),
        "side_notches = (has_rim_notch > 0 && top_span_side > nw_side + 4) ? [[top_span_side / 2, wall_height, nw_side, nd_side, notch_pad]] : [];".into(),
    ]);
    lines.join("\n")
}
