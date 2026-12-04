//! Top-level OpenSCAD emitter for the unified SKÅDIS & Voronoi + Inner Liner box.

use super::skadis_liner_scad::emit_liner;
use super::skadis_mount_scad::{
    SKADIS_DOVETAIL_MODULES, SKADIS_INTEGRAL_HOOKS_MODULES, emit_rail_mount_modules,
};
use super::skadis_panels_scad::{
    emit_panels_and_corners, emit_voronoi_floor_module, emit_wall_openings_helper,
};
use super::skadis_schema::SkadisVoronoiBoxParams;
use super::skadis_settings_scad::{emit_box_header, emit_derived_settings};
use super::skadis_validation::parse_skadis_voronoi_box_value;
use value_codec::Value;

fn emit_cavity(has_skadis_strips: bool) -> String {
    let strip_2d_helper = if has_skadis_strips {
        r#"
module slot_strip_2d(s0, s1) {
  sw = s1 - s0;
  br = min(2, max(0, slot_wall - wall), sw/2 - 0.1);
  translate([s0, 0]) union() {
    square([sw, wall]);
    if (br > 0.1) rr(sw, slot_wall, br);
    else square([sw, slot_wall]);
  }
}
module slot_strips_raw_2d() {
  if (eff_hook_count > 0) {
    if (strips_merged > 0) {
      if (last_s1 > first_s0 + 0.05) slot_strip_2d(first_s0, last_s1);
    } else {
      for (i = [0:eff_hook_count - 1]) {
        px = hook_first_x + i * strip_step;
        s0 = (i == 0) ? first_s0 : max(cx, px - strip_pad_l);
        s1 = (i == eff_hook_count - 1) ? last_s1 : min(width - cx, px + strip_pad_r);
        if (s1 > s0 + 0.05) slot_strip_2d(s0, s1);
      }
    }
  }
}
module slot_strips_2d(pad = 0) {
  if (pad > 0) offset(r = pad, $fn = 32) slot_strips_raw_2d();
  else slot_strips_raw_2d();
}"#
    } else {
        ""
    };
    format!(
        r#"module rr(w, d, r) {{
  if (r > 0) {{
    cr = min(r, w/2 - 0.05, d/2 - 0.05);
    hull() for (x = [cr, w - cr]) for (y = [cr, d - cr]) translate([x, y]) circle(r = cr, $fn = 64);
  }} else square([w, d]);
}}
module inner_cavity_2d() {{
  translate([wall, wall]) rr(width - 2*wall, depth - 2*wall, inner_r);
}}{strip_2d_helper}"#
    )
}

const SKADIS_DOVETAIL_MAIN_EMIT: &str = r#"if (skadis_part == 1) {
  color([0.18, 0.55, 0.64]) skadis_body();
} else if (skadis_part == 2) {
  color([0.95, 0.65, 0.22]) skadis_print_hook();
} else if (skadis_part == 3) {
  color([0.18, 0.55, 0.64]) skadis_body();
  for (i = [0:eff_hook_count - 1])
    color([0.95, 0.65, 0.22])
      translate([width/2 - (eff_hook_count - 1)*10 + i*20 - 2.8, -24, 0])
        rotate([0, 0, 90]) skadis_print_hook();
  if (inner_liner) for (t = [0:eff_liner_tiers - 1]) {
    t_cnt = (t > 0) ? upper_liner_count : liner_count;
    for (k = [0:t_cnt - 1])
      color([0.86, 0.89, 0.92])
        translate([k * 3, depth + max(0, wall_height * slope) + 12 + t * (depth + 8), 0])
          inner_liner(k, t);
  }
} else if (skadis_part == 4) {
  for (t = [0:eff_liner_tiers - 1]) {
    t_cnt = (t > 0) ? upper_liner_count : liner_count;
    for (k = [0:t_cnt - 1])
      color([0.86, 0.89, 0.92])
        translate([k * 3, t * (depth + 8), 0])
          inner_liner(k, t);
  }
} else if (skadis_part == 5) {
  for (t = [0:eff_liner_tiers - 1]) {
    t_cnt = (t > 0) ? upper_liner_count : liner_count;
    for (k = [0:t_cnt - 1])
      color([0.86, 0.89, 0.92])
        translate([0, 0, t * liner_tier_step])
          inner_liner(k, t);
  }
} else {
  color([0.18, 0.55, 0.64]) skadis_body();
  if (eff_hook_count > 0) for (i = [0:eff_hook_count - 1])
    color([0.95, 0.65, 0.22])
      translate([hook_first_x + i*hook_spacing_skadis, 0, 0]) skadis_hook();
  if (inner_liner) for (t = [0:eff_liner_tiers - 1]) {
    t_cnt = (t > 0) ? upper_liner_count : liner_count;
    for (k = [0:t_cnt - 1])
      color([0.86, 0.89, 0.92])
        translate([0, 0, floor + liner_clearance + t * liner_tier_step])
          inner_liner(k, t);
  }
}"#;

pub fn emit_skadis_voronoi_scad(p: &SkadisVoronoiBoxParams, locale: &str) -> String {
    let has_skadis_strips = p.mount_system == "skadis_dovetail";
    let header = emit_box_header(p, locale);
    let derived = emit_derived_settings(p);
    let rr_helper = emit_cavity(has_skadis_strips);
    let floor_mod = emit_voronoi_floor_module(p);
    let liner_mod = emit_liner(has_skadis_strips);
    let wall_helper = emit_wall_openings_helper();
    let panels_mod = emit_panels_and_corners(p);

    if p.mount_system == "skadis_dovetail" {
        return [
            header.as_str(),
            derived.as_str(),
            rr_helper.as_str(),
            floor_mod.as_str(),
            liner_mod.as_str(),
            wall_helper.as_str(),
            panels_mod.as_str(),
            SKADIS_DOVETAIL_MODULES,
            SKADIS_DOVETAIL_MAIN_EMIT,
        ]
        .join("\n\n");
    }

    if p.mount_system == "skadis_integral" {
        let body = r#"module skadis_box() {
  color([0.18, 0.55, 0.64]) {
    floor_slab();
    front_panel();
    left_panel();
    right_panel();
    back_panel();
    corner_posts();
    if (dividers > 0) for (i = [1:dividers])
      translate([divider_margin + i*divider_step - wall/2, back_wall, 0]) divider_slab();
    skadis_integral_hooks();
  }
}

skadis_box();
if (inner_liner) for (t = [0:eff_liner_tiers - 1]) {
  t_cnt = (t > 0) ? upper_liner_count : liner_count;
  for (k = [0:t_cnt - 1])
    color([0.86, 0.89, 0.92])
      translate([0, 0, floor + liner_clearance + t * liner_tier_step])
        inner_liner(k, t);
}"#;
        return [
            header.as_str(),
            derived.as_str(),
            rr_helper.as_str(),
            floor_mod.as_str(),
            liner_mod.as_str(),
            wall_helper.as_str(),
            panels_mod.as_str(),
            SKADIS_INTEGRAL_HOOKS_MODULES,
            body,
        ]
        .join("\n\n");
    }

    let rail_mods = emit_rail_mount_modules(p);
    let straight_body = r#"module straight_box() {
  color([0.18, 0.55, 0.64]) {
    floor_slab();
    front_panel();
    left_panel();
    right_panel();
    back_panel();
    corner_posts();
    if (dividers > 0) for (i = [1:dividers])
      translate([divider_margin + i*divider_step - wall/2, back_wall, 0]) divider_slab();
    attached_mounts();
  }
}"#;
    let bend_emit = r#"bend_step = width/min(bend_segments, 14);
if (bend_radius > 0) viewer_bend(radius=bend_radius, center=width/2, step=bend_step, reverse=bend_reverse) straight_box();
else straight_box();
detached_mounts();
if (inner_liner) for (t = [0:eff_liner_tiers - 1]) {
  t_cnt = (t > 0) ? upper_liner_count : liner_count;
  for (k = [0:t_cnt - 1])
    color([0.86, 0.89, 0.92])
      if (bend_radius > 0)
        viewer_bend(radius=bend_radius, center=width/2, step=bend_step, reverse=bend_reverse)
          translate([0, 0, floor + liner_clearance + t * liner_tier_step])
            inner_liner(k, t);
      else
        translate([0, 0, floor + liner_clearance + t * liner_tier_step])
          inner_liner(k, t);
}"#;
    [
        header.as_str(),
        derived.as_str(),
        rr_helper.as_str(),
        floor_mod.as_str(),
        liner_mod.as_str(),
        wall_helper.as_str(),
        panels_mod.as_str(),
        rail_mods,
        straight_body,
        bend_emit,
    ]
    .join("\n\n")
}

pub fn generate_skadis_voronoi_box_value(raw: &Value, locale: &str) -> Result<String, String> {
    let p = parse_skadis_voronoi_box_value(raw)?;
    Ok(emit_skadis_voronoi_scad(&p, locale))
}
