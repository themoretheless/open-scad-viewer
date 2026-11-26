import {
  emitMountVariables,
  emitRailMountModules,
  emitSkadisDovetailModules,
  emitSkadisIntegralHooks,
} from './mountScad'
import type { SkadisVoronoiBoxParams } from './schema'

function emitVoronoiFloorModule(p: SkadisVoronoiBoxParams): string {
  const hasSkadisStrips = p.mount_system === 'skadis_dovetail'
  const cavitySubtract = hasSkadisStrips ? `\n    if (eff_hook_count > 0) slot_strips_2d(0);` : ''
  const skadisObstacleLine = hasSkadisStrips ? `    if (eff_hook_count > 0) slot_strips_2d(floor_rib / 2);\n` : ''
  const uncoupledCore = `viewer_voronoi(min=[wall + floor_box_inset, wall + floor_box_inset], max=[width - wall - floor_box_inset, depth - wall - floor_box_inset], cell=eff_floor_cell, rib=floor_rib, pattern=floor_fill, seed=pattern_seed + 71, jitter=floor_jitter, overhang=0, gradient=stress_gradient, gradient_mode="radial", radius=(floor_frame && floor_clip_r > 0.1) ? 0 : eff_floor_radius, frame=0, max_sites=600, clip_out=floor_clips)`
  const coupledCore = `viewer_voronoi(min=[wall, wall], max=[width - wall, depth - wall], cell=eff_floor_cell, rib=floor_rib, pattern=floor_fill, seed=pattern_seed + 71, jitter=floor_jitter, overhang=0, gradient=stress_gradient, gradient_mode="radial", radius=eff_floor_radius, frame=0, max_sites=600, clip_out=floor_clips, couple_walls=couple_vec)`

  return `module floor_cavity_2d() {
  difference() {
    inner_cavity_2d();${cavitySubtract}
    if (dividers > 0) for (i = [1:dividers])
      translate([divider_margin + i*divider_step - wall/2, 0]) square([wall, depth]);
  }
}
module floor_obstacles_2d() {
  union() {
${skadisObstacleLine}    if (dividers > 0) for (i = [1:dividers])
      translate([divider_margin + i*divider_step - wall/2 - floor_rib/2, 0]) square([wall + floor_rib, depth]);
  }
}
module floor_open_domain_2d() {
  if (floor_rim_pad > 0.05) {
    difference() {
      offset(r = -floor_rim_pad, $fn = 32) inner_cavity_2d();
      if (has_floor_obstacles > 0) floor_obstacles_2d();
    }
  } else if (has_floor_obstacles > 0) {
    difference() { floor_cavity_2d(); floor_obstacles_2d(); }
  } else {
    floor_cavity_2d();
  }
}
module floor_lattice_raw_2d() {
  if (couple_floor > 0) {
    if (has_floor_obstacles > 0) {
      difference() {
        ${coupledCore};
        floor_obstacles_2d();
      }
    } else {
      ${coupledCore};
    }
  } else if (width - 2*(wall + floor_box_inset) > floor_rib * 1.6 && depth - 2*(wall + floor_box_inset) > floor_rib * 1.6) {
    if (floor_frame && floor_clip_r > 0.1) {
      offset(r = floor_clip_r, $fn = 12) offset(r = -floor_clip_r, $fn = 12) intersection() {
        floor_open_domain_2d();
        ${uncoupledCore};
      }
    } else {
      intersection() {
        floor_open_domain_2d();
        ${uncoupledCore};
      }
    }
  }
}
module floor_cutters_2d() {
  if (floor_fill == "circles") {
    na = max(0, floor((width - 4*wall - hole_diameter)/hole_pitch) + 1);
    nb = max(0, floor((depth - 4*wall - hole_diameter)/hole_pitch) + 1);
    if (na > 0 && nb > 0) intersection() {
      floor_open_domain_2d();
      union() for (i = [0:na-1]) for (j = [0:nb-1])
        translate([(width - (na-1)*hole_pitch)/2 + i*hole_pitch, (depth - (nb-1)*hole_pitch)/2 + j*hole_pitch]) circle(d = hole_diameter);
    }
  } else if (floor_fill != "solid") {
    floor_lattice_raw_2d();
  }
}
module floor_slab() {
  linear_extrude(floor) difference() {
    floor_cavity_2d();
    floor_cutters_2d();
  }
}`
}

function emitWallOpeningsHelper(): string {
  const wavePts = Array.from({ length: 17 }, (_, k) => {
    const t = -1 + k / 8
    const xf = +(0.5 * t).toFixed(5)
    const yf = +(0.5 * (1 + Math.cos(Math.PI * t))).toFixed(5)
    const xExpr = xf === 0 ? 'u_c' : xf > 0 ? `u_c + ${xf}*nw` : `u_c - ${-xf}*nw`
    const yExpr = yf === 0 ? 'top_v' : `top_v - ${yf}*nd`
    return `[${xExpr}, ${yExpr}]`
  }).join(', ')
  return `module apertures_circles(a, b, s) {
  na = max(0, floor((a - 2*wall - hole_diameter)/hole_pitch) + 1);
  nb = max(0, floor((b - wall - hole_diameter)/hole_pitch) + 1);
  tear_slope = max(0.35, min(1.5, abs(s) > 0 ? (tan(overhang_angle) - abs(s))*0.85 : tan(overhang_angle)/print_stretch*0.9));
  tear_apex = hole_diameter/(2*sin(atan(tear_slope)));
  if (na > 0 && nb > 0) intersection() {
    polygon([[0, 0], [a, 0], [a + max(0, b - wall)*s, max(0.1, b - wall)], [0, max(0.1, b - wall)]]);
    union() for (i = [0:na-1]) for (j = [0:nb-1])
      translate([(a - (na-1)*hole_pitch)/2 + i*hole_pitch, (max(0.1, b - wall) - (nb-1)*hole_pitch)/2 + j*hole_pitch])
        if (print_optimized) hull() { circle(d = hole_diameter); polygon([[0, tear_apex], [-hole_diameter*0.35, 0], [hole_diameter*0.35, 0]]); }
        else circle(d = hole_diameter);
  }
}
module wall_openings_2d(w, h, s, ovh, sd, keep = [], so = 0, sdir = 1, perim = 0, open_l = 0, open_r = 0, open_b = 0, pad_l = 0, pad_r = 0, notches = [], rib_val = 0) {
  eff_rib = rib_val > 0 ? rib_val : rib;
  x0_v = open_l > 0 ? 0 : max(pad_l, 0.4);
  x1_v = open_r > 0 ? w : w - max(pad_r, 0.4);
  y0_trab = open_b > 0 ? 0 : wall_bot_pad;
  y1_trab = max(y0_trab + 0.1, h - wall_top_pad);
  y0_rust = open_b > 0 ? 0 : max(0, wall_bot_pad - rib/2);
  y1_rust = max(y0_rust + 0.5, h - wall_top_pad + rib/2);
  y_cut_bot = open_b > 0 ? -(floor + 0.2) : 0;
  so_v = so + sdir * x0_v;
  if (wall_fill == "circles") {
    if (has_rim_notch > 0 && len(notches) > 0) difference() {
      apertures_circles(w, h, s);
      for (i = [0 : len(notches) - 1])
        if (notches[i][2] > 0.1 && notches[i][3] > 0.1)
          offset(r = notches[i][4], $fn = 20) rim_notch_cut_2d(notches[i][0], notches[i][1], notches[i][2], notches[i][3]);
    } else {
      apertures_circles(w, h, s);
    }
  } else if (wall_fill == "trabecular") {
    if (x1_v - x0_v > rib * 1.6 && (h - wall_top_pad) - y0_trab > rib * 1.6) intersection() {
      polygon([[-open_l, y_cut_bot], [w + open_r, y_cut_bot], [w + h*s + open_r, h], [-open_l, h]]);
      viewer_voronoi(min=[x0_v, y0_trab], max=[x1_v, max(0.5, h - wall_top_pad)], cell=eff_cell, rib=eff_rib, pattern="trabecular", seed=pattern_seed, jitter=voronoi_jitter, overhang=print_optimized ? ovh : 0, gradient=stress_gradient, gradient_mode="vertical", radius=eff_cell_radius, slope=s, frame=0, max_sites=600, keep_out=keep, notches=notches, seam_offset=so_v, seam_dir=sdir, perimeter=perim, open_left=open_l, open_right=open_r, open_bottom=open_b);
    }
  } else if (wall_fill != "solid") {
    if (x1_v - x0_v > rib * 1.6 && (h - wall_top_pad) - y0_trab > rib * 1.6) intersection() {
      polygon([[-open_l, y_cut_bot], [w + open_r, y_cut_bot], [w + h*s + open_r, h], [-open_l, h]]);
      viewer_voronoi(min=[x0_v, y0_rust], max=[x1_v, y1_rust], cell=eff_cell, rib=eff_rib, pattern=wall_fill, seed=perim > 0 ? pattern_seed : sd, jitter=voronoi_jitter, overhang=print_optimized ? ovh : 0, gradient=stress_gradient, gradient_mode="vertical", radius=eff_cell_radius, slope=s, frame=0, max_sites=600, keep_out=keep, notches=notches, seam_offset=so_v, seam_dir=sdir, perimeter=perim, open_left=open_l, open_right=open_r, open_bottom=open_b);
    }
  }
}
module gusset_profile_2d() {
  difference() {
    square([r_bot, floor + r_bot]);
    translate([r_bot, floor + r_bot]) circle(r = r_bot, $fn = 16);
  }
}
module wall_gusset_local(len) {
  if (r_bot > 0.2 && len > 0.05) {
    rotate([90, 0, 90]) linear_extrude(len) gusset_profile_2d();
  }
}
module clip_gusset_floor(bx, by, bw, bh) {
  if (edge_frame || floor_frame || wall_fill == "solid") {
    children(0);
  } else difference() {
    children(0);
    translate([0, 0, -0.1]) linear_extrude(floor + r_bot + 0.3)
      intersection() {
        translate([bx, by]) square([bw, bh]);
        offset(r = 0.005, $fn = 4) floor_cutters_2d();
      }
  }
}
module rim_notch_cut_2d(u_c, top_v, nw, nd) {
  polygon([[u_c - 0.5*nw, top_v + 2], ${wavePts}, [u_c + 0.5*nw, top_v + 2]]);
}
module front_rim_notches_2d(top_v) {
  for (k = [0:len(front_notches) - 1]) {
    if (front_notches[k][2] > 0.1 && front_notches[k][3] > 0.1)
      rim_notch_cut_2d(front_notches[k][0], top_v, front_notches[k][2], front_notches[k][3]);
  }
}`
}

function emitStrippedBackPanel(useSlotStrip2d: boolean): string {
  const solidSingle = useSlotStrip2d
    ? `linear_extrude(height) slot_strip_2d(first_s0, last_s1);`
    : `translate([first_s0, 0, 0]) cube([last_s1 - first_s0, back_wall, height]);`
  const solidPerHook = useSlotStrip2d
    ? `linear_extrude(height) slot_strip_2d(s0, s1);`
    : `translate([s0, 0, 0]) cube([s1 - s0, back_wall, height]);`
  const singleCutter = useSlotStrip2d
    ? `translate([hook_first_x + i*strip_step, 0, 0]) skadis_channel();`
    : `mount_socket_at(hook_first_x + i*strip_step);`
  const perHookCutter = useSlotStrip2d ? `translate([px, 0, 0]) skadis_channel();` : `mount_socket_at(px);`

  return `module back_bay(x0, x1, sd) {
  bay_w = x1 - x0;
  if (bay_w > 0.05) {
    so = (x0 >= s_origin_x - 1e-4) ? (x0 - cx - s_shift) : (perim_s + x0 - cx - s_shift);
    open_l = (x0 <= cx + 1e-4) ? open_bl_seam : 0;
    open_r = (x1 >= width - cx - 1e-4) ? open_seam : 0;
    pad_l = (x0 <= cx + 1e-4) ? wall_side_pad : floor_rib / 2;
    pad_r = (x1 >= width - cx - 1e-4) ? wall_side_pad : floor_rib / 2;
    if (r_out_bot > 0.2) {
      translate([x0, back_wall, 0]) rotate([90, 0, 0]) linear_extrude(back_wall) difference() {
        translate([0, r_out_bot]) square([bay_w, height - r_out_bot]);
        translate([0, floor]) wall_openings_2d(bay_w, wall_height, 0, eff_overhang, pattern_seed + sd, [], so, 1, perim_s, open_l, open_r, couple_floor, pad_l, pad_r);
      }
      intersection() {
        translate([x0, back_wall, 0]) mirror([0, 1, 0]) wall_outer_fillet_strip(bay_w, back_wall);
        translate([x0, back_wall, 0]) rotate([90, 0, 0]) linear_extrude(back_wall) difference() {
          square([bay_w, r_out_bot + 0.05]);
          translate([0, floor]) wall_openings_2d(bay_w, wall_height, 0, eff_overhang, pattern_seed + sd, [], so, 1, perim_s, open_l, open_r, couple_floor, pad_l, pad_r);
        }
      }
    } else {
      translate([x0, back_wall, 0]) rotate([90, 0, 0]) linear_extrude(back_wall) difference() {
        square([bay_w, height]);
        translate([0, floor]) wall_openings_2d(bay_w, wall_height, 0, eff_overhang, pattern_seed + sd, [], so, 1, perim_s, open_l, open_r, couple_floor, pad_l, pad_r);
      }
    }
    if (r_bot > 0.2 && (floor_frame || edge_frame || wall_fill == "solid"))
      clip_gusset_floor(x0 - 0.5, back_wall - 0.5, bay_w + 1, r_bot + 1)
        translate([x0, back_wall, 0])
          wall_gusset_local(bay_w);
  }
}
module back_outer_fillet_env(x0, len) {
  union() {
    translate([x0, slot_wall, 0]) mirror([0, 1, 0]) wall_outer_fillet_strip(len, slot_wall);
    translate([x0, 0, r_out_bot]) cube([len, slot_wall + 0.2, height - r_out_bot + 0.2]);
  }
}
module mount_column_merged() {
  if (last_s1 > first_s0 + 0.05) {
    if (r_out_bot > 0.2) {
      intersection() {
        back_outer_fillet_env(first_s0 - 0.1, last_s1 - first_s0 + 0.2);
        difference() {
          ${solidSingle}
          for (i = [0:eff_hook_count - 1])
            ${singleCutter}
        }
      }
    } else {
      difference() {
        ${solidSingle}
        for (i = [0:eff_hook_count - 1])
          ${singleCutter}
      }
    }
  }
}
module mount_column(s0, s1, px) {
  if (s1 > s0 + 0.05) {
    if (r_out_bot > 0.2) {
      intersection() {
        back_outer_fillet_env(s0 - 0.1, s1 - s0 + 0.2);
        difference() {
          ${solidPerHook}
          ${perHookCutter}
        }
      }
    } else {
      difference() {
        ${solidPerHook}
        ${perHookCutter}
      }
    }
  }
}
module back_panel() {
  if (eff_hook_count <= 0) {
    back_bay(cx, width - cx, 47);
  } else {
    back_bay(cx, first_s0, 47);
    if (strips_merged == 0 && eff_hook_count > 1) {
      for (i = [0:eff_hook_count - 2]) {
        s1_c = (i == 0) ? first_s1 : min(width - cx, hook_first_x + i*strip_step + strip_pad_r);
        s0_n = max(cx, hook_first_x + (i + 1)*strip_step - strip_pad_l);
        back_bay(s1_c, s0_n, 64 + i*17);
      }
    }
    back_bay(last_s1, width - cx, 64 + max(0, eff_hook_count - 1)*17);
    if (strips_merged > 0) {
      mount_column_merged();
    } else {
      for (i = [0:eff_hook_count - 1]) {
        px = hook_first_x + i * strip_step;
        s0 = (i == 0) ? first_s0 : max(cx, px - strip_pad_l);
        s1 = (i == eff_hook_count - 1) ? last_s1 : min(width - cx, px + strip_pad_r);
        mount_column(s0, s1, px);
      }
    }
  }
}`
}

function emitGenericBackPanel(p: SkadisVoronoiBoxParams): string {
  const keepRects =
    p.mount_system === 'skadis_integral'
      ? Array.from(
          { length: 8 },
          (_, k) =>
            `eff_hook_count > ${k} ? [hook_first_x + ${k}*hook_spacing_skadis - cx - 5, max(0, wall_height - skadis_top_offset - 15 - rib), hook_first_x + ${k}*hook_spacing_skadis - cx + 5, wall_height] : [0, 0, 0, 0]`,
        )
      : p.mount_system === 'rail_monolithic' || p.mount_system === 'rail_t_slot'
        ? Array.from(
            { length: 8 },
            (_, k) =>
              `eff_hook_count > ${k} ? [hook_first_x + ${k}*eff_hook_step - cx - hook_width/2 - rib - 2, max(0, wall_height - hook_drop - hook_thickness - rib - 2), hook_first_x + ${k}*eff_hook_step - cx + hook_width/2 + rib + 2, wall_height] : [0, 0, 0, 0]`,
          )
        : []
  const keepExpr = `[${keepRects.join(', ')}]`
  const tSlots2d =
    p.mount_system === 'rail_t_slot'
      ? `    slot_w = hook_width + 2*hook_tolerance;
    slot_h = max(hook_thickness*1.3, 3.6);
    slot_y = floor + max(wall + 1, wall_height - max(wall*1.2, hook_thickness*1.2) - slot_h);
    if (eff_hook_count > 0) for (i = [0:eff_hook_count - 1])
      translate([hook_first_x + i*eff_hook_step - cx - slot_w/2, slot_y]) square([slot_w, slot_h]);`
      : ''
  const panelGeom = `  translate([cx, back_wall, 0]) rotate([90, 0, 0]) linear_extrude(back_wall) difference() {
    square([max(0.5, width - 2*cx), height]);
    translate([0, floor]) wall_openings_2d(max(0.5, width - 2*cx), wall_height, 0, eff_overhang, pattern_seed + 47, ${keepExpr}, 0, 1, perim_s, open_bl_seam, open_seam, couple_floor, wall_side_pad, wall_side_pad);
${tSlots2d}
  }
  if (r_bot > 0.2)
    clip_gusset_floor(cx - 0.5, back_wall - 0.5, max(0.5, width - 2*cx) + 1, r_bot + 1)
      translate([cx, back_wall, 0])
        wall_gusset_local(max(0.5, width - 2*cx));`
  return `module back_panel() {
${panelGeom}
}`
}

function emitPanelsAndCorners(p: SkadisVoronoiBoxParams): string {
  const backMod =
    p.mount_system === 'skadis_dovetail'
      ? emitStrippedBackPanel(true)
      : p.mount_system === 'rail_dovetail'
        ? emitStrippedBackPanel(false)
        : emitGenericBackPanel(p)
  return `module wall_outer_fillet_strip(len, thick = wall) {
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
    union() {
      translate([cx, depth - wall, 0]) cube([span, wall, floor]);
      translate([cx, depth, floor]) multmatrix([[1,0,0,0],[0,1,slope,0],[0,0,1,0],[0,0,0,1]]) rotate([90, 0, 0])
        linear_extrude(wall) difference() {
          square([span, wall_height]);
          wall_openings_2d(span, wall_height, 0, front_overhang, pattern_seed, [], 2*span_x - s_shift + 2*corner_arc + side_span, -1, perim_s, 0, 0, 0, wall_side_pad, wall_side_pad, front_notches);
          if (has_rim_notch > 0) front_rim_notches_2d(wall_height);
        }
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
${backMod}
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
}`
}

function emitMountDerivedExpressions(mountSystem: SkadisVoronoiBoxParams['mount_system']): string[] {
  if (mountSystem === 'skadis_dovetail') {
    return [
      `board_pitch = 40 * 1;`,
      `hook_width_skadis = 4.4 * 1;`,
      `skadis_step_raw = board_pitch * skadis_spacing_steps;`,
      `skadis_side_margin = max(16, corner_radius + 9);`,
      `max_fit_hooks = max(2, min(8, floor((width - 2*skadis_side_margin) / skadis_step_raw) + 1));`,
      `eff_hook_count = hook_count > 0 ? min(8, max(2, hook_count)) : max_fit_hooks;`,
      `hook_spacing_skadis = eff_hook_count > 1 ? skadis_step_raw : 0;`,
      `hook_span_skadis = max(0, eff_hook_count - 1) * hook_spacing_skadis;`,
      `hook_first_x = (width - hook_span_skadis) / 2;`,
      `strip_step = hook_spacing_skadis;`,
      `strip_pad_l = 5 * 1;`,
      `strip_pad_r = 9 * 1;`,
      `strips_merged = (eff_hook_count <= 1 || strip_step <= strip_pad_l + strip_pad_r + 2) ? 1 : 0;`,
      `raw_first_s0 = max(cx, hook_first_x - strip_pad_l);`,
      `first_s0 = (raw_first_s0 - cx <= 2) ? cx : raw_first_s0;`,
      `hook_last_x = hook_first_x + max(0, eff_hook_count - 1) * strip_step;`,
      `raw_last_s1 = min(width - cx, hook_last_x + strip_pad_r);`,
      `last_s1 = ((width - cx) - raw_last_s1 <= 2) ? (width - cx) : raw_last_s1;`,
      `first_s1 = strips_merged > 0 ? last_s1 : min(width - cx, hook_first_x + strip_pad_r);`,
      `s_origin_x = eff_hook_count > 0 ? (first_s0 + first_s1) / 2 : cx;`,
      `s_shift = max(0, min(span_x, s_origin_x - cx));`,
    ]
  }
  if (mountSystem === 'skadis_integral') {
    return [
      `board_pitch = 40 * 1;`,
      `skadis_step_raw = board_pitch * skadis_spacing_steps;`,
      `skadis_side_margin = max(10, corner_radius + 6);`,
      `max_fit_hooks = max(1, min(8, floor((width - 2*skadis_side_margin) / skadis_step_raw) + 1));`,
      `eff_hook_count = hook_count > 0 ? min(8, max(2, hook_count)) : max_fit_hooks;`,
      `hook_spacing_skadis = eff_hook_count > 1 ? skadis_step_raw : 0;`,
      `hook_span_skadis = max(0, eff_hook_count - 1) * hook_spacing_skadis;`,
      `hook_first_x = (width - hook_span_skadis) / 2;`,
      `s_shift = 0 * 1;`,
    ]
  }
  if (mountSystem === 'rail_dovetail') {
    return [
      `eff_hook_count = hook_count > 0 ? min(8, hook_count) : max(2, min(8, floor(width / 90 + 0.5)));`,
      `hook_span_avail = width - 2*corner_radius;`,
      `hook_bessel_span = max(0, width - 2*max(corner_radius + hook_width/2, corner_radius + 0.2071*hook_span_avail));`,
      `eff_hook_step = hook_spacing > 0 ? hook_spacing : (eff_hook_count <= 1 ? 0 : (dividers == eff_hook_count ? divider_step : (hook_bessel_span >= (eff_hook_count - 1)*hook_width*1.15 ? hook_bessel_span/(eff_hook_count - 1) : hook_span_avail/(eff_hook_count + 1))));`,
      `hook_span_rail = max(0, eff_hook_count - 1) * eff_hook_step;`,
      `hook_first_x = (width - hook_span_rail) / 2;`,
      `strip_step = eff_hook_step;`,
      `strip_pad_l = hook_width/2 + hook_tolerance + max(2, wall);`,
      `strip_pad_r = strip_pad_l;`,
      `strips_merged = (eff_hook_count <= 1 || strip_step <= strip_pad_l + strip_pad_r + 2) ? 1 : 0;`,
      `raw_first_s0 = max(cx, hook_first_x - strip_pad_l);`,
      `first_s0 = (raw_first_s0 - cx <= 2) ? cx : raw_first_s0;`,
      `hook_last_x = hook_first_x + max(0, eff_hook_count - 1) * strip_step;`,
      `raw_last_s1 = min(width - cx, hook_last_x + strip_pad_r);`,
      `last_s1 = ((width - cx) - raw_last_s1 <= 2) ? (width - cx) : raw_last_s1;`,
      `first_s1 = strips_merged > 0 ? last_s1 : min(width - cx, hook_first_x + strip_pad_r);`,
      `s_origin_x = eff_hook_count > 0 ? (first_s0 + first_s1) / 2 : cx;`,
      `s_shift = max(0, min(span_x, s_origin_x - cx));`,
    ]
  }
  if (mountSystem === 'rail_monolithic' || mountSystem === 'rail_t_slot') {
    return [
      `eff_hook_count = hook_count > 0 ? min(8, hook_count) : max(2, min(8, floor(width / 90 + 0.5)));`,
      `hook_span_avail = width - 2*corner_radius;`,
      `hook_bessel_span = max(0, width - 2*max(corner_radius + hook_width/2, corner_radius + 0.2071*hook_span_avail));`,
      `eff_hook_step = hook_spacing > 0 ? hook_spacing : (eff_hook_count <= 1 ? 0 : (dividers == eff_hook_count ? divider_step : (hook_bessel_span >= (eff_hook_count - 1)*hook_width*1.15 ? hook_bessel_span/(eff_hook_count - 1) : hook_span_avail/(eff_hook_count + 1))));`,
      `hook_span_rail = max(0, eff_hook_count - 1) * eff_hook_step;`,
      `hook_first_x = (width - hook_span_rail) / 2;`,
      `s_shift = 0 * 1;`,
    ]
  }
  return [`eff_hook_count = 0 * 1;`, `s_shift = 0 * 1;`]
}

export function emitSkadisVoronoiScad(p: SkadisVoronoiBoxParams, locale: 'ru' | 'en' = 'ru'): string {
  const ru = locale === 'ru'
  const hasSkadisStrips = p.mount_system === 'skadis_dovetail'
  const wallFillValue = p.lattice_mode
  const bendComment =
    p.bend_radius > 0
      ? ru
        ? '// viewer_bend — расширение просмотрщика для цилиндрического изгиба сетки.'
        : '// viewer_bend is a viewer mesh extension.'
      : ''
  const header = [
    ru
      ? `// Генератор коробки SKÅDIS и решётки Вороного. Все размеры в мм.`
      : `// SKÅDIS & Voronoi Box Generator. Dimensions in mm.`,
    ru
      ? `// Единый движок Вороного и трабекулярной сетки (viewer_voronoi).`
      : `// Powered by unified Voronoi / trabecular lattice (viewer_voronoi).`,
    bendComment,
    `$fn = 48; // ${ru ? 'Число граней на дугах и скруглениях' : 'Curve tessellation segments for arcs and fillets'}`,
    `/* [Box dimensions] */`,
    `width = ${p.width}; // [50:0.2:300] ${ru ? 'Ширина коробки снаружи (X), мм' : 'Outer box width (X), mm'}`,
    `depth = ${p.depth}; // [30:1:200] ${ru ? 'Глубина коробки снаружи (Y), мм' : 'Outer box depth (Y), mm'}`,
    `height = ${p.height}; // [40:1:250] ${ru ? 'Высота коробки снаружи (Z), мм' : 'Outer box height (Z), mm'}`,
    `wall = ${p.wall}; // [1.2:0.2:6] ${ru ? 'Толщина всех вертикальных стенок, мм' : 'Wall thickness (all sides), mm'}`,
    `floor = ${p.floor}; // [1.2:0.2:8] ${ru ? 'Толщина дна, мм' : 'Floor thickness, mm'}`,
    `corner_radius = ${p.corner_radius}; // [0:0.5:20] ${ru ? 'Наружный радиус скругления углов, мм (0 — прямые углы)' : 'Outer vertical corner radius, mm (0 = sharp corners)'}`,
    `front_angle = ${p.front_angle}; // [-45:1:45] ${ru ? 'Наклон передней стенки наружу, °' : 'Front wall outward tilt, °'}`,
    `dividers = ${p.dividers}; // [0:1:8] ${ru ? 'Количество внутренних перегородок' : 'Number of internal dividers'}`,
    `bottom_fillet = ${p.bottom_fillet}; // ${ru ? 'Скругление стыка со дном: внутренняя галтель стенок и углов' : 'Bottom inner fillet: concave gusset along floor-to-wall and corner seams'}`,
    `edge_frame = ${p.edge_frame}; // ${ru ? 'Каркас стенок: сплошные перемычки по краям стенок и вертикальным углам' : 'Wall and corner frame: solid vertical corners and wall perimeter rims'}`,
    `/* [Inner liner] */`,
    `inner_liner = ${p.inner_liner}; // ${ru ? 'Сплошной съёмный вкладыш (внутренняя коробка внутри каркаса)' : 'Removable solid inner liner box inside the outer frame'}`,
    `liner_stackable = ${p.liner_stackable}; // ${ru ? 'Посадочная ступенька и гнездо для стыковки вкладышей стеком друг на друга (шаг 80 мм)' : 'Stackable stepped base and rim seat for nesting liner bins on top of each other (80 mm grid)'}`,
    `liner_tiers = ${p.liner_tiers}; // [1:1:4] ${ru ? 'Число ярусов вкладышей по высоте внутри коробки (1 — во всю высоту, 2–4 — стеком)' : 'Number of vertical stacked liner tiers inside the box (1 = full height, 2-4 = multi-tier stack)'}`,
    `liner_layout = "${p.liner_layout}"; // ["auto", "1", "1+1", "1+1+1", "1+2", "2+1"] ${ru ? 'Раскладка корзинок-вкладышей: auto — по отсекам, 1 — одна большая, 1+1 — две малые/половины, 1+1+1 — три малые, 1+2 — малая+средняя, 2+1 — средняя+малая' : 'Liner basket layout: auto = per compartment, 1 = single full, 1+1 = two halves, 1+1+1 = three small, 1+2 = small+medium, 2+1 = medium+small'}`,
    `liner_upper_layout = "${p.liner_upper_layout}"; // ["same", "1", "1+1", "1+1+1", "1+2", "2+1"] ${ru ? 'Раскладка верхних ярусов стека (при liner_tiers > 1): same — как нижний ярус, иначе своя модульная раскладка S/M/L' : 'Upper stack tier layout (when liner_tiers > 1): same = match base tier, or independent S/M/L modular layout'}`,
    `liner_wall = ${p.liner_wall}; // [0.6:0.1:4] ${ru ? 'Толщина стенок и дна сплошного вкладыша, мм' : 'Wall and floor thickness of the solid inner liner, mm'}`,
    `liner_clearance = ${p.liner_clearance}; // [0.1:0.05:1.5] ${ru ? 'Монтажный зазор вкладыша от стенок, дна и пазов, мм' : 'Fit clearance between inner liner and outer box, mm'}`,
    `liner_grip = "${p.liner_grip}"; // ["lip", "tabs_up", "tabs_in", "rim_notch", "none"] ${ru ? 'Захват для вынимания вкладыша: lip — бортик 45°, tabs_up — ушки вверх, tabs_in — ушки внутрь, rim_notch — выемки в корпусе, none — заподлицо' : 'Liner pull grip: lip = 45-deg rim lip, tabs_up = top pull tabs, tabs_in = inward finger tabs, rim_notch = outer rim cutouts, none = flush'}`,
    ...emitMountVariables(p, locale),
    `/* [Wall fill] */`,
    `wall_fill = "${wallFillValue}"; // ["trabecular", "voronoi", "honeycomb", "isogrid", "triangles", "grid", "circles", "solid"] ${ru ? 'Тип рисунка стенок' : 'Wall lattice pattern'}`,
    `print_optimized = ${p.print_optimized}; // ${ru ? 'Печать без поддержек: срезать своды ячеек по углу свеса' : 'Support-free upright FDM print: clip cell roofs to overhang angle'}`,
    `overhang_angle = ${p.overhang_angle}; // [15:1:65] ${ru ? 'Максимальный угол свеса от вертикали при print_optimized, °' : 'Maximum vertical overhang angle when print_optimized is true, °'}`,
    `cell_size = ${p.cell_size}; // [6:0.5:40] ${ru ? 'Базовый размер ячейки стенок, мм' : 'Wall lattice cell size, mm'}`,
    `cell_radius = ${p.cell_radius}; // [0:0.5:12] ${ru ? 'Радиус скругления внутренних углов ячеек стенок, мм' : 'Wall cell inner corner fillet radius, mm'}`,
    `rib = ${p.rib}; // [1:0.2:8] ${ru ? 'Толщина перемычек сетки стенок, мм' : 'Wall lattice rib thickness, mm'}`,
    `voronoi_jitter = ${p.voronoi_jitter}; // [0:0.05:1] ${ru ? 'Нерегулярность ячеек Вороного на стенках (0 — ровные, 1 — органика)' : 'Wall Voronoi jitter irregularity (0 = regular, 1 = organic)'}`,
    `stress_gradient = ${p.stress_gradient}; // [0:0.1:2] ${ru ? 'Градиент усиления перемычек к основанию (сопромат)' : 'Structural stress gradient thickening ribs near base'}`,
    `mesh_density = ${p.mesh_density}; // [0.5:0.1:2] ${ru ? 'Множитель плотности сетки (>1 — мельче ячейки)' : 'Lattice density multiplier (>1 = finer cells)'}`,
    `pattern_seed = ${p.pattern_seed}; // [1:1:1000] ${ru ? 'Случайное зерно генерации рисунка' : 'Random seed for lattice pattern generation'}`,
    `/* [Floor fill] */`,
    `floor_fill = "${p.floor_lattice_mode}"; // ["trabecular", "voronoi", "honeycomb", "isogrid", "triangles", "grid", "circles", "solid"] ${ru ? 'Тип рисунка дна' : 'Floor lattice pattern'}`,
    `floor_frame = ${p.floor_frame}; // ${ru ? 'Каркас дна: сплошные перемычки (рамка) по всему периметру дна' : 'Floor perimeter frame: solid border ribs around the floor cavity'}`,
    `floor_cell_size = ${p.floor_cell_size}; // [6:0.5:40] ${ru ? 'Базовый размер ячейки дна, мм' : 'Floor lattice cell size, mm'}`,
    `floor_cell_radius = ${p.floor_cell_radius}; // [0:0.5:12] ${ru ? 'Радиус скругления углов ячеек дна, мм' : 'Floor cell corner fillet radius, mm'}`,
    `floor_rib = ${p.floor_rib}; // [1:0.2:8] ${ru ? 'Толщина перемычек сетки дна, мм' : 'Floor lattice rib thickness, mm'}`,
    `floor_jitter = ${p.floor_jitter}; // [0:0.05:1] ${ru ? 'Нерегулярность ячеек Вороного на дне (0–1)' : 'Floor Voronoi jitter irregularity (0-1)'}`,
    `hole_diameter = ${p.hole_diameter}; // [2:0.5:20] ${ru ? 'Диаметр круглых отверстий (при режиме circles), мм' : 'Circular perforation hole diameter (circles mode), mm'}`,
    `hole_pitch = ${p.hole_pitch}; // [4:0.5:40] ${ru ? 'Шаг круглых отверстий (при режиме circles), мм' : 'Circular hole spacing pitch (circles mode), mm'}`,
    `/* [Arc bend] */`,
    `bend_radius = ${p.bend_radius}; // ${ru ? 'Радиус изгиба коробки по дуге, мм (0 — прямая коробка; не для SKÅDIS)' : 'Arc bend radius, mm (0 = straight box; non-SKÅDIS only)'}`,
    `bend_reverse = ${p.bend_reverse}; // ${ru ? 'Направление изгиба: true — вогнуть внутрь, false — наружу' : 'Invert arc bend direction (concave vs convex)'}`,
    `bend_segments = ${p.bend_segments}; // ${ru ? 'Число сегментов дискретизации дуги при изгибе' : 'Arc bend mesh tessellation segments'}`,
  ]
    .filter(Boolean)
    .join('\n')

  const skadisClipSlots = hasSkadisStrips
    ? [
        `(eff_hook_count >= 1 && first_s1 > first_s0 + 0.05) ? [first_s0 - floor_rib/2, 0, first_s1 + floor_rib/2, slot_wall + floor_rib/2] : [0, 0, 0, 0]`,
        ...Array.from({ length: 7 }, (_, idx) => {
          const k = idx + 1
          return `(strips_merged == 0 && eff_hook_count > ${k} && (${k} == eff_hook_count - 1 ? last_s1 : min(width - cx, hook_first_x + ${k}*strip_step + strip_pad_r)) > max(cx, hook_first_x + ${k}*strip_step - strip_pad_l) + 0.05) ? [max(cx, hook_first_x + ${k}*strip_step - strip_pad_l) - floor_rib/2, 0, (${k} == eff_hook_count - 1 ? last_s1 : min(width - cx, hook_first_x + ${k}*strip_step + strip_pad_r)) + floor_rib/2, slot_wall + floor_rib/2] : [0, 0, 0, 0]`
        }),
      ]
    : []
  const dividerClipSlots = Array.from({ length: 8 }, (_, idx) => {
    const d = idx + 1
    return `dividers >= ${d} ? [divider_margin + ${d}*divider_step - wall/2 - floor_rib/2, 0, divider_margin + ${d}*divider_step + wall/2 + floor_rib/2, depth] : [0, 0, 0, 0]`
  })
  const floorClipsExpr = `[${[...skadisClipSlots, ...dividerClipSlots].join(', ')}]`

  const derived = [
    `slope = tan(front_angle);`,
    `wall_height = height - floor;`,
    `back_wall = wall + 0;`,
    hasSkadisStrips ? `slot_wall = max(wall, skadis_back_thickness);` : `slot_wall = wall + 0;`,
    `inner_r = max(0, corner_radius - wall);`,
    `cx = corner_radius > 0 ? max(wall, corner_radius) : wall;`,
    `cy_back = corner_radius > 0 ? max(wall, corner_radius) : wall;`,
    `cy_front = corner_radius > 0 ? max(wall, corner_radius) : wall;`,
    `side_span = depth - cy_back - cy_front;`,
    `use_bent_corners = !edge_frame && (corner_radius >= wall + 1.2) && (abs(slope) < 1e-6) && (bend_radius == 0) && (wall_fill != "solid") && (wall_fill != "circles");`,
    `open_seam = !edge_frame && (use_bent_corners || corner_radius == 0) && (abs(slope) < 1e-6) && (wall_fill != "solid") && (wall_fill != "circles") ? 1 : 0;`,
    `corner_arc = use_bent_corners ? corner_radius * PI / 2 : (corner_radius > 0 ? max(0, corner_radius - wall) * PI / 2 : 0);`,
    `span_x = max(0.5, width - 2*cx);`,
    `perim_s = 2*span_x + 2*side_span + 4*corner_arc;`,
    `divider_margin = max(wall, corner_radius);`,
    `divider_step = (width - 2*divider_margin)/(dividers + 1);`,
    ...emitMountDerivedExpressions(p.mount_system),
    `open_bl_seam = (s_shift > 0 || wall_fill == "trabecular") ? open_seam : 0;`,
    `eff_cell = max(rib*2.1, cell_size/mesh_density);`,
    `eff_floor_cell = max(floor_rib*2.1, floor_cell_size/mesh_density, sqrt((width * depth) / 420));`,
    `print_stretch = bend_radius > 0 ? max(1, 1 + (bend_reverse ? 0 : depth + wall_height*max(0, slope))/bend_radius) : 1;`,
    `eff_overhang = print_optimized ? max(10, atan(tan(overhang_angle)/print_stretch)) : 0;`,
    `front_overhang = print_optimized ? max(10, atan(sqrt(max(0.01, tan(overhang_angle)*tan(overhang_angle) - slope*slope))/print_stretch)) : 0;`,
    `eff_cell_radius = min(cell_radius, eff_cell * 0.48);`,
    `eff_floor_radius = min(floor_cell_radius, eff_floor_cell * 0.48);`,
    `couple_floor = !edge_frame && !floor_frame && (floor_fill == wall_fill) && (abs(eff_floor_cell - eff_cell) < 0.05) && (abs(slope) < 1e-6) && (bend_radius == 0) && (wall_fill != "solid") && (wall_fill != "circles") ? 1 : 0;`,
    `couple_vec = couple_floor > 0 ? [perim_s, s_shift, span_x, side_span, corner_arc, inner_r, cx, cy_back, cy_front, print_optimized ? eff_overhang : 0, eff_cell, rib, voronoi_jitter, pattern_seed, max(0.5, wall_height - wall)] : [];`,
    `raw_r_bot = inner_r > 0 ? min(2.8, inner_r - 0.35) : min(2.8, max(wall, rib));`,
    `r_bot = (bottom_fillet && (couple_floor > 0 || edge_frame || floor_frame || wall_fill == "solid") && abs(slope) < 1e-6 && bend_radius == 0 && raw_r_bot > 0.2) ? raw_r_bot : 0;`,
    `r_out_bot = (bottom_fillet && abs(slope) < 1e-6 && bend_radius == 0) ? min(0.8, floor * 0.4, wall * 0.3) : 0;`,
    `wall_top_pad = edge_frame ? max(wall, rib) : wall;`,
    `wall_bot_pad = edge_frame ? (r_bot + max(wall, rib)) : ((floor_frame && r_bot > 0.2) ? (r_bot + 0.4) : 0);`,
    `wall_side_pad = edge_frame ? max(rib * 0.5, wall + rib - cx) : 0;`,
    `floor_rim_pad = floor_frame ? (r_bot + max(wall, floor_rib)) : ((r_bot > 0.2 && couple_floor == 0) ? (r_bot + 0.2) : 0);`,
    `floor_box_inset = floor_frame ? max(0, floor_rim_pad - floor_rib * 0.45) : 0;`,
    `floor_clip_r = min(eff_floor_radius, floor_rib * 0.4);`,
    `has_floor_obstacles = (${hasSkadisStrips ? 'eff_hook_count > 0 || dividers > 0' : 'dividers > 0'}) ? 1 : 0;`,
    `floor_clips = ${floorClipsExpr};`,
    `eff_liner_tiers = max(1, min(4, floor(liner_tiers + 0.5)));`,
    `eff_stackable = (liner_stackable || eff_liner_tiers > 1) ? 1 : 0;`,
    `eff_upper_layout = (dividers > 0 || liner_upper_layout == "same") ? liner_layout : liner_upper_layout;`,
    `is_mod_liner = (liner_layout != "auto") ? 1 : 0;`,
    `liner_count = (liner_layout == "1+1+1") ? 3 : ((liner_layout == "1+1" || liner_layout == "1+2" || liner_layout == "2+1") ? 2 : ((liner_layout == "1") ? 1 : (dividers + 1)));`,
    `upper_liner_count = (eff_upper_layout == "1+1+1") ? 3 : ((eff_upper_layout == "1+1" || eff_upper_layout == "1+2" || eff_upper_layout == "2+1") ? 2 : ((eff_upper_layout == "1") ? 1 : (dividers + 1)));`,
    `cav_w = width - 2*wall;`,
    `liner_total_h = max(liner_wall + 2, wall_height - liner_clearance);`,
    `liner_front_inset = slope < 0 ? (-wall_height * slope) : 0;`,
    `liner_comp_w_base = (liner_layout != "auto") ? ((liner_layout == "1+1+1" || liner_layout == "1+2" || liner_layout == "2+1") ? (cav_w / 3) : ((liner_layout == "1+1") ? (cav_w / 2) : ((cav_w >= 210) ? (cav_w / 3) : ((cav_w >= 135) ? (cav_w / 2) : cav_w)))) : (dividers > 0 ? (divider_step - wall) : cav_w);`,
    `liner_comp_w_up = (eff_liner_tiers > 1 && eff_upper_layout != "auto") ? ((eff_upper_layout == "1+1+1" || eff_upper_layout == "1+2" || eff_upper_layout == "2+1") ? (cav_w / 3) : ((eff_upper_layout == "1+1") ? (cav_w / 2) : ((cav_w >= 210) ? (cav_w / 3) : ((cav_w >= 135) ? (cav_w / 2) : cav_w)))) : liner_comp_w_base;`,
    `liner_comp_w = min(liner_comp_w_base, liner_comp_w_up);`,
    `liner_comp_d = (${hasSkadisStrips ? 'eff_hook_count > 0' : '0 > 1'}) ? max(1, depth - wall - slot_wall - liner_front_inset) : (depth - 2*wall - liner_front_inset);`,
    `liner_max_bevel = max(0, min(liner_comp_w, liner_comp_d) / 2 - liner_clearance - liner_wall - 0.6);`,
    `est_tier_h = liner_total_h / eff_liner_tiers;`,
    `can_stack_profile = (eff_stackable > 0 && liner_max_bevel > liner_wall + 0.35 && est_tier_h > liner_wall + 6) ? 1 : 0;`,
    `stack_fit = min(0.4, max(0.1, liner_clearance * 0.85));`,
    `stack_s_in = can_stack_profile > 0 ? min(liner_wall + stack_fit, liner_max_bevel - 0.25) : 0;`,
    `raw_fillet_bevel = (r_bot > 0.2 && r_bot > liner_clearance - 0.1) ? min(liner_max_bevel, max(0, r_bot - liner_clearance + 0.1)) : 0;`,
    `stack_b_lead = can_stack_profile > 0 ? min(max(0.6, raw_fillet_bevel - stack_s_in), max(0, liner_max_bevel - stack_s_in)) : 0;`,
    `stack_dz_lead = 1.15 * stack_b_lead;`,
    `stack_h_vert = can_stack_profile > 0 ? min(0.85, max(0.4, (est_tier_h - liner_wall) * 0.08)) : 0;`,
    `stack_h_foot = stack_dz_lead + stack_h_vert;`,
    `stack_dz_ramp = 1.15 * stack_s_in;`,
    `stack_z_perim = stack_h_foot + stack_dz_ramp;`,
    `stack_c_seat = can_stack_profile > 0 ? min(0.4 * liner_wall, 0.55) : 0;`,
    `stack_dz_seat = 1.15 * stack_c_seat;`,
    `stack_z_gap = 0.2 * 1;`,
    `liner_nest_depth = can_stack_profile > 0 ? (stack_h_foot + 1.15 * max(0, stack_s_in - liner_wall + stack_c_seat)) : 0;`,
    `liner_base_h = (eff_liner_tiers > 1) ? max(liner_wall + 2, (liner_total_h + (eff_liner_tiers - 1) * max(0, liner_nest_depth - stack_z_gap)) / eff_liner_tiers) : liner_total_h;`,
    `liner_tier_step = max(liner_wall + 1, liner_base_h - max(0, liner_nest_depth - stack_z_gap));`,
    `liner_lip_out = min(wall + 0.6, 3.4);`,
    `liner_lip_z0 = liner_base_h + 0.2;`,
    `liner_lip_band = 1.0 * 1;`,
    `liner_lip_dz = (is_mod_liner > 0) ? (liner_lip_out + 0.2) : (liner_lip_out + 0.15);`,
    `liner_tab_up_h = 6.0 * 1;`,
    `liner_height = (liner_grip == "lip") ? (liner_lip_z0 + liner_lip_dz + liner_lip_band) : ((liner_grip == "tabs_up") ? (liner_base_h + liner_tab_up_h) : liner_base_h);`,
    `liner_bevel = (can_stack_profile == 0 && r_bot > 0.2 && liner_base_h > r_bot + 1.5 && r_bot > liner_clearance - 0.1) ? min(liner_base_h * 0.35, liner_max_bevel, max(0, r_bot - liner_clearance + 0.1)) : 0;`,
    `has_rim_notch = (wall_height >= 24) ? 1 : 0;`,
    `notch_pad = rib;`,
    `nd_front = min(6.5, wall_height * 0.18);`,
    `notch_top_lay = (eff_liner_tiers > 1) ? eff_upper_layout : liner_layout;`,
    `notch_unit_bays = (dividers > 0) ? (dividers + 1) : ((notch_top_lay == "1+1+1" || notch_top_lay == "1+2" || notch_top_lay == "2+1") ? 3 : ((notch_top_lay == "1+1") ? 2 : max(1, min(8, floor((cav_w + 20) / 80)))));`,
    `notch_bay_w = cav_w / notch_unit_bays;`,
    `front_notches = [${Array.from({ length: 9 }, (_, k) => {
      const divX0 = k === 0 ? 'cx' : `max(cx, divider_margin + ${k}*divider_step + wall/2)`
      const divX1 = `((dividers <= ${k}) ? (width - cx) : min(width - cx, divider_margin + ${k + 1}*divider_step - wall/2))`
      const modXc = `(wall + (${k} + 0.5) * notch_bay_w)`
      const modAhw = `min(${modXc} - max(cx, wall + ${k}*notch_bay_w), min(width - cx, wall + ${k + 1}*notch_bay_w) - ${modXc})`
      const xc = `(dividers > 0 ? ((${divX0} + ${divX1}) / 2) : ${modXc})`
      const span = `(dividers > 0 ? (${divX1} - ${divX0}) : (2 * ${modAhw}))`
      const rawNw = `(dividers > 0 ? ((${divX1} - ${divX0}) * 0.34) : (notch_bay_w * 0.26))`
      const nwf = `min(20, max(11, ${rawNw}))`
      const active = `(dividers > 0 ? (${k} <= dividers) : (${k} < notch_unit_bays))`
      return `(has_rim_notch > 0 && ${active} && ${span} > ${nwf} + 4) ? [${xc} - cx, wall_height, ${nwf}, nd_front, notch_pad] : [0, 0, 0, 0, 0]`
    }).join(', ')}];`,
    `top_span_side = max(1, side_span + wall_height * min(0, slope));`,
    `nw_side = min(18, max(11, top_span_side * 0.30));`,
    `nd_side = min(6.5, wall_height * 0.18);`,
    `side_notches = (has_rim_notch > 0 && top_span_side > nw_side + 4) ? [[top_span_side / 2, wall_height, nw_side, nd_side, notch_pad]] : [];`,
  ].join('\n')

  const strip2dHelper = hasSkadisStrips
    ? `\nmodule slot_strip_2d(s0, s1) {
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
}`
    : ''

  const rrHelper = `module rr(w, d, r) {
  if (r > 0) {
    cr = min(r, w/2 - 0.05, d/2 - 0.05);
    hull() for (x = [cr, w - cr]) for (y = [cr, d - cr]) translate([x, y]) circle(r = cr, $fn = 64);
  } else square([w, d]);
}
module inner_cavity_2d() {
  translate([wall, wall]) rr(width - 2*wall, depth - 2*wall, inner_r);
}${strip2dHelper}`

  const floorMod = emitVoronoiFloorModule(p)
  const linerStripHelper = hasSkadisStrips
    ? `module liner_strip_box_2d(s0, s1, pad = 0) {
  sx0 = (s0 <= cx + liner_clearance + liner_wall + 1.5) ? -4 : s0;
  sx1 = (s1 >= width - cx - liner_clearance - liner_wall - 1.5) ? (width + 4) : s1;
  sw = sx1 - sx0;
  br_base = min(2, max(0, slot_wall - wall), sw/2 - 0.1);
  br = br_base + pad;
  w_p = sw + 2 * pad;
  d_p = slot_wall + 4 + 2 * pad;
  translate([sx0 - pad, -4 - pad])
    if (br > 0.1)
      hull() for (x = [br, max(br + 0.05, w_p - br)]) for (y = [br, max(br + 0.05, d_p - br)])
        translate([x, y]) circle(r = br, $fn = 12);
    else square([w_p, d_p]);
}
module liner_strip_cut_one(s0, s1) {
  if (can_stack_profile > 0) {
    b_strip = min(stack_b_lead, 0.75);
    z1 = 1.15 * b_strip + 0.03;
    z2 = stack_h_foot + 0.03;
    z3 = stack_z_perim + 0.03;
    union() {
      hull() {
        translate([0, 0, -0.5])
          linear_extrude(0.53)
            liner_strip_box_2d(s0, s1, liner_clearance + stack_s_in + b_strip);
        translate([0, 0, z1])
          linear_extrude(max(0.2, z2 - z1))
            liner_strip_box_2d(s0, s1, liner_clearance + stack_s_in);
      }
      hull() {
        translate([0, 0, z2 - 0.12])
          linear_extrude(0.12)
            liner_strip_box_2d(s0, s1, liner_clearance + stack_s_in);
        translate([0, 0, z3])
          linear_extrude(max(0.5, liner_height + 3 - z3))
            liner_strip_box_2d(s0, s1, liner_clearance);
      }
    }
  } else {
    translate([0, 0, -1])
      linear_extrude(liner_height + 4)
        liner_strip_box_2d(s0, s1, liner_clearance);
  }
}
module liner_strips_outer_cut() {
  if (eff_hook_count > 0) union() {
    if (strips_merged > 0) {
      if (last_s1 > first_s0 + 0.05) liner_strip_cut_one(first_s0, last_s1);
    } else {
      for (i = [0:eff_hook_count - 1]) {
        px = hook_first_x + i * strip_step;
        s0 = (i == 0) ? first_s0 : max(cx, px - strip_pad_l);
        s1 = (i == eff_hook_count - 1) ? last_s1 : min(width - cx, px + strip_pad_r);
        if (s1 > s0 + 0.05) liner_strip_cut_one(s0, s1);
      }
    }
  }
}
module liner_strip_keep_one(s0, s1, eff_grip = liner_grip) {
  if (can_stack_profile > 0) {
    b_strip = min(stack_b_lead, 0.75);
    dz_k = 0.38 * liner_wall;
    zk1 = 1.15 * b_strip + 0.03 + dz_k;
    zk2 = stack_h_foot + 0.03 + dz_k;
    zk3 = stack_z_perim + 0.03 + dz_k;
    z_seat_lo = liner_base_h - stack_dz_seat - 0.03;
    union() {
      hull() {
        linear_extrude(0.06)
          liner_strip_box_2d(s0, s1, liner_clearance + liner_wall + stack_s_in + b_strip);
        translate([0, 0, zk1])
          linear_extrude(max(0.2, zk2 - zk1))
            liner_strip_box_2d(s0, s1, liner_clearance + liner_wall + stack_s_in);
      }
      if (eff_grip != "lip" && stack_c_seat > 0.02 && z_seat_lo > zk3 + 0.6) {
        hull() {
          translate([0, 0, zk2 - 0.12])
            linear_extrude(0.12)
              liner_strip_box_2d(s0, s1, liner_clearance + liner_wall + stack_s_in);
          translate([0, 0, zk3])
            linear_extrude(z_seat_lo - zk3)
              liner_strip_box_2d(s0, s1, liner_clearance + liner_wall);
        }
        hull() {
          translate([0, 0, z_seat_lo - 0.15])
            linear_extrude(0.15)
              liner_strip_box_2d(s0, s1, liner_clearance + liner_wall);
          translate([0, 0, liner_base_h + stack_dz_seat + 0.03])
            linear_extrude(liner_tab_up_h + 4)
              liner_strip_box_2d(s0, s1, max(0.05, liner_clearance + liner_wall - 2 * stack_c_seat));
        }
      } else {
        hull() {
          translate([0, 0, zk2 - 0.12])
            linear_extrude(0.12)
              liner_strip_box_2d(s0, s1, liner_clearance + liner_wall + stack_s_in);
          translate([0, 0, zk3])
            linear_extrude(max(0.5, liner_height + 4 - zk3))
              liner_strip_box_2d(s0, s1, liner_clearance + liner_wall);
        }
      }
    }
  } else {
    linear_extrude(liner_height + 4)
      liner_strip_box_2d(s0, s1, liner_clearance + liner_wall);
  }
}
module liner_strips_inner_keep(eff_grip = liner_grip) {
  if (eff_hook_count > 0) union() {
    if (strips_merged > 0) {
      if (last_s1 > first_s0 + 0.05) liner_strip_keep_one(first_s0, last_s1, eff_grip);
    } else {
      for (i = [0:eff_hook_count - 1]) {
        px = hook_first_x + i * strip_step;
        s0 = (i == 0) ? first_s0 : max(cx, px - strip_pad_l);
        s1 = (i == eff_hook_count - 1) ? last_s1 : min(width - cx, px + strip_pad_r);
        if (s1 > s0 + 0.05) liner_strip_keep_one(s0, s1, eff_grip);
      }
    }
  }
}
`
    : ''
  const linerBodyMod = hasSkadisStrips
    ? `module inner_liner(k = 0, t = 0) {
  lay = (t > 0) ? eff_upper_layout : liner_layout;
  is_top_tier = (t >= eff_liner_tiers - 1) ? 1 : 0;
  eff_grip = (is_top_tier > 0 || (liner_grip != "lip" && liner_grip != "tabs_up")) ? liner_grip : "none";
  difference() {
    if (eff_hook_count > 0) {
      difference() {
        liner_hull_outer(k, lay, eff_grip);
        liner_strips_outer_cut();
      }
    } else {
      liner_hull_outer(k, lay, eff_grip);
    }
    if (eff_grip == "tabs_up") liner_tabs_up_trim(k);
    if (eff_hook_count > 0 || eff_grip == "tabs_in") {
      difference() {
        liner_hull_inner(k, lay, eff_grip);
        if (eff_hook_count > 0) liner_strips_inner_keep(eff_grip);
        if (eff_grip == "tabs_in") liner_tabs_in_keep(k, lay);
      }
    } else {
      liner_hull_inner(k, lay, eff_grip);
    }
  }
}`
    : `module inner_liner(k = 0, t = 0) {
  lay = (t > 0) ? eff_upper_layout : liner_layout;
  is_top_tier = (t >= eff_liner_tiers - 1) ? 1 : 0;
  eff_grip = (is_top_tier > 0 || (liner_grip != "lip" && liner_grip != "tabs_up")) ? liner_grip : "none";
  difference() {
    liner_hull_outer(k, lay, eff_grip);
    if (eff_grip == "tabs_up") liner_tabs_up_trim(k);
    if (eff_grip == "tabs_in") {
      difference() {
        liner_hull_inner(k, lay, eff_grip);
        liner_tabs_in_keep(k, lay);
      }
    } else {
      liner_hull_inner(k, lay, eff_grip);
    }
  }
}`
  const linerMod = `module liner_convex_domain_2d(k = 0, lay = liner_layout) {
  if (lay != "auto") {
    xm0 = (lay == "1+1+1") ? (wall + min(2, k) * cav_w / 3)
        : ((lay == "1+1") ? (wall + min(1, k) * cav_w / 2)
        : ((lay == "1+2") ? (k == 0 ? wall : (wall + cav_w / 3))
        : ((lay == "2+1") ? (k == 0 ? wall : (wall + 2 * cav_w / 3))
        : wall)));
    xm1 = (lay == "1+1+1") ? (k == 0 ? (wall + cav_w / 3) : (k == 1 ? (wall + 2 * cav_w / 3) : (width - wall)))
        : ((lay == "1+1") ? (k == 0 ? (wall + cav_w / 2) : (width - wall))
        : ((lay == "1+2") ? (k == 0 ? (wall + cav_w / 3) : (width - wall))
        : ((lay == "2+1") ? (k == 0 ? (wall + 2 * cav_w / 3) : (width - wall))
        : (width - wall))));
    mw = max(0.2, xm1 - xm0);
    md = max(0.2, depth - 2*wall - liner_front_inset);
    raw_u = (lay == "1+2") ? (k == 1 ? 2 : 1)
          : ((lay == "2+1") ? (k == 0 ? 2 : 1)
          : ((lay == "1") ? ((cav_w >= 210) ? 3 : ((cav_w >= 135) ? 2 : 1)) : 1));
    mcr = min(max(inner_r, 2.2), (mw / raw_u)/2 - 0.05, md/2 - 0.05);
    translate([xm0, wall])
      if (mcr > 0.1)
        hull() for (x = [mcr, mw - mcr]) for (y = [mcr, md - mcr]) translate([x, y]) circle(r = mcr, $fn = 24);
      else
        square([mw, md]);
  } else {
    x0_c = (dividers <= 0 || k <= 0) ? 0 : (divider_margin + k*divider_step + wall/2);
    x1_c = (dividers <= 0 || k >= dividers) ? width : (divider_margin + (k + 1)*divider_step - wall/2);
    y1_c = liner_front_inset > 0 ? max(0.1, depth - wall - liner_front_inset) : depth;
    w_cav = width - 2*wall;
    d_cav = depth - 2*wall;
    intersection() {
      translate([wall, wall])
        if (inner_r > 0) {
          cr_l = min(inner_r, w_cav/2 - 0.05, d_cav/2 - 0.05);
          hull() for (x = [cr_l, w_cav - cr_l]) for (y = [cr_l, d_cav - cr_l]) translate([x, y]) circle(r = cr_l, $fn = 16);
        } else square([w_cav, d_cav]);
      translate([x0_c, 0]) square([max(0.1, x1_c - x0_c), y1_c]);
    }
  }
}
module liner_mod_split_prism(x_split, md, mcr, g_half, b_lead, dz_lead, h_foot, z_lift) {
  y_front = wall + md;
  dz_l = max(0.05, dz_lead - 0.03);
  hf = max(dz_l + 0.2, h_foot);
  z_mid_top = hf + 1.15 * g_half + z_lift;
  d_ext = 1.08 * mcr;
  r_dia = g_half + d_ext;
  y_off = 1.6 * 1;
  z_dia_top = hf + 0.85 * r_dia + z_lift;
  union() {
    translate([0, depth + 2, 0]) rotate([90, 0, 0]) linear_extrude(depth + 4)
      polygon([
        [x_split - g_half - b_lead, -1],
        [x_split + g_half + b_lead, -1],
        [x_split + g_half + b_lead, -0.03],
        [x_split + g_half, dz_l],
        [x_split + g_half, hf + z_lift],
        [x_split, z_mid_top],
        [x_split - g_half, hf + z_lift],
        [x_split - g_half, dz_l],
        [x_split - g_half - b_lead, -0.03]
      ]);
    if (mcr > 0.5) {
      for (yc = [wall - y_off, y_front + y_off])
        translate([x_split, yc, 0])
          rotate_extrude($fn = 4)
            polygon([
              [0, -1],
              [r_dia + b_lead, -1],
              [r_dia + b_lead, -0.03],
              [r_dia, dz_l],
              [r_dia, hf + z_lift],
              [0, z_dia_top]
            ]);
    }
  }
}
module liner_lip_outer_2d(k = 0, lay = liner_layout) {
  if (lay != "auto") {
    hull() {
      offset(r = -liner_clearance, $fn = 24) liner_convex_domain_2d(k, lay);
      translate([0, liner_lip_out]) offset(r = -liner_clearance, $fn = 24) liner_convex_domain_2d(k, lay);
    }
  } else {
    xl_lip = (dividers <= 0 || k <= 0) ? (-liner_lip_out - 2) : (divider_margin + k*divider_step + 0.15);
    xr_lip = (dividers <= 0 || k >= dividers) ? (width + liner_lip_out + 2) : (divider_margin + (k + 1)*divider_step - 0.15);
    yb_lip = wall + liner_clearance;
    intersection() {
      offset(r = liner_lip_out, $fn = 16)
        offset(r = -liner_clearance, $fn = 16) liner_convex_domain_2d(k, lay);
      translate([xl_lip, yb_lip]) square([max(0.1, xr_lip - xl_lip), depth + liner_lip_out + 4]);
    }
  }
}
module liner_lip_inner_2d(k = 0, lay = liner_layout) {
  if (lay != "auto") {
    hull() {
      offset(r = -(liner_clearance + liner_wall), $fn = 24) liner_convex_domain_2d(k, lay);
      translate([0, liner_lip_out]) offset(r = -(liner_clearance + liner_wall), $fn = 24) liner_convex_domain_2d(k, lay);
    }
  } else {
    xl_lip = (dividers <= 0 || k <= 0) ? (-liner_lip_out - 2) : (divider_margin + k*divider_step + 0.15 + liner_wall);
    xr_lip = (dividers <= 0 || k >= dividers) ? (width + liner_lip_out + 2) : (divider_margin + (k + 1)*divider_step - 0.15 - liner_wall);
    yb_lip = wall + liner_clearance + liner_wall;
    intersection() {
      offset(r = max(0.05, liner_lip_out - liner_wall), $fn = 16)
        offset(r = -liner_clearance, $fn = 16) liner_convex_domain_2d(k, lay);
      translate([xl_lip, yb_lip]) square([max(0.1, xr_lip - xl_lip), depth + liner_lip_out + 4]);
    }
  }
}
module liner_hull_outer(k = 0, lay = liner_layout, eff_grip = liner_grip) {
  eff_lip_dz = (lay != "auto") ? (liner_lip_out + 0.2) : (liner_lip_out + 0.15);
  eff_h = (eff_grip == "lip") ? (liner_lip_z0 + eff_lip_dz + liner_lip_band) : ((eff_grip == "tabs_up") ? (liner_base_h + liner_tab_up_h) : liner_base_h);
  z_body = (eff_grip == "lip") ? liner_lip_z0 : eff_h;
  xm0 = (lay == "1+1+1") ? (wall + min(2, k) * cav_w / 3)
      : ((lay == "1+1") ? (wall + min(1, k) * cav_w / 2)
      : ((lay == "1+2") ? (k == 0 ? wall : (wall + cav_w / 3))
      : ((lay == "2+1") ? (k == 0 ? wall : (wall + 2 * cav_w / 3))
      : wall)));
  xm1 = (lay == "1+1+1") ? (k == 0 ? (wall + cav_w / 3) : (k == 1 ? (wall + 2 * cav_w / 3) : (width - wall)))
      : ((lay == "1+1") ? (k == 0 ? (wall + cav_w / 2) : (width - wall))
      : ((lay == "1+2") ? (k == 0 ? (wall + cav_w / 3) : (width - wall))
      : ((lay == "2+1") ? (k == 0 ? (wall + 2 * cav_w / 3) : (width - wall))
      : (width - wall))));
  mw = max(0.2, xm1 - xm0);
  md = max(0.2, depth - 2*wall - liner_front_inset);
  raw_u = (lay != "auto") ? ((lay == "1+2") ? (k == 1 ? 2 : 1) : ((lay == "2+1") ? (k == 0 ? 2 : 1) : ((lay == "1") ? ((cav_w >= 210) ? 3 : ((cav_w >= 135) ? 2 : 1)) : 1))) : 1;
  mcr_cand = min(max(inner_r, 2.2), (mw / raw_u)/2 - 0.05, md/2 - 0.05);
  hf_split = liner_nest_depth + 0.15;
  z_split_top = hf_split + 0.85 * (1.08 * mcr_cand + liner_clearance + stack_s_in + 1.4142 * liner_wall) + 0.35 * liner_wall;
  u_cnt = (can_stack_profile > 0 && raw_u > 1 && z_body > z_split_top + stack_dz_seat + 1.0) ? raw_u : 1;
  unit_w = mw / u_cnt;
  mcr = min(max(inner_r, 2.2), unit_w/2 - 0.05, md/2 - 0.05);
  fn_dom = (lay != "auto") ? 24 : 16;
  union() {
    if (can_stack_profile > 0) {
      if (u_cnt > 1) {
        difference() {
          union() {
            hull() {
              linear_extrude(0.05)
                offset(r = -(liner_clearance + stack_s_in + stack_b_lead), $fn = fn_dom) liner_convex_domain_2d(k, lay);
              translate([0, 0, stack_dz_lead])
                linear_extrude(max(0.2, stack_h_foot - stack_dz_lead + 0.15))
                  offset(r = -(liner_clearance + stack_s_in), $fn = fn_dom) liner_convex_domain_2d(k, lay);
            }
            hull() {
              translate([0, 0, stack_h_foot])
                linear_extrude(0.05)
                  offset(r = -(liner_clearance + stack_s_in), $fn = fn_dom) liner_convex_domain_2d(k, lay);
              translate([0, 0, stack_z_perim])
                linear_extrude(max(0.5, z_body - stack_z_perim))
                  offset(r = -liner_clearance, $fn = fn_dom) liner_convex_domain_2d(k, lay);
            }
          }
          for (u = [1 : u_cnt - 1])
            liner_mod_split_prism(xm0 + u * unit_w, md, mcr, liner_clearance + stack_s_in, stack_b_lead, stack_dz_lead, hf_split, 0);
        }
      } else {
        hull() {
          linear_extrude(0.05)
            offset(r = -(liner_clearance + stack_s_in + stack_b_lead), $fn = fn_dom) liner_convex_domain_2d(k, lay);
          translate([0, 0, stack_dz_lead])
            linear_extrude(max(0.2, stack_h_foot - stack_dz_lead + 0.15))
              offset(r = -(liner_clearance + stack_s_in), $fn = fn_dom) liner_convex_domain_2d(k, lay);
        }
        hull() {
          translate([0, 0, stack_h_foot])
            linear_extrude(0.05)
              offset(r = -(liner_clearance + stack_s_in), $fn = fn_dom) liner_convex_domain_2d(k, lay);
          translate([0, 0, stack_z_perim])
            linear_extrude(max(0.5, z_body - stack_z_perim))
              offset(r = -liner_clearance, $fn = fn_dom) liner_convex_domain_2d(k, lay);
        }
      }
    } else if (liner_bevel > 0.05) {
      hull() {
        linear_extrude(0.05) offset(r = -(liner_clearance + liner_bevel), $fn = 16) liner_convex_domain_2d(k, lay);
        translate([0, 0, liner_bevel])
          linear_extrude(max(0.5, z_body - liner_bevel))
            offset(r = -liner_clearance, $fn = 16) liner_convex_domain_2d(k, lay);
      }
    } else {
      linear_extrude(z_body) offset(r = -liner_clearance, $fn = 16) liner_convex_domain_2d(k, lay);
    }
    if (eff_grip == "lip") {
      if (lay != "auto") {
        hull() {
          translate([0, 0, liner_lip_z0 - 0.2])
            linear_extrude(0.2) offset(r = -liner_clearance, $fn = 24) liner_convex_domain_2d(k, lay);
          translate([0, 0, liner_lip_z0 + eff_lip_dz])
            linear_extrude(liner_lip_band) liner_lip_outer_2d(k, lay);
        }
      } else {
        hull() {
          translate([0, 0, liner_lip_z0 - 0.4])
            linear_extrude(0.1) offset(r = -(liner_clearance + 0.4), $fn = 16) liner_convex_domain_2d(k, lay);
          translate([0, 0, liner_lip_z0 + eff_lip_dz])
            linear_extrude(liner_lip_band) liner_lip_outer_2d(k, lay);
        }
      }
    }
  }
}
module liner_hull_inner(k = 0, lay = liner_layout, eff_grip = liner_grip) {
  eff_lip_dz = (lay != "auto") ? (liner_lip_out + 0.2) : (liner_lip_out + 0.15);
  eff_h = (eff_grip == "lip") ? (liner_lip_z0 + eff_lip_dz + liner_lip_band) : ((eff_grip == "tabs_up") ? (liner_base_h + liner_tab_up_h) : liner_base_h);
  z_in_top = (eff_grip == "lip") ? liner_lip_z0 : (eff_h + 1);
  xm0 = (lay == "1+1+1") ? (wall + min(2, k) * cav_w / 3)
      : ((lay == "1+1") ? (wall + min(1, k) * cav_w / 2)
      : ((lay == "1+2") ? (k == 0 ? wall : (wall + cav_w / 3))
      : ((lay == "2+1") ? (k == 0 ? wall : (wall + 2 * cav_w / 3))
      : wall)));
  xm1 = (lay == "1+1+1") ? (k == 0 ? (wall + cav_w / 3) : (k == 1 ? (wall + 2 * cav_w / 3) : (width - wall)))
      : ((lay == "1+1") ? (k == 0 ? (wall + cav_w / 2) : (width - wall))
      : ((lay == "1+2") ? (k == 0 ? (wall + cav_w / 3) : (width - wall))
      : ((lay == "2+1") ? (k == 0 ? (wall + 2 * cav_w / 3) : (width - wall))
      : (width - wall))));
  mw = max(0.2, xm1 - xm0);
  md = max(0.2, depth - 2*wall - liner_front_inset);
  raw_u = (lay != "auto") ? ((lay == "1+2") ? (k == 1 ? 2 : 1) : ((lay == "2+1") ? (k == 0 ? 2 : 1) : ((lay == "1") ? ((cav_w >= 210) ? 3 : ((cav_w >= 135) ? 2 : 1)) : 1))) : 1;
  mcr_cand = min(max(inner_r, 2.2), (mw / raw_u)/2 - 0.05, md/2 - 0.05);
  hf_split = liner_nest_depth + 0.15;
  z_split_top = hf_split + 0.85 * (1.08 * mcr_cand + liner_clearance + stack_s_in + 1.4142 * liner_wall) + 0.35 * liner_wall;
  z_body_ref = (eff_grip == "lip") ? liner_lip_z0 : eff_h;
  u_cnt = (can_stack_profile > 0 && raw_u > 1 && z_body_ref > z_split_top + stack_dz_seat + 1.0) ? raw_u : 1;
  unit_w = mw / u_cnt;
  mcr = min(max(inner_r, 2.2), unit_w/2 - 0.05, md/2 - 0.05);
  z_in_perim = max(liner_wall + 0.2, stack_z_perim + 0.35 * liner_wall);
  ins_in_bot = (liner_wall <= stack_h_foot)
    ? min(liner_max_bevel, stack_s_in + (stack_h_foot - liner_wall) / 1.15)
    : max(0, stack_s_in * (z_in_perim - liner_wall) / max(0.2, z_in_perim - stack_h_foot));
  fn_dom = (lay != "auto") ? 24 : 16;
  union() {
    if (can_stack_profile > 0) {
      if (u_cnt > 1) {
        difference() {
          hull() {
            translate([0, 0, liner_wall])
              linear_extrude(0.05)
                offset(r = -(liner_clearance + liner_wall + ins_in_bot), $fn = fn_dom) liner_convex_domain_2d(k, lay);
            translate([0, 0, z_in_perim])
              linear_extrude(max(0.5, z_in_top - z_in_perim))
                offset(r = -(liner_clearance + liner_wall), $fn = fn_dom) liner_convex_domain_2d(k, lay);
          }
          for (u = [1 : u_cnt - 1])
            liner_mod_split_prism(xm0 + u * unit_w, md, mcr, liner_clearance + stack_s_in + 1.4142 * liner_wall, stack_b_lead, stack_dz_lead, hf_split, 0.35 * liner_wall);
        }
      } else {
        hull() {
          translate([0, 0, liner_wall])
            linear_extrude(0.05)
              offset(r = -(liner_clearance + liner_wall + ins_in_bot), $fn = fn_dom) liner_convex_domain_2d(k, lay);
          translate([0, 0, z_in_perim])
            linear_extrude(max(0.5, z_in_top - z_in_perim))
              offset(r = -(liner_clearance + liner_wall), $fn = fn_dom) liner_convex_domain_2d(k, lay);
        }
      }
      if (eff_grip != "lip" && stack_c_seat > 0.02 && liner_base_h > (u_cnt > 1 ? z_split_top : z_in_perim) + stack_dz_seat + 0.5) {
        hull() {
          translate([0, 0, liner_base_h - stack_dz_seat])
            linear_extrude(0.05)
              offset(r = -(liner_clearance + liner_wall), $fn = fn_dom) liner_convex_domain_2d(k, lay);
          translate([0, 0, liner_base_h + stack_dz_seat])
            linear_extrude(liner_tab_up_h + 2)
              offset(r = -max(0.05, liner_clearance + liner_wall - 2 * stack_c_seat), $fn = fn_dom) liner_convex_domain_2d(k, lay);
        }
      }
    } else if (liner_bevel > 0.05) {
      hull() {
        translate([0, 0, liner_wall])
          linear_extrude(0.05)
            offset(r = -(liner_clearance + liner_wall + liner_bevel), $fn = 16) liner_convex_domain_2d(k, lay);
        translate([0, 0, liner_wall + liner_bevel])
          linear_extrude(max(0.5, z_in_top - liner_wall - liner_bevel))
            offset(r = -(liner_clearance + liner_wall), $fn = 16) liner_convex_domain_2d(k, lay);
      }
    } else {
      translate([0, 0, liner_wall])
        linear_extrude(max(0.5, z_in_top - liner_wall))
          offset(r = -(liner_clearance + liner_wall), $fn = 16) liner_convex_domain_2d(k, lay);
    }
    if (eff_grip == "lip") {
      if (lay != "auto") {
        hull() {
          translate([0, 0, liner_lip_z0 - 0.2])
            linear_extrude(0.2)
              offset(r = -(liner_clearance + liner_wall), $fn = 24) liner_convex_domain_2d(k, lay);
          translate([0, 0, liner_lip_z0 + eff_lip_dz])
            linear_extrude(liner_lip_band + 1) liner_lip_inner_2d(k, lay);
        }
      } else {
        hull() {
          translate([0, 0, liner_lip_z0 - 0.4])
            linear_extrude(0.1)
              offset(r = -(liner_clearance + liner_wall + 0.4), $fn = 16) liner_convex_domain_2d(k, lay);
          translate([0, 0, liner_lip_z0 + eff_lip_dz])
            linear_extrude(liner_lip_band + 1) liner_lip_inner_2d(k, lay);
        }
      }
    }
  }
}
module liner_tabs_up_trim(k = 0) {
  y_lo = max(cy_back, slot_wall + liner_clearance + liner_wall + 1);
  y_hi = depth - cy_front - liner_front_inset - 1;
  if (y_hi - y_lo > 8) {
    t_cy = (y_lo + y_hi) / 2;
    t_ramp = min(liner_tab_up_h, max(1, (y_hi - y_lo - 6) / 2));
    t_half = max(3, min(10, (y_hi - y_lo) / 2 - t_ramp));
    translate([-2, 0, 0]) rotate([90, 0, 90]) linear_extrude(width + 4) union() {
      polygon([
        [-4, liner_base_h],
        [t_cy - t_half - t_ramp, liner_base_h],
        [t_cy - t_half, liner_base_h + t_ramp],
        [t_cy - t_half, liner_height + 2],
        [-4, liner_height + 2]
      ]);
      polygon([
        [t_cy + t_half + t_ramp, liner_base_h],
        [depth + 4, liner_base_h],
        [depth + 4, liner_height + 2],
        [t_cy + t_half, liner_height + 2],
        [t_cy + t_half, liner_base_h + t_ramp]
      ]);
    }
  }
}
module liner_tabs_in_keep(k = 0, lay = liner_layout) {
  xk0 = (lay != "auto")
    ? ((lay == "1+1+1") ? (wall + min(2, k) * cav_w / 3) : ((lay == "1+1") ? (wall + min(1, k) * cav_w / 2) : ((lay == "1+2") ? (k == 0 ? wall : (wall + cav_w / 3)) : ((lay == "2+1") ? (k == 0 ? wall : (wall + 2 * cav_w / 3)) : wall))))
    : ((dividers <= 0 || k <= 0) ? wall : (divider_margin + k*divider_step + wall/2));
  xk1 = (lay != "auto")
    ? ((lay == "1+1+1") ? (k == 0 ? (wall + cav_w / 3) : (k == 1 ? (wall + 2 * cav_w / 3) : (width - wall))) : ((lay == "1+1") ? (k == 0 ? (wall + cav_w / 2) : (width - wall)) : ((lay == "1+2") ? (k == 0 ? (wall + cav_w / 3) : (width - wall)) : ((lay == "2+1") ? (k == 0 ? (wall + 2 * cav_w / 3) : (width - wall)) : (width - wall)))))
    : ((dividers <= 0 || k >= dividers) ? (width - wall) : (divider_margin + (k + 1)*divider_step - wall/2));
  x_in_l = xk0 + liner_clearance + liner_wall;
  x_in_r = xk1 - liner_clearance - liner_wall;
  y_lo = max(cy_back, slot_wall + liner_clearance + liner_wall + 1);
  y_hi = depth - cy_front - liner_front_inset - 1;
  z_tab_top = (can_stack_profile > 0) ? max(liner_wall + 4, liner_base_h - liner_nest_depth - 0.5) : liner_base_h;
  z_tab_hi = (can_stack_profile > 0) ? z_tab_top : (liner_base_h + 2);
  t_in = min(4.2, max(1.5, (x_in_r - x_in_l) * 0.2));
  t_flat = 1.4;
  dz_slope = (t_in + 0.6) * 1.12;
  if (y_hi - y_lo > 7 && x_in_r - x_in_l > 6 && z_tab_top - t_flat - dz_slope > liner_wall + 0.8) {
    t_len = max(5, min(20, y_hi - y_lo - 2));
    t_cy = (y_lo + y_hi) / 2;
    translate([0, t_cy - t_len/2, 0]) rotate([90, 0, 0]) translate([0, 0, -t_len]) linear_extrude(t_len) union() {
      polygon([
        [x_in_l - 0.6, z_tab_top - t_flat - dz_slope],
        [x_in_l + t_in, z_tab_top - t_flat],
        [x_in_l + t_in, z_tab_hi],
        [x_in_l - 0.6, z_tab_hi]
      ]);
      polygon([
        [x_in_r - t_in, z_tab_top - t_flat],
        [x_in_r + 0.6, z_tab_top - t_flat - dz_slope],
        [x_in_r + 0.6, z_tab_hi],
        [x_in_r - t_in, z_tab_hi]
      ]);
    }
  }
}
${linerStripHelper}${linerBodyMod}`
  const wallHelper = emitWallOpeningsHelper()
  const panelsMod = emitPanelsAndCorners(p)

  if (p.mount_system === 'skadis_dovetail') {
    const dovetailMods = emitSkadisDovetailModules()
    const mainEmit = `if (skadis_part == 1) {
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
}`
    return [header, derived, rrHelper, floorMod, linerMod, wallHelper, panelsMod, dovetailMods, mainEmit].join('\n\n')
  }

  if (p.mount_system === 'skadis_integral') {
    const integralHooks = emitSkadisIntegralHooks()
    const body = `module skadis_box() {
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
}`
    return [header, derived, rrHelper, floorMod, linerMod, wallHelper, panelsMod, integralHooks, body].join('\n\n')
  }

  const railMods = emitRailMountModules(p)
  const straightBody = `module straight_box() {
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
}`
  const bendEmit = `bend_step = width/min(bend_segments, 14);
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
}`
  return [header, derived, rrHelper, floorMod, linerMod, wallHelper, panelsMod, railMods, straightBody, bendEmit].join(
    '\n\n',
  )
}
