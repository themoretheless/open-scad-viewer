// IKEA SKADIS — Настенное крепление для сетки 3 × 3 панелей 70 × 70 см (9 панелей, общий габарит ~210 × 210 см)
// Верхний ряд панелей вешается на сплошную красную сегментную рейку French Cleat под стол Bambu Lab H2C (до 300 мм).
// Все крепления панели к крючкам — быстросъёмные L-образные крючки SKADIS без винтов и передних накладок.

/* [Режим просмотра и детали для 3D-печати] */
view_mode = 0; // [0:Сборка 3x3 панелей 70x70 см, 1:Крупный план узлов (взрыв-схема), 2:Печать — Настенная рейка French Cleat для H2C, 3:Печать — Снимаемый крючок-подвес верхней панели, 4:Печать — Вертикальная стяжка-крюк (стык рядов), 5:Печать — Горизонтальная стяжка-крюк (стык колонок), 6:Печать — Нижний упор в стену, 7:Печать — Клин-замок для красной рейки (x4)]
explode_mm = 0; // [0:2:80]
show_wall = true;
show_rail_splits = true;
show_preview_pair = true;

/* [Сетка и размеры панелей SKADIS (мм)] */
grid_cols = 3; // [1:1:4]
grid_rows = 2; // [1:1:4]
panel_w = 700; // [360:20:800]
panel_h = 700; // [360:20:800]
board_t = 6;

/* [Параметры крепежа (мм)] */
mount_cols = 2; // [2:1:3]
horiz_ties_per_row = 2; // [0:1:2]
side_slot_inset = 20; // [15:5:40]
wall_gap = 8; // [6:1:30]
cleat_max_len = 400; // [100:5:400]
seam_gap = 1; // [0:0.5:6]
fit = 0.25; // [0.15:0.05:0.4]

/* [Hidden] */
$fn = (view_mode >= 2) ? 36 : 24;
pitch = 40;
slot_w = 5;
slot_h = 15;
lug_w = slot_w - 2 * fit;
lug_h = slot_h - 2 * fit;
lug_depth = board_t - 0.4;
vis_gap = 0;

// Реальная осадка панели на рабочую полку крючка (1.1 мм на крючок -> +2.2 мм на вертикальный стык)
hook_seat_drop = 1.1;
vertical_settled_gap = seam_gap + 2 * hook_seat_drop;

col_half_steps = max(1, floor((panel_w - 240) / 80));
col_x = (col_half_steps + 0.5) * pitch;

step_x = panel_w + vertical_settled_gap;
step_z = panel_h + vertical_settled_gap;
total_w = grid_cols * panel_w + (grid_cols - 1) * vertical_settled_gap;
total_h = grid_rows * panel_h + (grid_rows - 1) * vertical_settled_gap;
horiz_z_off = max(40, panel_h / 2 - 180);

rails_per_panel = 2;
rail_seg_gap = 50;
rail_seg_count = grid_cols * rails_per_panel;
rail_seg_len = step_x / rails_per_panel - rail_seg_gap;
wedge_hl = 14;
wedge_nk = 8;
wedge_hd = 13;
wedge_drop = 0.32;

module slot_poly2d(w, h) {
  rx = w / 2;
  dy = (h - w) / 2;
  hull() {
    translate([0, -dy]) circle(r = rx, $fn = (view_mode >= 2) ? 36 : 16);
    translate([0, dy]) circle(r = rx, $fn = (view_mode >= 2) ? 36 : 16);
  }
}

module chamfer_rect2d(w, h, c) {
  cc = min(c, min(w, h) / 2 - 0.5);
  offset(r = cc) square([w - 2 * cc, h - 2 * cc], center = true);
}

module skadis_lug(depth) {
  translate([0, -1, 0])
    rotate([-90, 0, 0])
      linear_extrude(depth + 1)
        slot_poly2d(lug_w, lug_h);
}

module corner_fillet_2d(cx, cy, r, sx, sy, fn = 16) {
  difference() {
    translate([cx + (sx < 0 ? -r : -0.15), cy + (sy < 0 ? -r : -0.15)])
      square([r + 0.15, r + 0.15]);
    translate([cx + sx * r, cy + sy * r])
      circle(r = r, $fn = fn);
  }
}

// Снимаемый L-образный крючок SKADIS для печати на боку (скруглённые силовые углы + усиленный язычок)
// dir_z = +1: язычок смотрит вверх (несёт панель); dir_z = -1: язычок смотрит вниз (цепляется сверху).
module skadis_hook_up_2d(flat_bottom = false) {
  hook_lip_h = slot_h * 0.25; // 3.75 мм (25% закреп)
  max_flat_z = (slot_h - slot_w) / 2 + sqrt(max(0, (slot_w / 2) * (slot_w / 2) - (lug_w / 2) * (lug_w / 2))) - 0.1;
  r_root = 1.0;
  r_in = 1.0;
  r_heel = flat_bottom ? 0 : 1.5;
  r_tip = 1.2;
  hook_clear = 0.5;
  hook_lip_t = 5.0;
  y_front = board_t + hook_clear;
  y_outer = y_front + hook_lip_t;
  z_top = max_flat_z - r_root;
  z_tip = z_top + hook_lip_h;
  z_bot = -2.85;
  arc_fn = (view_mode >= 2) ? 24 : 16;

  union() {
    if (flat_bottom) {
      translate([-1, z_bot]) square([y_front + 1, z_top - z_bot]);
      hull() {
        translate([y_front + r_tip, z_tip - r_tip]) circle(r = r_tip, $fn = arc_fn);
        translate([y_outer - r_tip, z_tip - r_tip]) circle(r = r_tip, $fn = arc_fn);
        translate([y_front, z_bot]) square([hook_lip_t, 1]);
      }
      corner_fillet_2d(0, z_top, r_root, 1, 1, arc_fn);
      corner_fillet_2d(y_front, z_top, r_in, -1, 1, arc_fn);
    } else {
      hull() {
        translate([-1, z_bot]) square([y_front + 1, z_top - z_bot]);
        translate([y_outer - r_heel, z_bot + r_heel]) circle(r = r_heel, $fn = arc_fn);
        translate([y_outer - r_heel, z_top - 0.5]) square([r_heel, 0.5]);
      }
      hull() {
        translate([y_front + r_tip, z_tip - r_tip]) circle(r = r_tip, $fn = arc_fn);
        translate([y_outer - r_tip, z_tip - r_tip]) circle(r = r_tip, $fn = arc_fn);
        translate([y_outer - r_heel, z_bot + r_heel]) circle(r = r_heel, $fn = arc_fn);
        translate([y_front, z_bot]) square([1, 1]);
      }
      corner_fillet_2d(0, z_top, r_root, 1, 1, arc_fn);
      corner_fillet_2d(0, z_bot, r_root, 1, -1, arc_fn);
      corner_fillet_2d(y_front, z_top, r_in, -1, 1, arc_fn);
    }
  }
}

module skadis_hook_lug(dir_z = 1, flat_bottom = false) {
  translate([-lug_w / 2, 0, 0])
    rotate([90, 0, 90])
      linear_extrude(lug_w)
        if (dir_z > 0)
          skadis_hook_up_2d(flat_bottom);
        else
          mirror([0, 1]) skadis_hook_up_2d(flat_bottom);
}

module skadis_panel(w, h) {
  cols = (w <= 200) ? [-40, 0, 40] : (mount_cols == 2 ? [-col_x, col_x] : [-col_x, 0, col_x]);
  rotate([-90, 0, 0])
    linear_extrude(board_t)
      difference() {
        chamfer_rect2d(w, h, 8);
        for (zc = [-h/2 + 20, -h/2 + 60, 0, h/2 - 60, h/2 - 20])
          if (abs(zc) <= h / 2 - 16)
            for (sx = cols)
              translate([sx, zc]) slot_poly2d(slot_w, slot_h);

        if (w > 200 && horiz_ties_per_row > 0) {
          for (zc = (horiz_ties_per_row == 1 ? [0] : [-horiz_z_off, horiz_z_off]))
            for (sx = [-w/2 + side_slot_inset, w/2 - side_slot_inset])
              translate([sx, zc]) slot_poly2d(slot_w, slot_h);
        } else if (w <= 200) {
          for (sx = [-w/2 + side_slot_inset, w/2 - side_slot_inset])
            translate([sx, 0]) slot_poly2d(slot_w, slot_h);
        }
      }
}

// Межпанельная задняя вертикальная стяжка-крюк (одинарный L-крючок на каждую панель, без винтов + упор в стену)
module rear_seam_bridge() {
  bw = lug_w;
  z_inner = seam_gap / 2 + 20;
  total_len = 2 * (z_inner + 10);

  union() {
    translate([-bw / 2, 0, 0])
      rotate([90, 0, 90])
        linear_extrude(bw)
          polygon([
            [0, -total_len / 2],
            [wall_gap, -total_len / 2],
            [wall_gap, total_len / 2],
            [0, total_len / 2]
          ]);

    translate([0, wall_gap, -z_inner])
      skadis_hook_lug(1);

    translate([0, wall_gap, z_inner])
      skadis_hook_lug(-1);
  }
}

// Горизонтальная межпанельная стяжка-крюк (плоское основание снизу для печати без поддержек)
module horiz_seam_bridge() {
  x_lug = vertical_settled_gap / 2 + side_slot_inset;
  total_len_x = 2 * (x_lug + 14);
  z_bot = -2.85;
  bh = 13.5;

  union() {
    translate([0, wall_gap / 2, z_bot])
      linear_extrude(bh)
        chamfer_rect2d(total_len_x, wall_gap, 2);

    for (sx = [-x_lug, x_lug])
      translate([sx, wall_gap, 0])
        skadis_hook_lug(1, true);
  }
}

module bowtie_2d(hl = wedge_hl, nk = wedge_nk, hd = wedge_hd, gap = rail_seg_gap) {
  g = gap / 2;
  polygon([
    [-g - hl, -hd / 2], [-g, -nk / 2], [g, -nk / 2], [g + hl, -hd / 2],
    [g + hl, hd / 2], [g, nk / 2], [-g, nk / 2], [-g - hl, hd / 2]
  ]);
}

// Верхняя настенная рейка French Cleat (45° замок, сегмент с пазами под стягивающий клин для H2C)
module top_wall_cleat(cw = rail_seg_len, with_joints = true) {
  cleat_t = min(10, wall_gap);
  hole_margin = min(40, cw * 0.22);
  hole_count = 3;
  hole_span = cw - 2 * hole_margin;
  dk = wedge_drop / cleat_t;
  s0 = 1 + dk;
  s1 = (1 - wedge_drop) - dk;

  difference() {
    translate([-cw / 2, 0, 0])
      rotate([90, 0, 90])
        linear_extrude(cw)
          polygon([
            [0, -22],
            [cleat_t, -22],
            [cleat_t, 4],
            [cleat_t - 2, 4],
            [0, 4 - (cleat_t - 2)]
          ]);

    if (with_joints)
      for (sx_joint = [-cw / 2 - rail_seg_gap / 2, cw / 2 + rail_seg_gap / 2])
        translate([sx_joint, -1, -12])
          rotate([-90, 0, 0])
            linear_extrude(height = cleat_t + 2, scale = [1, s1 / s0])
              scale([1, s0])
                bowtie_2d(wedge_hl, wedge_nk, wedge_hd, rail_seg_gap);

    for (i = [0 : hole_count - 1]) {
      sx = -hole_span / 2 + i * (hole_span / (hole_count - 1));
      translate([sx, -1, -12])
        rotate([-90, 0, 0])
          rotate_extrude($fn = 36)
            polygon([
              [0, 0],
              [2.75, 0],
              [2.75, cleat_t - 3.75 + 1],
              [5.5, cleat_t - 1.0 + 1],
              [5.5, cleat_t + 2],
              [0, cleat_t + 2]
            ]);
    }
  }
}

// Двухплоскостной соединитель-вставка профиля French Cleat (та же форма 26 мм с фаской 45°, что у красной рейки + 2 клиновых шипа «бабочка» с зазором 0.2 мм)
module rail_wedge_key() {
  cleat_t = min(10, wall_gap);
  w_fit = 0.2;
  body_w = rail_seg_gap - 2 * w_fit;
  dk = wedge_drop / cleat_t;
  ks1 = 1 - dk * (cleat_t - w_fit);

  union() {
    translate([-body_w / 2, 0, 0])
      rotate([90, 0, 90])
        linear_extrude(body_w)
          polygon([
            [0, -22],
            [cleat_t, -22],
            [cleat_t, 4],
            [cleat_t - 2, 4],
            [0, 4 - (cleat_t - 2)]
          ]);

    translate([0, 0, -12])
      rotate([-90, 0, 0])
        linear_extrude(height = cleat_t - w_fit, scale = [1, ks1])
          bowtie_2d(wedge_hl - w_fit, wedge_nk - 2 * w_fit, wedge_hd - 2 * w_fit, rail_seg_gap);
  }
}

// Снимаемый ответный крючок-подвес верхней панели (одевается на красную рейку, 2 L-крючка в панель без винтов)
module top_panel_hanger() {
  hw = lug_w;
  cleat_t = min(10, wall_gap);
  c_gap = fit + 0.35;

  union() {
    translate([-hw / 2, 0, 0])
      rotate([90, 0, 90])
        linear_extrude(hw)
          polygon([
            [cleat_t - 2, 4 + c_gap],
            [wall_gap, 4 + c_gap],
            [wall_gap, 56.0],
            [0.5, 56.0],
            [0.5, 0.5 + 4 - (cleat_t - 2) + c_gap]
          ]);

    for (sz = [8.5, 48.5])
      translate([0, wall_gap, sz])
        skadis_hook_lug(1);
  }
}

// Нижний дистанционный упор-демпфер в стену (вставляется сзади в нижний ряд)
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

module mount_column_in_panel(cx, ex) {
  z_top_mid = (grid_rows - 1) * step_z + panel_h - 68.5 + hook_seat_drop;
  z_bot_row = 20;

  color([0.16, 0.78, 0.26])
    translate([cx, -vis_gap - ex * 0.12, z_top_mid + ex * 0.25])
      top_panel_hanger();

  if (grid_rows > 1) {
    for (r = [0 : grid_rows - 2]) {
      z_s = (r + 1) * step_z - vertical_settled_gap / 2;
      color([0.95, 0.50, 0.14])
        translate([cx, -vis_gap - ex * 0.5, z_s])
          rear_seam_bridge();
    }
  }

  color([0.42, 0.54, 0.58])
    translate([cx, -vis_gap - ex * 0.5, z_bot_row - ex * 0.25])
      bottom_wall_spacer();
}

module full_assembly(ex) {
  if (show_wall)
    color([0.78, 0.81, 0.85, 0.30])
      translate([-total_w / 2 - 70, -16.2 - ex * 0.6, -60])
        cube([total_w + 140, 16, total_h + 120]);

  for (c = [0 : grid_cols - 1])
    for (r = [0 : grid_rows - 1]) {
      px = (c - (grid_cols - 1) / 2) * step_x;
      pz = r * step_z + panel_h / 2;
      p_col = ((c + r) % 2 == 0) ? [0.96, 0.95, 0.92] : [0.91, 0.90, 0.86];
      color(p_col)
        translate([px, wall_gap, pz + (r - (grid_rows - 1) / 2) * ex * 0.2])
          skadis_panel(panel_w, panel_h);
    }

  z_top_mid = (grid_rows - 1) * step_z + panel_h - 68.5 + hook_seat_drop;
  rail_step = rail_seg_len + rail_seg_gap;
  for (s = [0 : rail_seg_count - 1]) {
    rx = (s - (rail_seg_count - 1) / 2) * rail_step;
    r_col = (s % 2 == 0) ? [0.96, 0.14, 0.14] : [0.74, 0.07, 0.12];
    color(r_col)
      translate([rx, -vis_gap * 2 - ex * 0.35, z_top_mid])
        top_wall_cleat(rail_seg_len);
  }

  if (rail_seg_count > 1) {
    for (s = [0 : rail_seg_count - 2]) {
      jx = (s - (rail_seg_count - 1) / 2 + 0.5) * rail_step;
      color([1.0, 0.76, 0.10])
        translate([jx, -vis_gap * 2 - ex * 0.6, z_top_mid])
          rail_wedge_key();
    }
  }

  if (show_rail_splits && rail_seg_count > 1) {
    for (s = [0 : rail_seg_count - 2]) {
      jx = (s - (rail_seg_count - 1) / 2 + 0.5) * rail_step;
      color([1.0, 0.95, 0.0])
        translate([jx - 1.2, -vis_gap * 2 - 2 - ex * 0.35, z_top_mid + 6])
          cube([2.4, wall_gap + board_t + 6, 54]);
    }
  }

  for (c = [0 : grid_cols - 1]) {
    px = (c - (grid_cols - 1) / 2) * step_x;
    for (local_x = (mount_cols == 2 ? [-col_x, col_x] : [-col_x, 0, col_x]))
      mount_column_in_panel(px + local_x, ex);
  }

  if (grid_cols > 1 && horiz_ties_per_row > 0) {
    for (c = [0 : grid_cols - 2])
      for (r = [0 : grid_rows - 1]) {
        sx_seam = (c - (grid_cols - 1) / 2 + 0.5) * step_x;
        z_panel_c = r * step_z + panel_h / 2;
        for (dz = (horiz_ties_per_row == 1 ? [0] : [-horiz_z_off, horiz_z_off])) {
          color([0.62, 0.36, 0.78])
            translate([sx_seam, -vis_gap - ex * 0.5, z_panel_c + dz + hook_seat_drop])
              horiz_seam_bridge();
        }
      }
  }

  if (show_preview_pair) {
    preview_x = total_w / 2 + 150 + rail_seg_len / 2;
    color([0.96, 0.14, 0.14])
      translate([preview_x, 0, z_top_mid])
        top_wall_cleat(rail_seg_len);
    color([1.0, 0.76, 0.10])
      translate([preview_x - rail_seg_len / 2 - rail_seg_gap / 2, 0, z_top_mid])
        rail_wedge_key();
    color([0.16, 0.78, 0.26])
      translate([preview_x + 80, 0, z_top_mid + ex * 0.25])
        top_panel_hanger();
    color([0.95, 0.50, 0.14])
      translate([preview_x + 80, 0, z_top_mid - 110])
        rear_seam_bridge();
    color([0.62, 0.36, 0.78])
      translate([preview_x - 60, 0, z_top_mid - 110])
        horiz_seam_bridge();
  }
}

module closeup_nodes_demo(ex) {
  frag_w = 160;
  frag_h = 160;
  h_frag = 120;

  if (show_wall) {
    color([0.78, 0.81, 0.85, 0.35])
      translate([-290, -16.2 - ex * 0.5, -80]) cube([140, 16, 160]);
    color([0.78, 0.81, 0.85, 0.35])
      translate([-70, -16.2 - ex * 0.5, -120]) cube([140, 16, 240]);
    color([0.78, 0.81, 0.85, 0.35])
      translate([110, -16.2 - ex * 0.5, -80]) cube([220, 16, 160]);
  }

  // Левый узел: красная рейка French Cleat + зелёный снимаемый крючок-подвес
  color([0.96, 0.95, 0.92])
    translate([-220, wall_gap, -11.5]) skadis_panel(frag_w, frag_h);
  color([0.92, 0.14, 0.14])
    translate([-220, -vis_gap * 2 - ex * 0.35, 0]) top_wall_cleat(120, false);
  color([0.16, 0.78, 0.26])
    translate([-220, -vis_gap - ex * 0.12, 0]) top_panel_hanger();

  // Центральный узел: вертикальный стык рядов (оранжевая стяжка-крюк)
  color([0.96, 0.95, 0.92])
    translate([0, wall_gap, vertical_settled_gap / 2 + frag_h / 2 + ex * 0.15]) skadis_panel(frag_w, frag_h);
  color([0.91, 0.90, 0.86])
    translate([0, wall_gap, -vertical_settled_gap / 2 - frag_h / 2 - ex * 0.15]) skadis_panel(frag_w, frag_h);
  color([0.95, 0.50, 0.14])
    translate([0, -vis_gap - ex * 0.45, 0]) rear_seam_bridge();

  // Правый узел: горизонтальный стык колонок (фиолетовая стяжка-крюк)
  color([0.96, 0.95, 0.92])
    translate([220 - (vertical_settled_gap / 2 + h_frag / 2 + ex * 0.15), wall_gap, 0]) skadis_panel(h_frag, h_frag);
  color([0.91, 0.90, 0.86])
    translate([220 + (vertical_settled_gap / 2 + h_frag / 2 + ex * 0.15), wall_gap, 0]) skadis_panel(h_frag, h_frag);
  color([0.62, 0.36, 0.78])
    translate([220, -vis_gap - ex * 0.45, 0]) horiz_seam_bridge();
}

if (view_mode == 0) {
  full_assembly(explode_mm);
} else if (view_mode == 1) {
  closeup_nodes_demo(explode_mm == 0 ? 28 : explode_mm);
} else if (view_mode == 2) {
  color([0.92, 0.14, 0.14])
    translate([0, -9, 0]) rotate([90, 0, 0]) top_wall_cleat(rail_seg_len);
} else if (view_mode == 3) {
  color([0.16, 0.78, 0.26])
    translate([0, 0, lug_w / 2]) rotate([0, 90, 0]) top_panel_hanger();
} else if (view_mode == 4) {
  color([0.95, 0.50, 0.14])
    translate([0, 0, lug_w / 2]) rotate([0, 90, 0]) rear_seam_bridge();
} else if (view_mode == 5) {
  color([0.62, 0.36, 0.78])
    translate([0, 0, 2.85]) horiz_seam_bridge();
} else if (view_mode == 6) {
  color([0.42, 0.54, 0.58])
    rotate([90, 0, 0]) bottom_wall_spacer();
} else if (view_mode == 7) {
  color([1.0, 0.76, 0.10])
    translate([0, -9, 0])
      rotate([90, 0, 0])
        rail_wedge_key();
}
