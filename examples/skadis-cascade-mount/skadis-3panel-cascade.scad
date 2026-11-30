// IKEA SKADIS — Каскадный подвес 3 больших панелей на стену
// Верхняя панель P1 крепится к стене на 3 силовых клина French Cleat (6 дюбелей только наверху).
// Средняя P2 и нижняя P3 панели подвешены друг к другу каскадом через задние стяжки-упоры (без сверления стены).

/* [Режим просмотра и детали для 3D-печати] */
view_mode = 0; // [0:Сборка 3 панелей на стене, 1:Крупный план узлов (взрыв-схема), 2:Печать — Межпанельная стяжка-упор (x6), 3:Печать — Лицевая прижимная планка (x9), 4:Печать — Настенный клин French Cleat (x3), 5:Печать — Ответный подвес верхней панели (x3), 6:Печать — Нижний упор в стену (x3)]
explode_mm = 0; // [0:2:80]
show_wall = true;

/* [Размеры панелей SKADIS (мм)] */
panel_w = 760; // [360:40:760]
panel_h = 560; // [360:40:760]
board_t = 5;

/* [Параметры крепежа (мм)] */
wall_gap = 20; // [18:1:30]
seam_gap = 1; // [0:0.5:6]
fit = 0.25; // [0.15:0.05:0.4]

/* [Hidden] */
$fn = (view_mode >= 2) ? 36 : 10;
pitch = 40;
slot_w = 5;
slot_h = 15;
lug_w = slot_w - 2 * fit;
lug_h = slot_h - 2 * fit;
lug_depth = board_t - 0.4;
vis_gap = 0.4;

col_half_steps = max(1, floor((panel_w - 160) / 80));
col_x = col_half_steps * pitch;

z_p3 = 0;
z_p2 = panel_h + seam_gap;
z_p1 = 2 * (panel_h + seam_gap);
total_h = 3 * panel_h + 2 * seam_gap;

module slot_poly2d(w, h) {
  rx = w / 2;
  dy = (h - w) / 2;
  if (view_mode >= 2) {
    hull() {
      translate([0, -dy]) circle(r = rx);
      translate([0, dy]) circle(r = rx);
    }
  } else {
    polygon([
      [rx, -dy], [rx, dy], [0, dy + rx],
      [-rx, dy], [-rx, -dy], [0, -dy - rx]
    ]);
  }
}

module chamfer_rect2d(w, h, c) {
  cc = min(c, min(w, h) / 2 - 0.5);
  if (view_mode >= 2) {
    offset(r = cc) square([w - 2 * cc, h - 2 * cc], center = true);
  } else {
    polygon([
      [w/2 - cc, -h/2], [w/2, -h/2 + cc], [w/2, h/2 - cc], [w/2 - cc, h/2],
      [-w/2 + cc, h/2], [-w/2, h/2 - cc], [-w/2, -h/2 + cc], [-w/2 + cc, -h/2]
    ]);
  }
}

module skadis_lug(depth) {
  translate([0, -1, 0])
    rotate([-90, 0, 0])
      linear_extrude(depth + 1)
        slot_poly2d(lug_w, lug_h);
}

module m4_bolt_cut(total_y) {
  translate([0, -1, 0])
    rotate([-90, 0, 0])
      cylinder(r = 2.2, h = total_y + 2);
}

module skadis_panel(w, h) {
  sx_val = (w <= 200) ? 40 : col_x;
  rotate([-90, 0, 0])
    linear_extrude(board_t)
      difference() {
        chamfer_rect2d(w, h, 8);
        for (zc = [-h/2 + 20, -h/2 + 60, 0, h/2 - 60, h/2 - 20])
          if (abs(zc) <= h / 2 - 16)
            for (sx = [-sx_val, 0, sx_val])
              translate([sx, zc]) slot_poly2d(slot_w, slot_h);
      }
}

// ДЕТАЛЬ 1: Межпанельная задняя стяжка-упор (4 несущих шипа на срез + упор 20 мм в стену)
module rear_seam_bridge() {
  bw = 28;
  total_len = 2 * (seam_gap / 2 + 74);
  z_inner = seam_gap / 2 + 20;
  z_outer = seam_gap / 2 + 60;

  difference() {
    union() {
      rotate([-90, 0, 0])
        linear_extrude(wall_gap)
          chamfer_rect2d(bw, total_len, 4);

      for (sz = [-z_outer, -z_inner, z_inner, z_outer])
        translate([0, wall_gap, sz])
          skadis_lug(lug_depth);
    }

    for (sz = [-z_inner, z_inner]) {
      translate([0, 0, sz]) m4_bolt_cut(wall_gap + board_t + 2);
      if (view_mode >= 1)
        translate([0, -0.5, sz]) rotate([-90, 0, 0]) cylinder(r = 4.2, h = 4.5, $fn = 6);
    }
  }
}

// ДЕТАЛЬ 2: Лицевая низкопрофильная прижимная планка под 2 винта М4 впотай
module front_clamp_strap(hole_half_dist) {
  cw = 18;
  ch = 2 * hole_half_dist + 22;
  ct = 2.8;

  difference() {
    rotate([-90, 0, 0])
      linear_extrude(ct)
        chamfer_rect2d(cw, ch, 4);

    for (sz = [-hole_half_dist, hole_half_dist]) {
      translate([0, -0.5, sz]) rotate([-90, 0, 0]) cylinder(r = 2.2, h = ct + 1);
      if (view_mode >= 1)
        translate([0, 1.0, sz]) rotate([-90, 0, 0]) cylinder(r1 = 2.3, r2 = 4.2, h = 2.0);
    }
  }
}

// ДЕТАЛЬ 3: Верхний настенный клин French Cleat (45° замок, 2 дюбеля в стену на каждый клин)
module top_wall_cleat() {
  cw = 96;
  cleat_t = min(10, wall_gap - 8);

  difference() {
    translate([-cw / 2, 0, 0])
      rotate([90, 0, 90])
        linear_extrude(cw)
          polygon([
            [0, -38],
            [cleat_t, -38],
            [cleat_t, 4],
            [cleat_t - 2, 4],
            [0, 4 - (cleat_t - 2)]
          ]);

    for (sx = [-30, 30]) {
      translate([sx, -1, -22]) rotate([-90, 0, 0]) cylinder(r = 2.75, h = cleat_t + 2);
      if (view_mode >= 1)
        translate([sx, cleat_t - 3.0, -22]) rotate([-90, 0, 0]) cylinder(r1 = 2.85, r2 = 5.5, h = 3.2);
    }
  }
}

// ДЕТАЛЬ 4: Ответный подвес верхней панели P1 (одевается сверху на настенный клин)
module top_panel_hanger() {
  hw = 28;
  cleat_t = min(10, wall_gap - 8);
  c_gap = fit + 0.35;

  difference() {
    union() {
      translate([-hw / 2, 0, 0])
        rotate([90, 0, 90])
          linear_extrude(hw)
            polygon([
              [cleat_t + c_gap, -34],
              [wall_gap, -34],
              [wall_gap, 34],
              [0, 34],
              [0, 4 - (cleat_t - 2) + c_gap],
              [cleat_t - 2, 4 + c_gap],
              [cleat_t + c_gap, 4 + c_gap]
            ]);

      for (sz = [-20, 20])
        translate([0, wall_gap, sz])
          skadis_lug(lug_depth);
    }

    for (sz = [-20, 20]) {
      translate([0, 0, sz]) m4_bolt_cut(wall_gap + board_t + 2);
      if (view_mode >= 1) {
        y_nut = (sz > 0) ? -0.5 : (cleat_t + c_gap - 0.5);
        translate([0, y_nut, sz]) rotate([-90, 0, 0]) cylinder(r = 4.2, h = 4.5, $fn = 6);
      }
    }
  }
}

// ДЕТАЛЬ 5: Нижний дистанционный упор-демпфер в стену (вставляется сзади в нижний ряд P3)
module bottom_wall_spacer() {
  sw = 24;
  sh = 30;
  union() {
    rotate([-90, 0, 0])
      linear_extrude(wall_gap)
        chamfer_rect2d(sw, sh, 4);
    translate([0, wall_gap, 0])
      skadis_lug(lug_depth);
  }
}

module mount_column(cx, ex) {
  z_top_mid = z_p1 + panel_h - 40;
  z_bot_row = z_p3 + 20;
  z_s1 = z_p2 - seam_gap / 2;
  z_s2 = z_p1 - seam_gap / 2;

  color([0.22, 0.26, 0.32])
    translate([cx, -vis_gap * 2 - ex * 0.35, z_top_mid])
      top_wall_cleat();

  color([0.10, 0.64, 0.58])
    translate([cx, -vis_gap - ex * 0.12, z_top_mid + ex * 0.25])
      top_panel_hanger();
  color([0.20, 0.48, 0.84])
    translate([cx, wall_gap + board_t + vis_gap + ex * 0.6, z_top_mid + ex * 0.25])
      front_clamp_strap(20);

  color([0.95, 0.50, 0.14])
    translate([cx, -vis_gap - ex * 0.5, z_s1])
      rear_seam_bridge();
  color([0.20, 0.48, 0.84])
    translate([cx, wall_gap + board_t + vis_gap + ex * 0.6, z_s1])
      front_clamp_strap(seam_gap / 2 + 20);

  color([0.95, 0.50, 0.14])
    translate([cx, -vis_gap - ex * 0.5, z_s2])
      rear_seam_bridge();
  color([0.20, 0.48, 0.84])
    translate([cx, wall_gap + board_t + vis_gap + ex * 0.6, z_s2])
      front_clamp_strap(seam_gap / 2 + 20);

  color([0.42, 0.72, 0.24])
    translate([cx, -vis_gap - ex * 0.5, z_bot_row - ex * 0.25])
      bottom_wall_spacer();
}

module full_assembly(ex) {
  if (show_wall)
    color([0.78, 0.81, 0.85, 0.30])
      translate([-panel_w / 2 - 60, -18 - ex * 0.6, -50])
        cube([panel_w + 120, 16, total_h + 100]);

  color([0.96, 0.95, 0.92])
    translate([0, wall_gap, z_p1 + panel_h / 2 + ex * 0.25])
      skadis_panel(panel_w, panel_h);

  color([0.91, 0.90, 0.86])
    translate([0, wall_gap, z_p2 + panel_h / 2])
      skadis_panel(panel_w, panel_h);

  color([0.96, 0.95, 0.92])
    translate([0, wall_gap, z_p3 + panel_h / 2 - ex * 0.25])
      skadis_panel(panel_w, panel_h);

  mount_column(-col_x, ex);
  mount_column(0, ex);
  mount_column(col_x, ex);
}

module closeup_nodes_demo(ex) {
  frag_w = 160;
  frag_h = 160;

  if (show_wall) {
    color([0.78, 0.81, 0.85, 0.35])
      translate([-180, -18 - ex * 0.5, -80]) cube([140, 16, 160]);
    color([0.78, 0.81, 0.85, 0.35])
      translate([40, -18 - ex * 0.5, -120]) cube([140, 16, 240]);
  }

  color([0.96, 0.95, 0.92])
    translate([-110, wall_gap, -40]) skadis_panel(frag_w, frag_h);
  color([0.96, 0.95, 0.92])
    translate([110, wall_gap, seam_gap / 2 + frag_h / 2 + ex * 0.15]) skadis_panel(frag_w, frag_h);
  color([0.91, 0.90, 0.86])
    translate([110, wall_gap, -seam_gap / 2 - frag_h / 2 - ex * 0.15]) skadis_panel(frag_w, frag_h);

  color([0.22, 0.26, 0.32])
    translate([-110, -vis_gap * 2 - ex * 0.35, 0]) top_wall_cleat();
  color([0.10, 0.64, 0.58])
    translate([-110, -vis_gap - ex * 0.12, 0]) top_panel_hanger();
  color([0.95, 0.50, 0.14])
    translate([110, -vis_gap - ex * 0.45, 0]) rear_seam_bridge();

  color([0.20, 0.48, 0.84])
    translate([-110, wall_gap + board_t + vis_gap + ex * 0.5, 0]) front_clamp_strap(20);
  color([0.20, 0.48, 0.84])
    translate([110, wall_gap + board_t + vis_gap + ex * 0.5, 0]) front_clamp_strap(seam_gap / 2 + 20);
}

if (view_mode == 0) {
  full_assembly(explode_mm);
} else if (view_mode == 1) {
  closeup_nodes_demo(explode_mm == 0 ? 28 : explode_mm);
} else if (view_mode == 2) {
  color([0.95, 0.50, 0.14])
    rotate([90, 0, 0]) rear_seam_bridge();
} else if (view_mode == 3) {
  color([0.20, 0.48, 0.84])
    rotate([-90, 0, 0]) front_clamp_strap(seam_gap / 2 + 20);
} else if (view_mode == 4) {
  color([0.22, 0.26, 0.32])
    translate([0, 0, 48]) rotate([0, 90, 0]) top_wall_cleat();
} else if (view_mode == 5) {
  color([0.10, 0.64, 0.58])
    translate([0, 0, 14]) rotate([0, 90, 0]) top_panel_hanger();
} else if (view_mode == 6) {
  color([0.42, 0.72, 0.24])
    rotate([90, 0, 0]) bottom_wall_spacer();
}
