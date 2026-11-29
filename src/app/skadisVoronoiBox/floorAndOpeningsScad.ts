import type { SkadisVoronoiBoxParams } from './schema'

export function emitVoronoiFloorModule(p: SkadisVoronoiBoxParams): string {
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

export function emitWallOpeningsHelper(): string {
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
