//! OpenSCAD floor slab, wall openings, fillets, panels, curved corners, and dividers
//! for the SKÅDIS & Voronoi organizer box.

use super::js_num;
use super::skadis_schema::SkadisVoronoiBoxParams;

pub fn emit_voronoi_floor_module(p: &SkadisVoronoiBoxParams) -> String {
    let has_skadis_strips = p.mount_system == "skadis_dovetail";
    let cavity_subtract = if has_skadis_strips {
        "\n    if (eff_hook_count > 0) slot_strips_2d(0);"
    } else {
        ""
    };
    let skadis_obstacle_line = if has_skadis_strips {
        "    if (eff_hook_count > 0) slot_strips_2d(floor_rib / 2);\n"
    } else {
        ""
    };
    let uncoupled_core = r#"viewer_voronoi(min=[wall + floor_box_inset, wall + floor_box_inset], max=[width - wall - floor_box_inset, depth - wall - floor_box_inset], cell=eff_floor_cell, rib=floor_rib, pattern=floor_fill, seed=pattern_seed + 71, jitter=floor_jitter, overhang=0, gradient=stress_gradient, gradient_mode="radial", radius=(floor_frame && floor_clip_r > 0.1) ? 0 : eff_floor_radius, frame=0, max_sites=600, clip_out=floor_clips)"#;
    let coupled_core = r#"viewer_voronoi(min=[wall, wall], max=[width - wall, depth - wall], cell=eff_floor_cell, rib=floor_rib, pattern=floor_fill, seed=pattern_seed + 71, jitter=floor_jitter, overhang=0, gradient=stress_gradient, gradient_mode="radial", radius=eff_floor_radius, frame=0, max_sites=600, clip_out=floor_clips, couple_walls=couple_vec)"#;

    format!(
        r#"module floor_cavity_2d() {{
  difference() {{
    inner_cavity_2d();{cavity_subtract}
    if (dividers > 0) for (i = [1:dividers])
      translate([divider_margin + i*divider_step - wall/2, 0]) square([wall, depth]);
  }}
}}
module floor_obstacles_2d() {{
  union() {{
{skadis_obstacle_line}    if (dividers > 0) for (i = [1:dividers])
      translate([divider_margin + i*divider_step - wall/2 - floor_rib/2, 0]) square([wall + floor_rib, depth]);
  }}
}}
module floor_open_domain_2d() {{
  if (floor_rim_pad > 0.05) {{
    difference() {{
      offset(r = -floor_rim_pad, $fn = 32) inner_cavity_2d();
      if (has_floor_obstacles > 0) floor_obstacles_2d();
    }}
  }} else if (has_floor_obstacles > 0) {{
    difference() {{ floor_cavity_2d(); floor_obstacles_2d(); }}
  }} else {{
    floor_cavity_2d();
  }}
}}
module floor_lattice_raw_2d() {{
  if (couple_floor > 0) {{
    if (has_floor_obstacles > 0) {{
      difference() {{
        {coupled_core};
        floor_obstacles_2d();
      }}
    }} else {{
      {coupled_core};
    }}
  }} else if (width - 2*(wall + floor_box_inset) > floor_rib * 1.6 && depth - 2*(wall + floor_box_inset) > floor_rib * 1.6) {{
    if (floor_frame && floor_clip_r > 0.1) {{
      offset(r = floor_clip_r, $fn = 12) offset(r = -floor_clip_r, $fn = 12) intersection() {{
        floor_open_domain_2d();
        {uncoupled_core};
      }}
    }} else {{
      intersection() {{
        floor_open_domain_2d();
        {uncoupled_core};
      }}
    }}
  }}
}}
module floor_cutters_2d() {{
  if (floor_fill == "circles") {{
    na = max(0, floor((width - 4*wall - hole_diameter)/hole_pitch) + 1);
    nb = max(0, floor((depth - 4*wall - hole_diameter)/hole_pitch) + 1);
    if (na > 0 && nb > 0) intersection() {{
      floor_open_domain_2d();
      union() for (i = [0:na-1]) for (j = [0:nb-1])
        translate([(width - (na-1)*hole_pitch)/2 + i*hole_pitch, (depth - (nb-1)*hole_pitch)/2 + j*hole_pitch]) circle(d = hole_diameter);
    }}
  }} else if (floor_fill != "solid") {{
    floor_lattice_raw_2d();
  }}
}}
module floor_slab() {{
  linear_extrude(floor) difference() {{
    floor_cavity_2d();
    floor_cutters_2d();
  }}
}}"#
    )
}

pub fn emit_wall_openings_helper() -> String {
    let wave_pts = (0..17)
        .map(|k| {
            let t = -1.0 + k as f64 / 8.0;
            let xf = (0.5 * t * 100000.0).round() / 100000.0;
            let yf = (0.5 * (1.0 + (std::f64::consts::PI * t).cos()) * 100000.0).round() / 100000.0;
            let x_expr = if xf == 0.0 {
                "u_c".to_string()
            } else if xf > 0.0 {
                format!("u_c + {}*nw", js_num(xf))
            } else {
                format!("u_c - {}*nw", js_num(-xf))
            };
            let y_expr = if yf == 0.0 {
                "top_v".to_string()
            } else {
                format!("top_v - {}*nd", js_num(yf))
            };
            format!("[{x_expr}, {y_expr}]")
        })
        .collect::<Vec<_>>()
        .join(", ");

    format!(
        r#"module apertures_circles(a, b, s) {{
  na = max(0, floor((a - 2*wall - hole_diameter)/hole_pitch) + 1);
  nb = max(0, floor((b - wall - hole_diameter)/hole_pitch) + 1);
  tear_slope = max(0.35, min(1.5, abs(s) > 0 ? (tan(overhang_angle) - abs(s))*0.85 : tan(overhang_angle)/print_stretch*0.9));
  tear_apex = hole_diameter/(2*sin(atan(tear_slope)));
  if (na > 0 && nb > 0) intersection() {{
    polygon([[0, 0], [a, 0], [a + max(0, b - wall)*s, max(0.1, b - wall)], [0, max(0.1, b - wall)]]);
    union() for (i = [0:na-1]) for (j = [0:nb-1])
      translate([(a - (na-1)*hole_pitch)/2 + i*hole_pitch, (max(0.1, b - wall) - (nb-1)*hole_pitch)/2 + j*hole_pitch])
        if (print_optimized) hull() {{ circle(d = hole_diameter); polygon([[0, tear_apex], [-hole_diameter*0.35, 0], [hole_diameter*0.35, 0]]); }}
        else circle(d = hole_diameter);
  }}
}}
module wall_openings_2d(w, h, s, ovh, sd, keep = [], so = 0, sdir = 1, perim = 0, open_l = 0, open_r = 0, open_b = 0, pad_l = 0, pad_r = 0, notches = [], rib_val = 0) {{
  eff_rib = rib_val > 0 ? rib_val : rib;
  x0_v = open_l > 0 ? 0 : max(pad_l, 0.4);
  x1_v = open_r > 0 ? w : w - max(pad_r, 0.4);
  y0_trab = open_b > 0 ? 0 : wall_bot_pad;
  y1_trab = max(y0_trab + 0.1, h - wall_top_pad);
  y0_rust = open_b > 0 ? 0 : max(0, wall_bot_pad - rib/2);
  y1_rust = max(y0_rust + 0.5, h - wall_top_pad + rib/2);
  y_cut_bot = open_b > 0 ? -(floor + 0.2) : 0;
  so_v = so + sdir * x0_v;
  if (wall_fill == "circles") {{
    if (has_rim_notch > 0 && len(notches) > 0) difference() {{
      apertures_circles(w, h, s);
      for (i = [0 : len(notches) - 1])
        if (notches[i][2] > 0.1 && notches[i][3] > 0.1)
          offset(r = notches[i][4], $fn = 20) rim_notch_cut_2d(notches[i][0], notches[i][1], notches[i][2], notches[i][3]);
    }} else {{
      apertures_circles(w, h, s);
    }}
  }} else if (wall_fill == "trabecular") {{
    if (x1_v - x0_v > rib * 1.6 && (h - wall_top_pad) - y0_trab > rib * 1.6) intersection() {{
      polygon([[-open_l, y_cut_bot], [w + open_r, y_cut_bot], [w + h*s + open_r, h], [-open_l, h]]);
      viewer_voronoi(min=[x0_v, y0_trab], max=[x1_v, max(0.5, h - wall_top_pad)], cell=eff_cell, rib=eff_rib, pattern="trabecular", seed=pattern_seed, jitter=voronoi_jitter, overhang=print_optimized ? ovh : 0, gradient=stress_gradient, gradient_mode="vertical", radius=eff_cell_radius, slope=s, frame=0, max_sites=600, keep_out=keep, notches=notches, seam_offset=so_v, seam_dir=sdir, perimeter=perim, open_left=open_l, open_right=open_r, open_bottom=open_b);
    }}
  }} else if (wall_fill != "solid") {{
    if (x1_v - x0_v > rib * 1.6 && (h - wall_top_pad) - y0_trab > rib * 1.6) intersection() {{
      polygon([[-open_l, y_cut_bot], [w + open_r, y_cut_bot], [w + h*s + open_r, h], [-open_l, h]]);
      viewer_voronoi(min=[x0_v, y0_rust], max=[x1_v, y1_rust], cell=eff_cell, rib=eff_rib, pattern=wall_fill, seed=perim > 0 ? pattern_seed : sd, jitter=voronoi_jitter, overhang=print_optimized ? ovh : 0, gradient=stress_gradient, gradient_mode="vertical", radius=eff_cell_radius, slope=s, frame=0, max_sites=600, keep_out=keep, notches=notches, seam_offset=so_v, seam_dir=sdir, perimeter=perim, open_left=open_l, open_right=open_r, open_bottom=open_b);
    }}
  }}
}}
module gusset_profile_2d() {{
  difference() {{
    square([r_bot, floor + r_bot]);
    translate([r_bot, floor + r_bot]) circle(r = r_bot, $fn = 16);
  }}
}}
module wall_gusset_local(len) {{
  if (r_bot > 0.2 && len > 0.05) {{
    rotate([90, 0, 90]) linear_extrude(len) gusset_profile_2d();
  }}
}}
module clip_gusset_floor(bx, by, bw, bh) {{
  if (edge_frame || floor_frame || wall_fill == "solid") {{
    children(0);
  }} else difference() {{
    children(0);
    translate([0, 0, -0.1]) linear_extrude(floor + r_bot + 0.3)
      intersection() {{
        translate([bx, by]) square([bw, bh]);
        floor_cutters_2d();
      }}
  }}
}}
module rim_notch_cut_2d(u_c, top_v, nw, nd) {{
  polygon([[u_c - 0.5*nw, top_v + 2], {wave_pts}, [u_c + 0.5*nw, top_v + 2]]);
}}
module front_rim_notches_2d(top_v) {{
  for (k = [0:len(front_notches) - 1]) {{
    if (front_notches[k][2] > 0.1 && front_notches[k][3] > 0.1)
      rim_notch_cut_2d(front_notches[k][0], top_v, front_notches[k][2], front_notches[k][3]);
  }}
}}"#
    )
}

fn emit_stripped_back_panel(use_slot_strip_2d: bool) -> String {
    let solid_single = if use_slot_strip_2d {
        "linear_extrude(height) slot_strip_2d(first_s0, last_s1);"
    } else {
        "translate([first_s0, 0, 0]) cube([last_s1 - first_s0, back_wall, height]);"
    };
    let solid_per_hook = if use_slot_strip_2d {
        "linear_extrude(height) slot_strip_2d(s0, s1);"
    } else {
        "translate([s0, 0, 0]) cube([s1 - s0, back_wall, height]);"
    };
    let single_cutter = if use_slot_strip_2d {
        "translate([hook_first_x + i*strip_step, 0, 0]) skadis_channel();"
    } else {
        "mount_socket_at(hook_first_x + i*strip_step);"
    };
    let per_hook_cutter = if use_slot_strip_2d {
        "translate([px, 0, 0]) skadis_channel();"
    } else {
        "mount_socket_at(px);"
    };

    format!(
        r#"module back_bay(x0, x1, sd) {{
  bay_w = x1 - x0;
  if (bay_w > 0.05) {{
    so = (x0 >= s_origin_x - 1e-4) ? (x0 - cx - s_shift) : (perim_s + x0 - cx - s_shift);
    open_l = (x0 <= cx + 1e-4) ? open_bl_seam : 0;
    open_r = (x1 >= width - cx - 1e-4) ? open_seam : 0;
    pad_l = (x0 <= cx + 1e-4) ? wall_side_pad : floor_rib / 2;
    pad_r = (x1 >= width - cx - 1e-4) ? wall_side_pad : floor_rib / 2;
    if (r_out_bot > 0.2) {{
      translate([x0, back_wall, 0]) rotate([90, 0, 0]) linear_extrude(back_wall) difference() {{
        translate([0, r_out_bot]) square([bay_w, height - r_out_bot]);
        translate([0, floor]) wall_openings_2d(bay_w, wall_height, 0, eff_overhang, pattern_seed + sd, [], so, 1, perim_s, open_l, open_r, couple_floor, pad_l, pad_r);
      }}
      intersection() {{
        translate([x0, back_wall, 0]) mirror([0, 1, 0]) wall_outer_fillet_strip(bay_w, back_wall);
        translate([x0, back_wall, 0]) rotate([90, 0, 0]) linear_extrude(back_wall) difference() {{
          square([bay_w, r_out_bot + 0.05]);
          translate([0, floor]) wall_openings_2d(bay_w, wall_height, 0, eff_overhang, pattern_seed + sd, [], so, 1, perim_s, open_l, open_r, couple_floor, pad_l, pad_r);
        }}
      }}
    }} else {{
      translate([x0, back_wall, 0]) rotate([90, 0, 0]) linear_extrude(back_wall) difference() {{
        square([bay_w, height]);
        translate([0, floor]) wall_openings_2d(bay_w, wall_height, 0, eff_overhang, pattern_seed + sd, [], so, 1, perim_s, open_l, open_r, couple_floor, pad_l, pad_r);
      }}
    }}
    if (r_bot > 0.2 && (floor_frame || edge_frame || wall_fill == "solid"))
      clip_gusset_floor(x0 - 0.5, back_wall - 0.5, bay_w + 1, r_bot + 1)
        translate([x0, back_wall, 0])
          wall_gusset_local(bay_w);
  }}
}}
module back_outer_fillet_env(x0, len) {{
  union() {{
    translate([x0, slot_wall, 0]) mirror([0, 1, 0]) wall_outer_fillet_strip(len, slot_wall);
    translate([x0, 0, r_out_bot]) cube([len, slot_wall + 0.2, height - r_out_bot + 0.2]);
  }}
}}
module mount_column_merged() {{
  if (last_s1 > first_s0 + 0.05) {{
    if (r_out_bot > 0.2) {{
      intersection() {{
        back_outer_fillet_env(first_s0 - 0.1, last_s1 - first_s0 + 0.2);
        difference() {{
          {solid_single}
          for (i = [0:eff_hook_count - 1])
            {single_cutter}
        }}
      }}
    }} else {{
      difference() {{
        {solid_single}
        for (i = [0:eff_hook_count - 1])
          {single_cutter}
      }}
    }}
  }}
}}
module mount_column(s0, s1, px) {{
  if (s1 > s0 + 0.05) {{
    if (r_out_bot > 0.2) {{
      intersection() {{
        back_outer_fillet_env(s0 - 0.1, s1 - s0 + 0.2);
        difference() {{
          {solid_per_hook}
          {per_hook_cutter}
        }}
      }}
    }} else {{
      difference() {{
        {solid_per_hook}
        {per_hook_cutter}
      }}
    }}
  }}
}}
module back_panel() {{
  if (eff_hook_count <= 0) {{
    back_bay(cx, width - cx, 47);
  }} else {{
    back_bay(cx, first_s0, 47);
    if (strips_merged == 0 && eff_hook_count > 1) {{
      for (i = [0:eff_hook_count - 2]) {{
        s1_c = (i == 0) ? first_s1 : min(width - cx, hook_first_x + i*strip_step + strip_pad_r);
        s0_n = max(cx, hook_first_x + (i + 1)*strip_step - strip_pad_l);
        back_bay(s1_c, s0_n, 64 + i*17);
      }}
    }}
    back_bay(last_s1, width - cx, 64 + max(0, eff_hook_count - 1)*17);
    if (strips_merged > 0) {{
      mount_column_merged();
    }} else {{
      for (i = [0:eff_hook_count - 1]) {{
        px = hook_first_x + i * strip_step;
        s0 = (i == 0) ? first_s0 : max(cx, px - strip_pad_l);
        s1 = (i == eff_hook_count - 1) ? last_s1 : min(width - cx, px + strip_pad_r);
        mount_column(s0, s1, px);
      }}
    }}
  }}
}}"#
    )
}

fn emit_generic_back_panel(p: &SkadisVoronoiBoxParams) -> String {
    let keep_rects: Vec<String> = match p.mount_system.as_str() {
        "skadis_integral" => (0..8)
            .map(|k| format!("eff_hook_count > {k} ? [hook_first_x + {k}*hook_spacing_skadis - cx - 5, max(0, wall_height - skadis_top_offset - 15 - rib), hook_first_x + {k}*hook_spacing_skadis - cx + 5, wall_height] : [0, 0, 0, 0]"))
            .collect(),
        "rail_monolithic" | "rail_t_slot" => (0..8)
            .map(|k| format!("eff_hook_count > {k} ? [hook_first_x + {k}*eff_hook_step - cx - hook_width/2 - rib - 2, max(0, wall_height - hook_drop - hook_thickness - rib - 2), hook_first_x + {k}*eff_hook_step - cx + hook_width/2 + rib + 2, wall_height] : [0, 0, 0, 0]"))
            .collect(),
        _ => Vec::new(),
    };
    let keep_expr = format!("[{}]", keep_rects.join(", "));
    let t_slots_2d = if p.mount_system == "rail_t_slot" {
        r#"    slot_w = hook_width + 2*hook_tolerance;
    slot_h = max(hook_thickness*1.3, 3.6);
    slot_y = floor + max(wall + 1, wall_height - max(wall*1.2, hook_thickness*1.2) - slot_h);
    if (eff_hook_count > 0) for (i = [0:eff_hook_count - 1])
      translate([hook_first_x + i*eff_hook_step - cx - slot_w/2, slot_y]) square([slot_w, slot_h]);"#
    } else {
        ""
    };
    format!(
        r#"module back_panel() {{
  translate([cx, back_wall, 0]) rotate([90, 0, 0]) linear_extrude(back_wall) difference() {{
    square([max(0.5, width - 2*cx), height]);
    translate([0, floor]) wall_openings_2d(max(0.5, width - 2*cx), wall_height, 0, eff_overhang, pattern_seed + 47, {keep_expr}, 0, 1, perim_s, open_bl_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad);
{t_slots_2d}
  }}
  if (r_bot > 0.2)
    clip_gusset_floor(cx - 0.5, back_wall - 0.5, max(0.5, width - 2*cx) + 1, r_bot + 1)
      translate([cx, back_wall, 0])
        wall_gusset_local(max(0.5, width - 2*cx));
}}"#
    )
}

const FRONT_AND_SIDE_PANELS: &str = r#"module wall_outer_fillet_strip(len, thick = wall) {
  translate([0, 0, 0]) rotate([90, 0, 90]) linear_extrude(len) {
    polygon([[0, 0], [thick - r_out_bot, 0], [thick - r_out_bot, r_out_bot + 0.05], [0, r_out_bot + 0.05]]);
    translate([thick - r_out_bot, r_out_bot]) intersection() {
      circle(r = r_out_bot, $fn = 16);
      translate([0, -r_out_bot]) square([r_out_bot + 0.1, r_out_bot + 0.1]);
    }
  }
}
module front_panel() {
  span = max(0.5, width - 2*cx);
  if (abs(slope) < 1e-6) {
    if (r_out_bot > 0.2) {
      translate([cx, depth, 0]) rotate([90, 0, 0]) linear_extrude(wall) difference() {
        translate([0, r_out_bot]) square([span, height - r_out_bot]);
        translate([0, floor]) wall_openings_2d(span, wall_height, 0, front_overhang, pattern_seed, [], 2*span_x - s_shift + 2*corner_arc + side_span, -1, perim_s, open_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad, front_notches);
        if (has_rim_notch > 0) front_rim_notches_2d(height);
      }
      intersection() {
        translate([cx, depth - wall, 0]) wall_outer_fillet_strip(span);
        translate([cx, depth, 0]) rotate([90, 0, 0]) linear_extrude(wall) difference() {
          square([span, r_out_bot + 0.05]);
          translate([0, floor]) wall_openings_2d(span, wall_height, 0, front_overhang, pattern_seed, [], 2*span_x - s_shift + 2*corner_arc + side_span, -1, perim_s, open_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad, front_notches);
        }
      }
    } else {
      translate([cx, depth, 0]) rotate([90, 0, 0]) linear_extrude(wall) difference() {
        square([span, height]);
        translate([0, floor]) wall_openings_2d(span, wall_height, 0, front_overhang, pattern_seed, [], 2*span_x - s_shift + 2*corner_arc + side_span, -1, perim_s, open_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad, front_notches);
        if (has_rim_notch > 0) front_rim_notches_2d(height);
      }
    }
    if (r_bot > 0.2)
      clip_gusset_floor(cx - 0.5, depth - wall - r_bot - 0.5, span + 1, r_bot + 1)
        translate([cx, depth - wall, 0]) mirror([0, 1, 0])
          wall_gusset_local(span);
  } else {
    // Two bodies, like the straight panel: the wall stands 0.05 mm inside its floor strip.
    translate([cx, depth - wall, 0]) cube([span, wall, floor]);
    translate([cx, depth, floor]) multmatrix([[1,0,0,0],[0,1,slope,0],[0,0,1,0],[0,0,0,1]]) rotate([90, 0, 0])
      linear_extrude(wall) difference() {
        translate([0, -0.05]) square([span, wall_height + 0.05]);
        wall_openings_2d(span, wall_height, 0, front_overhang, pattern_seed, [], 2*span_x - s_shift + 2*corner_arc + side_span, -1, perim_s, 0, 0, 0, wall_side_pad, wall_side_pad, front_notches);
        if (has_rim_notch > 0) front_rim_notches_2d(wall_height);
      }
  }
}
module side_panel(sd, so = 0, sdir = 1, open_l = 0, open_r = 0, open_b = 0, pad_l = 0, pad_r = 0) {
  linear_extrude(wall) difference() {
    polygon([[0, 0], [side_span, 0], [side_span, floor], [side_span + wall_height*slope, height], [0, height]]);
    translate([0, floor]) wall_openings_2d(side_span, wall_height, slope, eff_overhang, sd, [], so, sdir, perim_s, open_l, open_r, open_b, pad_l, pad_r, side_notches);
    if (has_rim_notch > 0 && top_span_side > nw_side + 4) rim_notch_cut_2d(top_span_side / 2, height, nw_side, nd_side);
  }
}
module left_panel() {
  if (side_span > 0.5) {
    if (r_out_bot > 0.2) {
      translate([0, cy_back, 0]) rotate([90, 0, 90]) linear_extrude(wall) difference() {
        translate([0, r_out_bot]) square([side_span, height - r_out_bot]);
        translate([0, floor]) wall_openings_2d(side_span, wall_height, slope, eff_overhang, pattern_seed + 13, [], 2*span_x - s_shift + 3*corner_arc + 2*side_span, -1, perim_s, open_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad, side_notches);
        if (has_rim_notch > 0 && top_span_side > nw_side + 4) rim_notch_cut_2d(top_span_side / 2, height, nw_side, nd_side);
      }
      intersection() {
        translate([wall, cy_back, 0]) rotate([0, 0, 90]) wall_outer_fillet_strip(side_span);
        translate([0, cy_back, 0]) rotate([90, 0, 90]) linear_extrude(wall) difference() {
          square([side_span, r_out_bot + 0.05]);
          translate([0, floor]) wall_openings_2d(side_span, wall_height, slope, eff_overhang, pattern_seed + 13, [], 2*span_x - s_shift + 3*corner_arc + 2*side_span, -1, perim_s, open_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad, side_notches);
        }
      }
    } else {
      translate([0, cy_back, 0]) rotate([90, 0, 90]) side_panel(pattern_seed + 13, 2*span_x - s_shift + 3*corner_arc + 2*side_span, -1, open_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad);
    }
    if (r_bot > 0.2)
      clip_gusset_floor(wall - 0.5, cy_back - 0.5, r_bot + 1, side_span + 1)
        translate([wall, cy_back, 0]) rotate([0, 0, 90]) mirror([0, 1, 0])
          wall_gusset_local(side_span);
  }
}
module right_panel() {
  if (side_span > 0.5) {
    if (r_out_bot > 0.2) {
      translate([width - wall, cy_back, 0]) rotate([90, 0, 90]) linear_extrude(wall) difference() {
        translate([0, r_out_bot]) square([side_span, height - r_out_bot]);
        translate([0, floor]) wall_openings_2d(side_span, wall_height, slope, eff_overhang, pattern_seed + 29, [], span_x - s_shift + corner_arc, 1, perim_s, open_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad, side_notches);
        if (has_rim_notch > 0 && top_span_side > nw_side + 4) rim_notch_cut_2d(top_span_side / 2, height, nw_side, nd_side);
      }
      intersection() {
        translate([width - wall, cy_back + side_span, 0]) rotate([0, 0, -90]) wall_outer_fillet_strip(side_span);
        translate([width - wall, cy_back, 0]) rotate([90, 0, 90]) linear_extrude(wall) difference() {
          square([side_span, r_out_bot + 0.05]);
          translate([0, floor]) wall_openings_2d(side_span, wall_height, slope, eff_overhang, pattern_seed + 29, [], span_x - s_shift + corner_arc, 1, perim_s, open_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad, side_notches);
        }
      }
    } else {
      translate([width - wall, cy_back, 0]) rotate([90, 0, 90]) side_panel(pattern_seed + 29, span_x - s_shift + corner_arc, 1, open_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad);
    }
    if (r_bot > 0.2)
      clip_gusset_floor(width - wall - r_bot - 0.5, cy_back - 0.5, r_bot + 1, side_span + 1)
        translate([width - wall, cy_back, 0]) rotate([0, 0, 90])
          wall_gusset_local(side_span);
  }
}
"#;

const CORNERS_AND_DIVIDER: &str = r#"
module front_corner_pair(side_x) {
  if (abs(slope) < 1e-6) {
    linear_extrude(height) difference() {
      intersection() { rr(width, depth, corner_radius); translate([side_x, depth - cy_front]) square([cx, cy_front]); }
      inner_cavity_2d();
    }
  } else {
    union() {
      linear_extrude(floor) difference() {
        intersection() { rr(width, depth, corner_radius); translate([side_x, depth - cy_front]) square([cx, cy_front]); }
        inner_cavity_2d();
      }
      translate([0, 0, floor]) multmatrix([[1,0,0,0],[0,1,slope,0],[0,0,1,0],[0,0,0,1]])
        linear_extrude(wall_height) difference() {
          intersection() { rr(width, depth, corner_radius); translate([side_x, depth - cy_front]) square([cx, cy_front]); }
          inner_cavity_2d();
        }
    }
  }
}
module corner_outer_fillet_ring() {
  rotate_extrude(angle = 90, $fn = 24) {
    polygon([[max(0.1, corner_radius - wall - 0.2), 0], [corner_radius - r_out_bot, 0], [corner_radius - r_out_bot, r_out_bot + 0.05], [max(0.1, corner_radius - wall - 0.2), r_out_bot + 0.05]]);
    translate([corner_radius - r_out_bot, r_out_bot]) intersection() {
      circle(r = r_out_bot, $fn = 16);
      translate([0, -r_out_bot]) square([r_out_bot + 0.1, r_out_bot + 0.1]);
    }
  }
}
module bent_corner(so, open_l = 1, open_r = 1) {
  if (r_out_bot > 0.2) {
    viewer_bend(radius = corner_radius, center = 0, step = corner_arc / 16, reverse = true) {
      translate([0, wall, 0]) rotate([90, 0, 0]) linear_extrude(wall) difference() {
        translate([0, r_out_bot]) square([corner_arc, height - r_out_bot]);
        translate([0, floor]) wall_openings_2d(corner_arc, wall_height, 0, eff_overhang, pattern_seed, [], so, 1, perim_s, open_l, open_r, couple_floor);
      }
    }
    intersection() {
      translate([0, corner_radius, 0]) rotate([0, 0, -90]) corner_outer_fillet_ring();
      viewer_bend(radius = corner_radius, center = 0, step = corner_arc / 16, reverse = true) {
        translate([0, wall, 0]) rotate([90, 0, 0]) linear_extrude(wall) difference() {
          square([corner_arc, r_out_bot + 0.05]);
          translate([0, floor]) wall_openings_2d(corner_arc, wall_height, 0, eff_overhang, pattern_seed, [], so, 1, perim_s, open_l, open_r, couple_floor);
        }
      }
    }
  } else {
    viewer_bend(radius = corner_radius, center = 0, step = corner_arc / 16, reverse = true) {
      translate([0, wall, 0]) rotate([90, 0, 0]) linear_extrude(wall) difference() {
        square([corner_arc, height]);
        translate([0, floor]) wall_openings_2d(corner_arc, wall_height, 0, eff_overhang, pattern_seed, [], so, 1, perim_s, open_l, open_r, couple_floor);
      }
    }
  }
}
module solid_corner_gusset(xc, yc, ang) {
  translate([xc, yc, 0]) rotate([0, 0, ang])
    rotate_extrude(angle = 90, $fn = 32)
      translate([inner_r, 0]) mirror([1, 0]) gusset_profile_2d();
}
module corner_posts() {
  if (use_bent_corners) {
    translate([width - corner_radius, 0, 0]) bent_corner(span_x - s_shift, 1, 1);
    translate([width, depth - corner_radius, 0]) rotate([0, 0, 90]) bent_corner(span_x - s_shift + corner_arc + side_span, 1, 1);
    translate([corner_radius, depth, 0]) rotate([0, 0, 180]) bent_corner(2*span_x - s_shift + 2*corner_arc + side_span, 1, 1);
    translate([0, corner_radius, 0]) rotate([0, 0, 270]) bent_corner(2*span_x - s_shift + 3*corner_arc + 2*side_span, 1, open_bl_seam);
  } else {
    linear_extrude(height) difference() {
      intersection() {
        rr(width, depth, corner_radius);
        union() { square([cx, cy_back]); translate([width - cx, 0]) square([cx, cy_back]); }
      }
      inner_cavity_2d();
    }
    front_corner_pair(0);
    front_corner_pair(width - cx);
  }
  if (r_bot > 0.2 && inner_r > r_bot + 0.05) {
    clip_gusset_floor(width - corner_radius - 0.5, depth - corner_radius - 0.5, corner_radius + 1, corner_radius + 1)
      solid_corner_gusset(width - corner_radius, depth - corner_radius, 0);
    clip_gusset_floor(0, depth - corner_radius - 0.5, corner_radius + 0.5, corner_radius + 1)
      solid_corner_gusset(corner_radius, depth - corner_radius, 90);
    clip_gusset_floor(0, 0, corner_radius + 0.5, corner_radius + 0.5)
      solid_corner_gusset(corner_radius, corner_radius, 180);
    clip_gusset_floor(width - corner_radius - 0.5, 0, corner_radius + 1, corner_radius + 0.5)
      solid_corner_gusset(width - corner_radius, corner_radius, 270);
  }
}
module divider_slab() {
  div_len = max(1, depth - back_wall - wall);
  div_pad = edge_frame ? rib * 0.5 : 0;
  rotate([90, 0, 90]) linear_extrude(wall) difference() {
    polygon([[0, 0], [div_len, 0], [div_len, floor], [div_len + wall_height*slope, height], [0, height]]);
    translate([0, floor]) wall_openings_2d(div_len, wall_height, slope, eff_overhang, pattern_seed + 97, [], 0, 1, 0, 0, 0, 0, div_pad, div_pad);
  }
}"#;

pub fn emit_panels_and_corners(p: &SkadisVoronoiBoxParams) -> String {
    let back_mod = match p.mount_system.as_str() {
        "skadis_dovetail" => emit_stripped_back_panel(true),
        "rail_dovetail" => emit_stripped_back_panel(false),
        _ => emit_generic_back_panel(p),
    };
    format!("{FRONT_AND_SIDE_PANELS}{back_mod}{CORNERS_AND_DIVIDER}")
}
