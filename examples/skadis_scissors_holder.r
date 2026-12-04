// @rush/1
// Держатель IKEA SKADIS для ножниц — крепление и крючок 1-в-1 из skadis-dovetail.r
// part: 0 — сборка, 1 — держатель вертикально, 2 — крючок на плоской стороне
segments 40
param part = 0 range 0..2
param width = 80 range 60..200
param height = 50 range 46..90
param back_thickness = 7 range 7..12
param corner_r = 20 range 6..30
param tray_h = 18 range 12..35
param tray_d = 27 range 20..50
param tray_w_bottom = 50 range 30..200
param wall = 3 range 2..6
param pocket_d = 16 range 8..35
param fillet = 2.5 range 1..6
param hook_count = 2 range 2..5
param hook_spacing_steps = 1 range 1..4
param mount_top_offset = 14 range 12..30
param fit = 0.25 range 0.15..0.4
param friction_ridge_enabled = 1 range 0..1

mount_shift = height - mount_top_offset - 66
hook_span = (hook_count - 1) * 40 * hook_spacing_steps
positions = [for i in 0..<hook_count => -hook_span / 2 + i * 40 * hook_spacing_steps]
assert width.atLeast(hook_span + 28).message("Box too narrow for hooks")
assert height.atLeast(mount_top_offset + 36)
assert tray_d.atLeast(back_thickness + pocket_d + wall)
assert [hook_count, hook_spacing_steps, part, friction_ridge_enabled].all(n => n % 1 == 0)

// Задняя пластина и трапециевидный карман со скруглёнными внутренними углами (Y=0 — спинка к доске, +Y — вперёд)
trap2d = polygon([[-tray_w_bottom / 2, 0], [tray_w_bottom / 2, 0], [width / 2, tray_h], [-width / 2, tray_h]])
top2d = hull(
  rect([width, height - corner_r - tray_h]).move(x: -width / 2, y: tray_h),
  circle(corner_r).move(x: width / 2 - corner_r, y: height - corner_r),
  circle(corner_r).move(x: corner_r - width / 2, y: height - corner_r)
)
plate = union(trap2d, top2d).extrude(back_thickness).rotate([90, 0, 0]).move(0, back_thickness, 0)
tray_outer = trap2d.extrude(tray_d).rotate([90, 0, 0]).move(0, tray_d, 0)

fbar = box(width, fillet, fillet).move(-width / 2, back_thickness, tray_h)
fcyl = cylinder(fillet, width + 2).rotate([0, 90, 0]).move(-width / 2 - 1, back_thickness + fillet, tray_h + fillet)
junction_fillet = fbar.subtract(fcyl)

k = (width - tray_w_bottom) / 2 / tray_h
iw0 = tray_w_bottom / 2 - wall - k
iw1 = width / 2 - wall + k * (1 + fillet / tray_h)
slab0 = rect([2 * iw0 - 2 * fillet, pocket_d - 2 * fillet]).move(x: fillet - iw0, y: fillet).offset(fillet).extrude(0.1).move(0, back_thickness, -1)
slab1 = rect([2 * iw1 - 2 * fillet, pocket_d - 2 * fillet]).move(x: fillet - iw1, y: fillet).offset(fillet).extrude(0.1).move(0, back_thickness, tray_h + fillet + 1)
pocket = hull(slab0, slab1)

// Точная копия направляющей и крючка из examples/skadis-box/skadis-dovetail.r (со скруглением внутренних углов паза)
fn mounted shape: Geometry, dx: f64 = 0 ret [for x in positions => shape.move(x + dx, 0, 0)]

r_in = 0.6
male_raw = polygon([[-2.2, 0], [2.2, 0], [6.2, 4], [-2.2, 4]])
male = male_raw.offset(delta: -r_in).offset(r_in)
roof = polygon([[-3, -2], [8, -2], [8, 66 + mount_shift], [-3, 77 + mount_shift]])
  .extrude(40).rotate([90, 0, 90]).move(-20, 0, 0)
throat2d = rect([4.4 + 2 * fit, 3.1 + r_in]).move(x: -2.2 - fit, y: -3 - r_in).offset(delta: -r_in).offset(r_in)
channel = union(
  male_raw.offset(delta: fit - r_in).offset(r_in).extrude(height + 1).move(0, 0, -1).intersection(roof),
  throat2d.extrude(67.3 + mount_shift + 1).move(0, 0, -1)
)

body = union(plate, tray_outer, junction_fillet).subtract(pocket, union(mounted(channel)))

blade = union([for (w, h, x, y) in [[12.6, 4, -9.6, 62], [4, 12, -9.6, 54], [3, 24, 0, 42]] => rect([w, h]).move(x, y, 0)])
  .offset(0.7).offset(delta: -0.7).extrude(4.4).rotate([90, 0, 90]).move(-2.2, 0, mount_shift)
ridge = friction_ridge_enabled ? hull([for (w, h, z) in [[0.01, 0.1, 46], [0.65, 4, 48], [0.01, 0.1, 54]] => box(w, 0.6, h).move(4.2, 2, z)]) : union([])
neck = male.extrude(36).move(0, 0, 42 + mount_shift).intersection(roof.move(0, 0, -fit))
hook = union(ridge.move(0, 0, mount_shift), neck, blade)

show match part
  1 => body
  2 => hook.move(0, 0, -42 - mount_shift).rotate([0, -90, 0]).move(10, 0, 2.2)
  _ => [body, mounted(hook)]
