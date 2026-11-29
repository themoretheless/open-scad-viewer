import type { SkadisVoronoiBoxParams } from './schema'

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

const frontAndSidePanels = `module wall_outer_fillet_strip(len, thick = wall) {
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
`

const cornersAndDivider = `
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

export function emitPanelsAndCorners(p: SkadisVoronoiBoxParams): string {
  const backMod =
    p.mount_system === 'skadis_dovetail'
      ? emitStrippedBackPanel(true)
      : p.mount_system === 'rail_dovetail'
        ? emitStrippedBackPanel(false)
        : emitGenericBackPanel(p)
  return frontAndSidePanels + backMod + cornersAndDivider
}
