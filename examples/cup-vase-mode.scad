// Параметрический генератор КРУГЛОЙ КОРОБКИ-СТАКАНА для хранения (печать без поддержек).
// • vase_mode = true — сплошная заготовка (solid blank) под Spiral Vase: слайсер печатает только
//   внешний контур одной непрерывной спиралью, полость и верх заготовки игнорируются.
// • vase_mode = false — полая коробка (дно + стенка + борт) для обычной печати.
// • Профиль — тело вращения: на каждом слое ровно один замкнутый контур. Нависание дна — ровно 45°
//   (фаска), стенка слегка расширена кверху, поэтому Spiral Vase печатается без поддержек.
//
// Настройки Spiral Vase (Bambu Studio / OrcaSlicer / PrusaSlicer):
//   1 периметр, 0 верхних сплошных слоёв, нижние слои = желаемая толщина дна / высота слоя
//   (например, 14 слоёв × 0.2 мм = дно 2.8 мм; фаска дна 2.5 мм укладывается в эти слои).
//   Толщина стенки в Spiral Vase = ширина линии слайсера, а не wall_thickness: для 1 мм
//   поставьте line width 1.0 мм и сопло 0.8–1.0 мм. На сопле 0.4 мм 1 мм одной спиралью
//   не напечатать — используйте vase_mode = false (полая стенка 1 мм) и 2 периметра × 0.5 мм.
//   Модель остаётся сплошной заготовкой: это гарантирует непрерывный внешний контур на всех
//   слоях. Для обычной печати включите vase_mode = false и печатайте 3–4 периметрами:
//   верхние слои закроют только борт, полость останется открытой.

/* [Режим / Mode] */
vase_mode = true; // true — сплошная заготовка под Spiral Vase; false — полая коробка для обычной печати

/* [Габариты / Dimensions] */
bottom_diameter = 72; // [40:1:160] Внешний диаметр стенки у дна (над фаской), мм
top_diameter = 80; // [40:1:180] Внешний диаметр у верхней кромки (до скругления), мм
height = 65; // [25:1:180] Высота коробки, мм

/* [Дно и стенка / Bottom and wall] */
bottom_thickness = 2.8; // [0.8:0.2:8] Толщина дна (для полого варианта), мм
wall_thickness = 1; // [0.8:0.1:5] Толщина стенки полого варианта, мм (в Spiral Vase толщину задаёт line width слайсера)
base_chamfer = 2.5; // [0:0.5:12] Фаска 45° у дна: безопасный нависающий угол для одностенной печати, мм
floor_fillet = 4; // [0:1:15] Радиус внутреннего скругления пола (для полого варианта), мм
rim_round = 1; // [0:0.25:6] Радиус скругления верхней кромки, мм

/* [Форма и точность / Shape and resolution] */
barrel = 0; // [-10:0.5:10] Плавная выпуклость (+) или вогнутость (−) стенки по высоте, мм
profile_steps = 12; // [8:2:48] Сегментов по образующей: 12 хватает для прямой стенки и не упирается в лимит вложенности 128
segments = 96; // [24:8:192] Сегментов по окружности (движок может уменьшить под бюджет)

// ---------- Производные размеры ----------
rb = bottom_diameter / 2;
rt = top_diameter / 2;
psteps = max(8, min(48, floor(profile_steps)));
inner_steps = psteps;
wall = max(0.8, min(wall_thickness, rb * 0.45));
chamfer_h = max(0, min(base_chamfer, height * 0.35, rb * 0.6));
rim = vase_mode
  ? max(0, min(rim_round, rt * 0.3))
  : max(0, min(rim_round, max(0, wall - 0.6)));
rim_h = max(chamfer_h + 1, height - rim);
z_floor = max(0.4, min(bottom_thickness, height * 0.5, rim_h - 1));
rim_seg = max(2, min(8, ceil(rim * 6)));
fr0 = max(0, min(floor_fillet, (rim_h - z_floor) * 0.45));
floor_r = max(0, min(fr0, rb + (rt - rb) * ((z_floor + fr0) / height) + barrel * sin(180 * (z_floor + fr0) / height) - wall - 1.2));
floor_seg = max(2, min(10, ceil(floor_r * 6)));

// Внешний радиус стенки на высоте z: лёгкая конусность + плавная «бочка».
r_wall_top = rb + (rt - rb) * (rim_h / height) + barrel * sin(180 * rim_h / height);
inner_top = r_wall_top - wall;
z_inner_bottom = z_floor + floor_r;
r_wall_floor = rb + (rt - rb) * (z_inner_bottom / height) + barrel * sin(180 * z_inner_bottom / height) - wall;
bottom_r = rb + (rt - rb) * (chamfer_h / height) + barrel * sin(180 * chamfer_h / height) - chamfer_h;

// Бюджет ядра вращения: не более 128 точек профиля и n*segments*2 <= 20000.
profile_len = vase_mode ? psteps + rim_seg + 4 : psteps + inner_steps + rim_seg + floor_seg + 5;
nseg = max(24, floor(segments));
nseg_eff = max(3, min(nseg, floor(10000 / profile_len)));

// ---------- Профиль (r, z) и вращение ----------
// Профиль собирается рекурсивными модулями без пользовательских функций и list comprehensions,
// чтобы файл открывался в стандартном профиле вьюера `openscad-viewer-subset@1`.
module emit_profile(profile) {
  rotate_extrude(angle = 360, convexity = 8, $fn = nseg_eff)
    polygon(points = profile);
}

module emit_floor(pts) {
  emit_profile(concat(pts, [[0, z_floor]]));
}

module floor_stage(i, pts) {
  if (floor_r <= 0) {
    emit_floor(concat(pts, [[r_wall_floor, z_floor]]));
  } else if (i > floor_seg) {
    emit_floor(pts);
  } else {
    a = -90 * i / floor_seg;
    x = r_wall_floor - floor_r + floor_r * cos(a);
    z = z_floor + floor_r + floor_r * sin(a);
    floor_stage(i + 1, concat(pts, [[x, z]]));
  }
}

module inner_stage(i, pts) {
  if (i > inner_steps - 1) {
    floor_stage(0, pts);
  } else {
    z = height + (z_inner_bottom - height) * i / inner_steps;
    r = z >= rim_h
      ? inner_top
      : rb + (rt - rb) * (z / height) + barrel * sin(180 * z / height) - wall;
    inner_stage(i + 1, concat(pts, [[r, z]]));
  }
}

module top_stage(pts) {
  if (vase_mode) {
    emit_profile(concat(pts, [[0, height]]));
  } else {
    inner_stage(1, concat(pts, [[inner_top, height]]));
  }
}

module rim_stage(i, pts) {
  if (rim <= 0 || i > rim_seg) {
    top_stage(pts);
  } else {
    a = 90 * i / rim_seg;
    x = r_wall_top - rim + rim * cos(a);
    z = rim_h + rim * sin(a);
    rim_stage(i + 1, concat(pts, [[x, z]]));
  }
}

module wall_stage(i, pts) {
  if (i > psteps) {
    rim_stage(1, pts);
  } else {
    z = chamfer_h + (rim_h - chamfer_h) * i / psteps;
    r = rb + (rt - rb) * (z / height) + barrel * sin(180 * z / height);
    wall_stage(i + 1, concat(pts, [[r, z]]));
  }
}

// Дно: плоский диск и фаска 45° от кромки диска к стенке. При chamfer_h = 0
// точка (bottom_r, 0) уже задана, поэтому стенка начинается с i = 1.
module profile_start() {
  wall_stage(chamfer_h > 0 ? 0 : 1, [[0, 0], [bottom_r, 0]]);
}

profile_start();
