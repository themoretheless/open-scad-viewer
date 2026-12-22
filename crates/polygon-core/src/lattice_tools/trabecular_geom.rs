//! Shared polygon clipping, rounding, Gothic roof arches, rim-notch warping,
//! and obstacle-clipping primitives for the unified `viewer_voronoi` lattice engine.

pub type Pt = [f64; 2];

#[derive(Clone, Copy, Debug)]
pub struct BBox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct RimNotchSpec {
    pub u_center: f64,
    pub top_y: f64,
    pub nw: f64,
    pub nd: f64,
    pub pad: f64,
}

#[derive(Clone, Debug)]
pub struct CoupleWallsSpec {
    pub perimeter: f64,
    pub s_shift: f64,
    pub span_x: f64,
    pub side_span: f64,
    pub corner_arc: f64,
    pub inner_r: f64,
    pub cx: f64,
    pub cy_back: f64,
    pub cy_front: f64,
    pub wall_overhang: f64,
    pub wall_cell: f64,
    pub wall_rib: f64,
    pub wall_jitter: f64,
    pub wall_seed: f64,
    pub wall_height: Option<f64>,
    /// Cell corner radius of the walls; the floor radius when absent.
    pub wall_radius: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct FinalizeWallCellOptions<'a> {
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub rib: f64,
    pub overhang: f64,
    pub slope: f64,
    pub frame: f64,
    pub radius: f64,
    pub max_segs: usize,
    pub keep_out: &'a [[f64; 4]],
    pub notches: &'a [RimNotchSpec],
    pub open_left: bool,
    pub open_right: bool,
    pub open_bottom: bool,
}

pub(crate) fn fract_floor(x: f64) -> f64 {
    x - x.floor()
}

pub(crate) fn hash2(u: f64, v: f64, seed: f64, off: f64) -> f64 {
    fract_floor((u * 127.1 + v * 311.7 + seed * 91.3 + off).sin() * 43758.5453) - 0.5
}

pub(crate) fn wrap_mod(n: f64, period: f64) -> f64 {
    ((n % period) + period) % period
}

pub fn signed_area(poly: &[Pt]) -> f64 {
    if poly.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        sum += a[0] * b[1] - a[1] * b[0];
    }
    sum * 0.5
}

pub fn bbox_of_poly(poly: &[Pt]) -> BBox {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &[x, y] in poly {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    BBox {
        min_x,
        min_y,
        max_x,
        max_y,
        width: max_x - min_x,
        height: max_y - min_y,
    }
}

pub fn sanitize_and_ccw(poly: &[Pt], eps: f64) -> Vec<Pt> {
    let mut clean: Vec<Pt> = Vec::with_capacity(poly.len());
    for &pt in poly {
        if !pt[0].is_finite() || !pt[1].is_finite() {
            return Vec::new();
        }
        if let Some(&last) = clean.last()
            && (pt[0] - last[0]).hypot(pt[1] - last[1]) < eps
        {
            continue;
        }
        clean.push(pt);
    }
    while clean.len() >= 2 {
        let first = clean[0];
        let last = clean[clean.len() - 1];
        if (first[0] - last[0]).hypot(first[1] - last[1]) < eps {
            clean.pop();
        } else {
            break;
        }
    }
    if clean.len() >= 3 && signed_area(&clean) < 0.0 {
        clean.reverse();
    }
    clean
}

pub(crate) fn prune_collinear(poly: &[Pt], tol: f64) -> Vec<Pt> {
    if poly.len() <= 3 {
        return poly.to_vec();
    }
    let mut pts = poly.to_vec();
    let mut changed = true;
    while changed && pts.len() > 3 {
        changed = false;
        let len = pts.len();
        for i in 0..len {
            let prev = pts[(i + len - 1) % len];
            let curr = pts[i];
            let next = pts[(i + 1) % len];
            let dx = next[0] - prev[0];
            let dy = next[1] - prev[1];
            let chord = dx.hypot(dy);
            if chord < 1e-4 {
                pts.remove(i);
                changed = true;
                break;
            }
            let ux = curr[0] - prev[0];
            let uy = curr[1] - prev[1];
            let vx = next[0] - curr[0];
            let vy = next[1] - curr[1];
            if ux * vx + uy * vy <= 0.0 {
                continue;
            }
            let perp_dist = (dx * uy - dy * ux).abs() / chord;
            if perp_dist < tol {
                pts.remove(i);
                changed = true;
                break;
            }
        }
    }
    pts
}

pub fn clip_half_plane(poly: &[Pt], n: [f64; 2], d: f64) -> Vec<Pt> {
    if poly.len() < 3 {
        return Vec::new();
    }
    let mut result = Vec::with_capacity(poly.len() + 2);
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let da = a[0] * n[0] + a[1] * n[1] - d;
        let db = b[0] * n[0] + b[1] * n[1] - d;
        if da <= 1e-9 {
            result.push(a);
        }
        if (da < 0.0) != (db < 0.0) {
            let t = da / (da - db);
            result.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    result
}

pub(crate) fn inset_cell(poly: &[Pt], distance: f64) -> Vec<Pt> {
    if distance <= 0.0 {
        return sanitize_and_ccw(poly, 1e-5);
    }
    let ccw = sanitize_and_ccw(poly, 1e-5);
    let mut result = ccw.clone();
    for i in 0..ccw.len() {
        if result.len() < 3 {
            break;
        }
        let a = ccw[i];
        let b = ccw[(i + 1) % ccw.len()];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = dx.hypot(dy);
        if len < 1e-8 {
            continue;
        }
        let nx = dy / len;
        let ny = -dx / len;
        result = clip_half_plane(&result, [nx, ny], a[0] * nx + a[1] * ny - distance);
    }
    sanitize_and_ccw(&result, 1e-5)
}

pub fn clip_overhang_roof(poly: &[Pt], angle_deg: f64) -> Vec<Pt> {
    if poly.len() < 3 || angle_deg <= 0.0 {
        return sanitize_and_ccw(poly, 1e-5);
    }
    let alpha = (angle_deg.to_radians().tan() * 0.82).atan();
    let mut y_top = f64::NEG_INFINITY;
    for &[_, y] in poly {
        y_top = y_top.max(y);
    }
    let mut x_min_top = f64::INFINITY;
    let mut x_max_top = f64::NEG_INFINITY;
    for &[x, y] in poly {
        if y >= y_top - 1e-6 {
            x_min_top = x_min_top.min(x);
            x_max_top = x_max_top.max(x);
        }
    }
    let x_apex = 0.5 * (x_min_top + x_max_top);
    let (s, c) = alpha.sin_cos();
    let out = clip_half_plane(poly, [-c, s], -c * x_apex + s * y_top);
    let out = clip_half_plane(&out, [c, s], c * x_apex + s * y_top);
    sanitize_and_ccw(&out, 1e-6)
}

fn point_in_poly(poly: &[Pt], pt: Pt) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let [xi, yi] = poly[i];
        let [xj, yj] = poly[j];
        if (yi > pt[1]) != (yj > pt[1]) && pt[0] < ((xj - xi) * (pt[1] - yi)) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn segment_intersects_rect(a: Pt, b: Pt, r: [f64; 4]) -> bool {
    let mut t0 = 0.0_f64;
    let mut t1 = 1.0_f64;
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    for (p, q) in [
        (-dx, a[0] - r[0]),
        (dx, r[2] - a[0]),
        (-dy, a[1] - r[1]),
        (dy, r[3] - a[1]),
    ] {
        if p.abs() <= 1e-12 {
            if q < 0.0 {
                return false;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return false;
            }
        }
    }
    if t1 - t0 <= 1e-6 {
        return false;
    }
    let tm = 0.5 * (t0 + t1);
    let mx = a[0] + tm * dx;
    let my = a[1] + tm * dy;
    mx > r[0] + 1e-6 && mx < r[2] - 1e-6 && my > r[1] + 1e-6 && my < r[3] - 1e-6
}

pub fn overlaps_keep_out(poly: &[Pt], rect: [f64; 4]) -> bool {
    let r = [
        rect[0].min(rect[2]),
        rect[1].min(rect[3]),
        rect[0].max(rect[2]),
        rect[1].max(rect[3]),
    ];
    if r[2] - r[0] <= 1e-6 || r[3] - r[1] <= 1e-6 {
        return false;
    }
    let bb = bbox_of_poly(poly);
    for &[x, y] in poly {
        if x > r[0] + 1e-6 && x < r[2] - 1e-6 && y > r[1] + 1e-6 && y < r[3] - 1e-6 {
            return true;
        }
    }
    if bb.max_x <= r[0] + 1e-6
        || bb.min_x >= r[2] - 1e-6
        || bb.max_y <= r[1] + 1e-6
        || bb.min_y >= r[3] - 1e-6
    {
        return false;
    }
    let probes = [
        [r[0], r[1]],
        [r[2], r[1]],
        [r[2], r[3]],
        [r[0], r[3]],
        [0.5 * (r[0] + r[2]), 0.5 * (r[1] + r[3])],
    ];
    if probes.iter().any(|&pt| point_in_poly(poly, pt)) {
        return true;
    }
    (0..poly.len()).any(|i| segment_intersects_rect(poly[i], poly[(i + 1) % poly.len()], r))
}

#[allow(clippy::too_many_arguments)]
fn build_gothic_roof_arch(
    curr: Pt,
    udx: f64,
    udy: f64,
    lu: f64,
    vdx: f64,
    vdy: f64,
    lv: f64,
    tan_half: f64,
    radius: f64,
    overhang_deg: f64,
    sin_limit: f64,
    max_segs: usize,
) -> Option<Vec<Pt>> {
    if udy >= -1e-4 || vdy >= -1e-4 {
        return None;
    }
    let alpha_max = (overhang_deg - 0.25).to_radians();
    if alpha_max <= 0.08 {
        return None;
    }
    let s_lim = alpha_max.tan();
    let r0 = udx / -udy;
    let r1 = -vdx / -vdy;
    if r0 >= s_lim - 0.01 || r1 >= s_lim - 0.01 {
        return None;
    }
    let t0 = ((radius * 1.6) / tan_half.max(0.35)).min(0.48 * lu);
    let t1 = ((radius * 1.6) / tan_half.max(0.35)).min(0.48 * lv);
    let h_sub = (-udy * 0.72 * t0).min(-vdy * 0.72 * t1);
    if h_sub <= 0.04 {
        return None;
    }
    let s_r = h_sub / -udy;
    let s_l = h_sub / -vdy;
    let cr_x = curr[0] + udx * s_r;
    let cl_x = curr[0] + vdx * s_l;
    let y_ctrl = curr[1] - h_sub;
    if cr_x - cl_x <= 0.04 {
        return None;
    }
    let x_m = 0.5 * (cr_x + cl_x);
    let y_m = y_ctrl + (cr_x - cl_x) / (2.0 * s_lim);
    if y_m <= y_ctrl + 0.01 || y_m >= curr[1] {
        return None;
    }
    let a_x = curr[0] + udx * t0;
    let a_y = curr[1] + udy * t0;
    let b_x = curr[0] + vdx * t1;
    let b_y = curr[1] + vdy * t1;
    let half_segs = ((max_segs as f64 * 0.5).round() as usize).clamp(2, 3);
    let max_cap_by_ctrl = (0.45 * (cr_x - cl_x)) / alpha_max.cos();
    let r_cap = if overhang_deg >= 40.0 {
        if max_segs >= 4 {
            (radius * 0.78).min(2.5).min(max_cap_by_ctrl)
        } else {
            0.75_f64.min(max_cap_by_ctrl)
        }
    } else {
        0.0
    };
    let cap_shift = if r_cap > 0.15 { r_cap / alpha_max.tan() } else { 0.0 };
    let m_rx = x_m + cap_shift * alpha_max.sin();
    let m_ry = y_m - cap_shift * alpha_max.cos();
    let m_lx = x_m - cap_shift * alpha_max.sin();
    let m_ly = m_ry;
    let mut pts = Vec::with_capacity(half_segs * 2 + 12);
    for k in 0..=half_segs {
        let s = k as f64 / half_segs as f64;
        let om = 1.0 - s;
        pts.push([
            om * om * a_x + 2.0 * om * s * cr_x + s * s * m_rx,
            om * om * a_y + 2.0 * om * s * y_ctrl + s * s * m_ry,
        ]);
    }
    if r_cap > 0.15 {
        let y_center = y_m - r_cap / alpha_max.sin();
        let cap_segs = ((r_cap * (std::f64::consts::PI - 2.0 * alpha_max)) / 0.34)
            .ceil()
            .max(4.0) as usize;
        for k in 1..cap_segs {
            let th = alpha_max + ((std::f64::consts::PI - 2.0 * alpha_max) * k as f64) / cap_segs as f64;
            pts.push([x_m + r_cap * th.cos(), y_center + r_cap * th.sin()]);
        }
        pts.push([m_lx, m_ly]);
    }
    for k in 1..=half_segs {
        let s = k as f64 / half_segs as f64;
        let om = 1.0 - s;
        pts.push([
            om * om * m_lx + 2.0 * om * s * cl_x + s * s * b_x,
            om * om * m_ly + 2.0 * om * s * y_ctrl + s * s * b_y,
        ]);
    }
    for k in 1..pts.len() {
        let p_prev = pts[k - 1];
        let pt = pts[k];
        let dx = pt[0] - p_prev[0];
        let dy = pt[1] - p_prev[1];
        let len = dx.hypot(dy);
        let min_len = if r_cap > 0.15 { 0.39 } else { 1e-6 };
        if len > min_len && -dx / len > sin_limit {
            return None;
        }
    }
    Some(pts)
}

pub fn round_voronoi_cell(
    poly: &[Pt],
    radius: f64,
    overhang_deg: f64,
    max_segs: usize,
    skip_vertex: Option<&dyn Fn(usize) -> bool>,
) -> Vec<Pt> {
    let n = poly.len();
    if n < 3 || radius <= 1e-4 {
        return poly.to_vec();
    }
    let sin_limit = if overhang_deg > 0.0 {
        (overhang_deg + 0.05).to_radians().sin()
    } else {
        2.0
    };
    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        if skip_vertex.is_some_and(|skip| skip(i)) {
            out.push(poly[i]);
            continue;
        }
        let prev = poly[(i + n - 1) % n];
        let curr = poly[i];
        let next = poly[(i + 1) % n];
        let ux = prev[0] - curr[0];
        let uy = prev[1] - curr[1];
        let vx = next[0] - curr[0];
        let vy = next[1] - curr[1];
        let lu = ux.hypot(uy);
        let lv = vx.hypot(vy);
        if lu < 1e-4 || lv < 1e-4 {
            out.push(curr);
            continue;
        }
        let udx = ux / lu;
        let udy = uy / lu;
        let vdx = vx / lv;
        let vdy = vy / lv;
        let cos_a = (udx * vdx + udy * vdy).clamp(-0.99999, 0.99999);
        let angle = cos_a.acos();
        let half = 0.5 * angle;
        let tan_half = half.tan();
        if tan_half <= 1e-4 || angle > std::f64::consts::PI - 1e-3 {
            out.push(curr);
            continue;
        }
        let t = (radius / tan_half).min(0.48 * lu.min(lv));
        let eff_r = t * tan_half;
        if eff_r <= 0.05 {
            out.push(curr);
            continue;
        }
        let bx = udx + vdx;
        let by = udy + vdy;
        let bl = bx.hypot(by);
        if bl <= 1e-6 {
            out.push(curr);
            continue;
        }
        let dist = eff_r / half.sin();
        let cx = curr[0] + (bx / bl) * dist;
        let cy = curr[1] + (by / bl) * dist;
        let p0x = curr[0] + udx * t;
        let p0y = curr[1] + udy * t;
        let p1x = curr[0] + vdx * t;
        let p1y = curr[1] + vdy * t;
        let a0 = (p0y - cy).atan2(p0x - cx);
        let a1 = (p1y - cy).atan2(p1x - cx);
        let mut da = a1 - a0;
        while da <= -std::f64::consts::PI {
            da += std::f64::consts::TAU;
        }
        while da > std::f64::consts::PI {
            da -= std::f64::consts::TAU;
        }
        let segs = ((da.abs() * eff_r) / 0.25)
            .ceil()
            .max(2.0)
            .min(max_segs.max(2) as f64) as usize;
        let mut arc: Vec<Pt> = Vec::with_capacity(segs + 1);
        let mut safe = true;
        for s in 0..=segs {
            let th = a0 + da * (s as f64 / segs as f64);
            let pt = [cx + eff_r * th.cos(), cy + eff_r * th.sin()];
            if s > 0 && overhang_deg > 0.0 {
                let p_prev = arc[s - 1];
                let dx = pt[0] - p_prev[0];
                let dy = pt[1] - p_prev[1];
                let len = dx.hypot(dy);
                if len > 1e-6 && -dx / len > sin_limit {
                    safe = false;
                    break;
                }
            }
            arc.push(pt);
        }
        if safe {
            out.extend(arc);
        } else if let Some(gothic) = build_gothic_roof_arch(
            curr,
            udx,
            udy,
            lu,
            vdx,
            vdy,
            lv,
            tan_half,
            radius,
            overhang_deg,
            sin_limit,
            max_segs,
        ) {
            out.extend(gothic);
        } else {
            out.push(curr);
        }
    }
    out
}

pub(crate) fn extend_bottom_chords(poly: &[Pt], y_line: f64, drop: f64, eps: f64) -> Vec<Pt> {
    let n = poly.len();
    if n < 3 {
        return poly.to_vec();
    }
    let on_bot: Vec<bool> = poly.iter().map(|pt| (pt[1] - y_line).abs() <= eps).collect();
    let Some(start) = on_bot.iter().position(|&b| !b) else {
        return poly.to_vec();
    };
    if !on_bot.iter().any(|&b| b) {
        return poly.to_vec();
    }
    let mut out = Vec::with_capacity(n + 4);
    let mut i = 0;
    while i < n {
        let idx = (start + i) % n;
        if !on_bot[idx] {
            out.push(poly[idx]);
            i += 1;
        } else {
            let first_pt = poly[idx];
            let mut last_pt = first_pt;
            while i < n && on_bot[(start + i) % n] {
                last_pt = poly[(start + i) % n];
                i += 1;
            }
            if (last_pt[0] - first_pt[0]).abs() > 0.02 {
                out.extend([
                    [first_pt[0], y_line],
                    [first_pt[0], y_line - drop],
                    [last_pt[0], y_line - drop],
                    [last_pt[0], y_line],
                ]);
            } else {
                out.push(first_pt);
            }
        }
    }
    out
}

