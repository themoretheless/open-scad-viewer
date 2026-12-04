//! OpenSCAD removable & stackable solid inner liner (`inner_liner`) modules.

const LINER_GEOMETRY: &str = r#"module liner_convex_domain_2d(k = 0, lay = liner_layout) {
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
module liner_mod_split_prism(x_split, md, mcr, g_base, d_eng, z_lift) {
  y_front = wall + md;
  c_ext = 0.20 * 1;
  dz_ext = 1.15 * c_ext;
  z_mid_top = 1.15 * g_base + z_lift;
  d_ext = 1.08 * mcr;
  r_dia_eng = max(0.2, g_base - d_eng / 1.15) + d_ext;
  r_dia = r_dia_eng + d_eng / 0.88;
  y_off = 1.6 * 1;
  z_dia_top = 0.88 * r_dia + z_lift;
  union() {
    translate([0, depth + 2, 0]) rotate([90, 0, 0]) linear_extrude(depth + 4)
      polygon([
        [x_split - g_base - c_ext, -dz_ext],
        [x_split + g_base + c_ext, -dz_ext],
        [x_split, z_mid_top]
      ]);
    if (mcr > 0.5) {
      for (yc = [wall - y_off, y_front + y_off])
        translate([x_split, yc, 0])
          rotate_extrude($fn = 4)
            polygon([
              [0, -dz_ext],
              [r_dia + c_ext, -dz_ext],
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
  d_eng_split = max(0, liner_nest_depth - stack_z_gap) + 0.12;
  g_split_out = liner_clearance + stack_c_bot;
  r_dia_cand = max(0.2, g_split_out - d_eng_split / 1.15) + 1.08 * mcr_cand + d_eng_split / 0.88 + 1.45 * liner_wall;
  z_split_top = 0.88 * r_dia_cand + 0.35 * liner_wall;
  u_cnt = (can_stack_profile > 0 && raw_u > 1 && z_body > z_split_top + stack_dz_seat + 1.0) ? raw_u : 1;
  unit_w = mw / u_cnt;
  mcr = min(max(inner_r, 2.2), unit_w/2 - 0.05, md/2 - 0.05);
  fn_dom = (lay != "auto") ? 24 : 16;
  union() {
    if (can_stack_profile > 0) {
      if (u_cnt > 1) {
        difference() {
          hull() {
            linear_extrude(0.02)
              offset(r = -(liner_clearance + stack_c_bot), $fn = fn_dom) liner_convex_domain_2d(k, lay);
            translate([0, 0, stack_z_perim])
              linear_extrude(max(0.5, z_body - stack_z_perim))
                offset(r = -liner_clearance, $fn = fn_dom) liner_convex_domain_2d(k, lay);
          }
          for (u = [1 : u_cnt - 1])
            liner_mod_split_prism(xm0 + u * unit_w, md, mcr, g_split_out, d_eng_split, 0);
        }
      } else {
        hull() {
          linear_extrude(0.02)
            offset(r = -(liner_clearance + stack_c_bot), $fn = fn_dom) liner_convex_domain_2d(k, lay);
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
  d_eng_split = max(0, liner_nest_depth - stack_z_gap) + 0.12;
  g_split_in = liner_clearance + stack_c_bot + 1.45 * liner_wall;
  r_dia_cand = max(0.2, g_split_in - d_eng_split / 1.15) + 1.08 * mcr_cand + d_eng_split / 0.88;
  z_split_top = 0.88 * r_dia_cand + 0.35 * liner_wall;
  z_body_ref = (eff_grip == "lip") ? liner_lip_z0 : eff_h;
  u_cnt = (can_stack_profile > 0 && raw_u > 1 && z_body_ref > z_split_top + stack_dz_seat + 1.0) ? raw_u : 1;
  unit_w = mw / u_cnt;
  mcr = min(max(inner_r, 2.2), unit_w/2 - 0.05, md/2 - 0.05);
  z_in_perim = max(liner_wall + 0.2, stack_z_perim + 0.03 + 0.40 * liner_wall);
  fn_dom = (lay != "auto") ? 24 : 16;
  union() {
    if (can_stack_profile > 0) {
      if (u_cnt > 1) {
        difference() {
          translate([0, 0, z_in_perim])
            linear_extrude(max(0.5, z_in_top - z_in_perim))
              offset(r = -(liner_clearance + liner_wall), $fn = fn_dom) liner_convex_domain_2d(k, lay);
          for (u = [1 : u_cnt - 1])
            liner_mod_split_prism(xm0 + u * unit_w, md, mcr, g_split_in, d_eng_split, 0.35 * liner_wall);
        }
      } else {
        translate([0, 0, z_in_perim])
          linear_extrude(max(0.5, z_in_top - z_in_perim))
            offset(r = -(liner_clearance + liner_wall), $fn = fn_dom) liner_convex_domain_2d(k, lay);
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
"#;

const LINER_STRIP_HELPER: &str = r#"module liner_strip_box_2d(s0, s1, pad = 0) {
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
        translate([x, y]) circle(r = br, $fn = 28);
    else square([w_p, d_p]);
}
module liner_strip_cut_one(s0, s1) {
  if (can_stack_profile > 0) {
    c_ext = 0.20 * 1;
    dz_ext = 1.15 * c_ext;
    union() {
      hull() {
        translate([0, 0, -dz_ext])
          linear_extrude(0.02)
            liner_strip_box_2d(s0, s1, liner_clearance + stack_c_bot + c_ext);
        translate([0, 0, stack_z_perim])
          linear_extrude(0.02)
            liner_strip_box_2d(s0, s1, liner_clearance);
      }
      translate([0, 0, stack_z_perim])
        linear_extrude(max(0.5, liner_height + 3 - stack_z_perim))
          liner_strip_box_2d(s0, s1, liner_clearance);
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
  z_in_floor = max(liner_wall + 0.2, stack_z_perim + 0.03 + 0.40 * liner_wall);
  z_seat_lo = liner_base_h - stack_dz_seat - 0.03;
  if (can_stack_profile > 0 && eff_grip != "lip" && stack_c_seat > 0.02 && z_seat_lo > z_in_floor + 0.6) {
    union() {
      linear_extrude(z_seat_lo)
        liner_strip_box_2d(s0, s1, liner_clearance + liner_wall);
      hull() {
        translate([0, 0, z_seat_lo - 0.15])
          linear_extrude(0.15)
            liner_strip_box_2d(s0, s1, liner_clearance + liner_wall);
        translate([0, 0, liner_base_h + stack_dz_seat + 0.03])
          linear_extrude(0.15)
            liner_strip_box_2d(s0, s1, max(0.05, liner_clearance + liner_wall - 2 * stack_c_seat));
      }
      translate([0, 0, liner_base_h + stack_dz_seat + 0.03])
        linear_extrude(liner_tab_up_h + 4)
          liner_strip_box_2d(s0, s1, max(0.05, liner_clearance + liner_wall - 2 * stack_c_seat));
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
"#;

const LINER_BODY_SKADIS: &str = r#"module inner_liner(k = 0, t = 0) {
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
}"#;

const LINER_BODY_GENERIC: &str = r#"module inner_liner(k = 0, t = 0) {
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
}"#;

pub fn emit_liner(has_skadis_strips: bool) -> String {
    if has_skadis_strips {
        format!("{LINER_GEOMETRY}{LINER_STRIP_HELPER}{LINER_BODY_SKADIS}")
    } else {
        format!("{LINER_GEOMETRY}{LINER_BODY_GENERIC}")
    }
}
