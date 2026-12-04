//! Coupled floor-to-wall Voronoi lattice generation so floor perimeter struts and
//! cell mouths align continuously with all four walls and curved corners.

use super::trabecular_geom::{
    CoupleWallsSpec, Pt, bbox_of_poly, clip_half_plane, hash2, inset_cell, overlaps_keep_out,
    prune_collinear, round_voronoi_cell, sanitize_and_ccw, signed_area, wrap_mod,
};
use super::wall_clipping::clip_to_inner_cavity;

#[derive(Clone, Debug)]
pub struct CoupledFloorOptions<'a> {
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub cell: f64,
    pub rib: f64,
    pub seed: f64,
    pub jitter: f64,
    pub gradient: f64,
    pub radius: f64,
    pub keep_out: &'a [[f64; 4]],
}

fn gamma_and_normal_on_inner_cavity(
    s_raw: f64,
    min: [f64; 2],
    max: [f64; 2],
    spec: &CoupleWallsSpec,
) -> (Pt, Pt) {
    let x_l = min[0];
    let x_r = max[0];
    let y_b = min[1];
    let y_f = max[1];
    let inner_r = spec.inner_r;
    let mut s = wrap_mod(s_raw, spec.perimeter);
    if s < spec.span_x {
        return ([x_l + inner_r + s, y_b], [0.0, -1.0]);
    }
    s -= spec.span_x;
    if s < spec.corner_arc {
        let a = if spec.corner_arc > 0.0 {
            (s / spec.corner_arc) * std::f64::consts::FRAC_PI_2
        } else {
            0.0
        };
        return (
            [x_r - inner_r + inner_r * a.sin(), y_b + inner_r - inner_r * a.cos()],
            [a.sin(), -a.cos()],
        );
    }
    s -= spec.corner_arc;
    if s < spec.side_span {
        return ([x_r, y_b + inner_r + s], [1.0, 0.0]);
    }
    s -= spec.side_span;
    if s < spec.corner_arc {
        let a = if spec.corner_arc > 0.0 {
            (s / spec.corner_arc) * std::f64::consts::FRAC_PI_2
        } else {
            0.0
        };
        return (
            [x_r - inner_r + inner_r * a.cos(), y_f - inner_r + inner_r * a.sin()],
            [a.cos(), a.sin()],
        );
    }
    s -= spec.corner_arc;
    if s < spec.span_x {
        return ([x_r - inner_r - s, y_f], [0.0, 1.0]);
    }
    s -= spec.span_x;
    if s < spec.corner_arc {
        let a = if spec.corner_arc > 0.0 {
            (s / spec.corner_arc) * std::f64::consts::FRAC_PI_2
        } else {
            0.0
        };
        return (
            [x_l + inner_r - inner_r * a.sin(), y_f - inner_r + inner_r * a.cos()],
            [-a.sin(), a.cos()],
        );
    }
    s -= spec.corner_arc;
    if s < spec.side_span {
        return ([x_l, y_f - inner_r - s], [-1.0, 0.0]);
    }
    s -= spec.side_span;
    let a = if spec.corner_arc > 0.0 {
        (s / spec.corner_arc) * std::f64::consts::FRAC_PI_2
    } else {
        0.0
    };
    (
        [x_l + inner_r - inner_r * a.cos(), y_b + inner_r - inner_r * a.sin()],
        [-a.cos(), -a.sin()],
    )
}

fn gamma_on_inner_cavity(s_raw: f64, min: [f64; 2], max: [f64; 2], spec: &CoupleWallsSpec) -> Pt {
    gamma_and_normal_on_inner_cavity(s_raw, min, max, spec).0
}

fn dist_to_inner_cavity(px: f64, py: f64, min: [f64; 2], max: [f64; 2], inner_r: f64) -> f64 {
    let qx = px.clamp(min[0] + inner_r, max[0] - inner_r);
    let qy = py.clamp(min[1] + inner_r, max[1] - inner_r);
    if px != qx && py != qy {
        inner_r - (px - qx).hypot(py - qy)
    } else {
        (px - min[0])
            .min(max[0] - px)
            .min(py - min[1])
            .min(max[1] - py)
    }
}

pub(crate) fn normalize_wall_openings(
    openings: &[[f64; 2]],
    perimeter: f64,
) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = openings
        .iter()
        .filter(|&&[a, b]| b - a > 0.05)
        .map(|&[a, b]| {
            let a_norm = wrap_mod(a, perimeter);
            [a_norm, a_norm + (b - a)]
        })
        .collect();
    out.sort_by(|u, v| u[0].total_cmp(&v[0]));
    if out.len() >= 2 && out[0][0] < 1e-3 && out[out.len() - 1][1] > perimeter - 1e-3 {
        let first = out.remove(0);
        let last_idx = out.len() - 1;
        out[last_idx][1] = perimeter + first[1];
    }
    out
}

fn is_simple_polygon(poly: &[Pt]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let orient = |a: Pt, b: Pt, c: Pt| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        for j in (i + 2)..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let c = poly[j];
            let d = poly[(j + 1) % n];
            if a[0].max(b[0]) < c[0].min(d[0])
                || c[0].max(d[0]) < a[0].min(b[0])
                || a[1].max(b[1]) < c[1].min(d[1])
                || c[1].max(d[1]) < a[1].min(b[1])
            {
                continue;
            }
            let o1 = orient(a, b, c);
            let o2 = orient(a, b, d);
            let o3 = orient(c, d, a);
            let o4 = orient(c, d, b);
            if ((o1 > 1e-8 && o2 < -1e-8) || (o1 < -1e-8 && o2 > 1e-8))
                && ((o3 > 1e-8 && o4 < -1e-8) || (o3 < -1e-8 && o4 > 1e-8))
            {
                return false;
            }
        }
    }
    true
}

fn funnel_perimeter_cell(
    inset: &[Pt],
    s0: f64,
    s1: f64,
    o: &CoupledFloorOptions<'_>,
    spec: &CoupleWallsSpec,
    max_segs: usize,
) -> Option<Vec<Pt>> {
    let (g0_p, g0_n) = gamma_and_normal_on_inner_cavity(s0, o.min, o.max, spec);
    let (g1_p, g1_n) = gamma_and_normal_on_inner_cavity(s1, o.min, o.max, spec);
    let is_straight_wall = g0_n[0] * g1_n[0] + g0_n[1] * g1_n[1] > 0.999;
    let d_blend = if is_straight_wall {
        2.0
    } else if spec.inner_r > 0.0 {
        (spec.inner_r * 0.55).clamp(0.6, 2.0)
    } else {
        1.8
    };
    if o.max[0] - o.min[0] <= 2.0 * d_blend + 0.5 || o.max[1] - o.min[1] <= 2.0 * d_blend + 0.5 {
        return None;
    }
    let core_min = [o.min[0] + d_blend, o.min[1] + d_blend];
    let core_max = [o.max[0] - d_blend, o.max[1] - d_blend];
    let core_r = (spec.inner_r - d_blend).max(0.0);
    let core = clip_to_inner_cavity(inset, core_min, core_max, core_r);
    if core.len() < 3 {
        return None;
    }
    let on_core: Vec<bool> = core
        .iter()
        .map(|pt| dist_to_inner_cavity(pt[0], pt[1], core_min, core_max, core_r).abs() <= 0.06)
        .collect();
    if !on_core.iter().any(|&b| b) || on_core.iter().all(|&b| b) {
        return None;
    }
    let n = core.len();
    let mut run_count = 0usize;
    let mut run_start = 0usize;
    let mut run_end = 0usize;
    for i in 0..n {
        let prev_on = on_core[(i + n - 1) % n];
        let curr_on = on_core[i];
        let next_on = on_core[(i + 1) % n];
        if !prev_on && curr_on {
            run_count += 1;
            run_start = i;
        }
        if curr_on && !next_on {
            run_end = i;
        }
    }
    if run_count != 1 {
        return None;
    }
    let mut ordered_interior = Vec::with_capacity(n);
    let mut idx = (run_end + 1) % n;
    while idx != run_start {
        ordered_interior.push(core[idx]);
        idx = (idx + 1) % n;
    }
    if ordered_interior.is_empty() {
        return None;
    }
    let q_start = core[run_start];
    let q_end = core[run_end];
    let k_steps = ((s1 - s0) / 3.0).ceil().clamp(2.0, 6.0) as usize;
    let mut outer_arc = Vec::with_capacity(k_steps + 1);
    for k in 0..=k_steps {
        let (gt_p, gt_n) = gamma_and_normal_on_inner_cavity(
            s0 + ((s1 - s0) * k as f64) / k_steps as f64,
            o.min,
            o.max,
            spec,
        );
        outer_arc.push([gt_p[0] + 1.2 * gt_n[0], gt_p[1] + 1.2 * gt_n[1]]);
    }
    let d_collar = if is_straight_wall { 0.55 } else { 0.0 };
    let m0 = if d_collar > 0.0 {
        [g0_p[0] - d_collar * g0_n[0], g0_p[1] - d_collar * g0_n[1]]
    } else {
        g0_p
    };
    let m1 = if d_collar > 0.0 {
        [g1_p[0] - d_collar * g1_n[0], g1_p[1] - d_collar * g1_n[1]]
    } else {
        g1_p
    };
    let build_candidate = |p0: Pt, p1: Pt| -> Vec<Pt> {
        let mut v = Vec::with_capacity(ordered_interior.len() + outer_arc.len() + 4);
        v.extend_from_slice(&ordered_interior);
        v.push(q_start);
        v.push(p0);
        v.extend_from_slice(&outer_arc);
        v.push(p1);
        v.push(q_end);
        v
    };
    let candidate = build_candidate(m0, m1);
    let raw_funneled = if d_collar > 0.0
        && (signed_area(&candidate) <= o.rib * o.rib * 0.5 || !is_simple_polygon(&candidate))
    {
        build_candidate(g0_p, g1_p)
    } else {
        candidate
    };
    if signed_area(&raw_funneled) <= o.rib * o.rib * 0.5 || !is_simple_polygon(&raw_funneled) {
        return None;
    }
    let mouth_start = ordered_interior.len() + 1;
    let mouth_end = mouth_start + outer_arc.len() + 1;
    let skip = |v_idx: usize| v_idx >= mouth_start && v_idx <= mouth_end;
    let rounded = round_voronoi_cell(&raw_funneled, o.radius, 0.0, max_segs, Some(&skip));
    let clean = prune_collinear(&sanitize_and_ccw(&rounded, 0.02), 1e-3);
    if clean.len() < 3 || signed_area(&clean).abs() <= o.rib * o.rib * 0.5 {
        return None;
    }
    Some(clean)
}

pub(crate) fn compute_trabecular_wall_rib_s(spec: &CoupleWallsSpec) -> Vec<f64> {
    let j_scale = (spec.wall_jitter / 0.7).clamp(0.0, 1.4);
    let mut ribs = Vec::new();
    if spec.wall_overhang > 0.0 {
        let wall_h = spec.wall_height.unwrap_or(75.0).max(1.0);
        let local_ratio = (spec.wall_overhang.to_radians().tan() * 0.9).max(0.25);
        let eff_cell = (26.0 + spec.wall_cell).clamp(30.0, 40.0);
        let rows = (wall_h / (eff_cell * 0.65)).ceil().clamp(1.0, 80.0);
        let ch = wall_h / (0.542 * rows + 0.72);
        let cw_nom = (ch * 0.56).min((spec.wall_rib * 2.8).max(eff_cell * 0.8)) * local_ratio;
        let period_cols = (spec.perimeter / cw_nom.max(1.0)).round().max(4.0) as i32;
        let period_u = (period_cols * 2) as f64;
        let cw = spec.perimeter / period_cols as f64;
        let node = |ix: i32, jy: i32| -> [f64; 2] {
            let ix_mod = wrap_mod(ix as f64, period_u);
            let row_idx = (jy as f64 / 3.0).floor();
            let phase = if jy as f64 - 3.0 * row_idx > 1.5 { 1.0 } else { 0.16 };
            [
                ix as f64 * cw * 0.5 + hash2(ix_mod, jy as f64, spec.wall_seed, 17.0) * cw * 0.17 * j_scale,
                (1.29 * row_idx + phase) * ch * 0.42
                    + hash2(ix_mod, jy as f64, spec.wall_seed, 83.0) * ch * 0.032 * j_scale
                    + (ix_mod * 25.0 + row_idx * 103.0 + spec.wall_seed * 53.0).sin() * ch * 0.04 * j_scale,
            ]
        };
        for m in 0..period_cols {
            let [s_a, y_a] = node(2 * m + 1, -1);
            let [s_b, y_b] = node(2 * m + 1, 1);
            let denom = y_b - y_a;
            let t = if denom.abs() > 1e-9 { -y_a / denom } else { 0.5 };
            ribs.push(wrap_mod(s_a + t * (s_b - s_a) + spec.s_shift, spec.perimeter));
        }
    } else {
        let r = (spec.wall_rib * 2.2).max(spec.wall_cell);
        let rx_nom = r * 3_f64.sqrt() * 0.5;
        let ry = r * 0.58;
        let period_cols = (spec.perimeter / (2.0 * rx_nom)).round().max(4.0) as i32;
        let period_u = (period_cols * 2) as f64;
        let rx = spec.perimeter / period_u;
        let node = |u: i32, v: i32| -> [f64; 2] {
            let u_mod = wrap_mod(u as f64, period_u);
            [
                u as f64 * rx + hash2(u_mod, v as f64, spec.wall_seed, 17.0) * rx * 0.32 * j_scale,
                v as f64 * ry + hash2(u_mod, v as f64, spec.wall_seed, 83.0) * ry * 0.48 * j_scale,
            ]
        };
        for m in 0..period_cols {
            let [s_a, y_a] = node(2 * m + 1, -1);
            let [s_b, y_b] = node(2 * m + 1, 1);
            let denom = y_b - y_a;
            let t = if denom.abs() > 1e-9 { -y_a / denom } else { 0.5 };
            ribs.push(wrap_mod(s_a + t * (s_b - s_a) + spec.s_shift, spec.perimeter));
        }
    }
    ribs.sort_by(|a, b| a.total_cmp(b));
    ribs
}

fn polygon_centroid(poly: &[Pt]) -> Pt {
    let mut area2 = 0.0;
    let mut cx = 0.0;
    let mut cy = 0.0;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let cr = a[0] * b[1] - b[0] * a[1];
        area2 += cr;
        cx += (a[0] + b[0]) * cr;
        cy += (a[1] + b[1]) * cr;
    }
    if area2.abs() > 1e-9 {
        return [cx / (3.0 * area2), cy / (3.0 * area2)];
    }
    let n = poly.len().max(1) as f64;
    let (sx, sy) = poly.iter().fold((0.0, 0.0), |acc, p| (acc.0 + p[0], acc.1 + p[1]));
    [sx / n, sy / n]
}

fn relax_perimeter_sites(
    s_ribs: &[f64],
    o: &CoupledFloorOptions<'_>,
    spec: &CoupleWallsSpec,
    has_custom_openings: bool,
) -> Vec<f64> {
    let n_perim = s_ribs.len();
    let mut s_sites: Vec<f64> = s_ribs
        .iter()
        .enumerate()
        .map(|(m, &curr_wall)| {
            let prev_wall = if m == 0 {
                s_ribs[n_perim - 1] - spec.perimeter
            } else {
                s_ribs[m - 1]
            };
            0.5 * (prev_wall + curr_wall)
        })
        .collect();
    for _ in 0..80 {
        let mut next = s_sites.clone();
        for m in 0..n_perim {
            let prev_idx = (m + n_perim - 1) % n_perim;
            let next_idx = (m + 1) % n_perim;
            let pm = gamma_on_inner_cavity(s_sites[m], o.min, o.max, spec);
            let p_prev = gamma_on_inner_cavity(s_sites[prev_idx], o.min, o.max, spec);
            let p_next = gamma_on_inner_cavity(s_sites[next_idx], o.min, o.max, spec);
            let r_l = gamma_on_inner_cavity(s_ribs[prev_idx], o.min, o.max, spec);
            let r_r = gamma_on_inner_cavity(s_ribs[m], o.min, o.max, spec);
            let err_l = (r_l[0] - pm[0]).hypot(r_l[1] - pm[1])
                - (r_l[0] - p_prev[0]).hypot(r_l[1] - p_prev[1]);
            let err_r = (r_r[0] - p_next[0]).hypot(r_r[1] - p_next[1])
                - (r_r[0] - pm[0]).hypot(r_r[1] - pm[1]);
            let prev_wall = if m == 0 {
                s_ribs[n_perim - 1] - spec.perimeter
            } else {
                s_ribs[m - 1]
            };
            let curr_wall = s_ribs[m];
            let span = (curr_wall - prev_wall).max(1e-3);
            let min_gap = if has_custom_openings {
                0.36 * span
            } else {
                (spec.wall_rib * 0.6).min(0.25 * span)
            };
            next[m] = (s_sites[m] - 0.35 * (err_l + err_r))
                .clamp(prev_wall + min_gap, curr_wall - min_gap);
        }
        s_sites = next;
    }
    s_sites
}

fn populate_and_relax_interior_sites(
    sites: &mut Vec<Pt>,
    n_perim: usize,
    o: &CoupledFloorOptions<'_>,
    spec: &CoupleWallsSpec,
) {
    let w = o.max[0] - o.min[0];
    let h = o.max[1] - o.min[1];
    let ox = 0.5 * (o.min[0] + o.max[0]);
    let oy = 0.5 * (o.min[1] + o.max[1]);
    let base_pitch = (spec.perimeter / n_perim as f64).min((o.rib * 2.2).max(o.cell) * 1.45);
    let pitch_y_nom = base_pitch * 3_f64.sqrt() * 0.5;
    let min_wall = (o.rib * 2.6).max((0.32 * w.min(h)).min(pitch_y_nom * 0.85));
    let j_floor = (o.jitter / 0.7).clamp(0.0, 1.4);
    if w <= 2.0 * min_wall - 2.0 || h <= 2.0 * min_wall - 2.0 {
        return;
    }
    let span_int_x = (w - 2.0 * min_wall).max(0.5);
    let span_int_y = (h - 2.0 * min_wall).max(0.5);
    let n_rows = ((span_int_y / pitch_y_nom.max(1.0)).round() + 1.0).clamp(1.0, 80.0) as usize;
    let pitch_y = if n_rows > 1 { span_int_y / (n_rows - 1) as f64 } else { span_int_y };
    let n_cols_base = ((span_int_x / base_pitch.max(1.0)).round() + 1.0).clamp(1.0, 80.0) as usize;
    let pitch_x = if n_cols_base > 1 {
        span_int_x / (n_cols_base - 1) as f64
    } else {
        span_int_x
    };
    let perim_sites = sites[..n_perim].to_vec();
    for r in 0..n_rows {
        if sites.len() >= 700 {
            break;
        }
        let odd = r % 2 == 1;
        let cols = if odd && n_cols_base > 1 { n_cols_base - 1 } else { n_cols_base };
        let y0 = if n_rows > 1 { o.min[1] + min_wall + r as f64 * pitch_y } else { oy };
        for c in 0..cols {
            if sites.len() >= 700 {
                break;
            }
            let x0 = if cols > 1 {
                o.min[0] + min_wall + if odd { (c as f64 + 0.5) * pitch_x } else { c as f64 * pitch_x }
            } else {
                ox
            };
            let sx = x0 + hash2(c as f64, r as f64, o.seed, 17.0) * pitch_x * 0.22 * j_floor;
            let sy = y0 + hash2(c as f64, r as f64, o.seed, 83.0) * pitch_y * 0.22 * j_floor;
            if dist_to_inner_cavity(sx, sy, o.min, o.max, spec.inner_r) < min_wall * 0.78 {
                continue;
            }
            if perim_sites.iter().any(|&[px, py]| (sx - px).hypot(sy - py) < pitch_y * 0.55) {
                continue;
            }
            sites.push([sx, sy]);
        }
    }
    let lloyd_iters = if o.jitter > 0.02 { 4 } else { 6 };
    let lloyd_alpha = if o.jitter > 0.02 { 0.52 } else { 0.72 };
    let lloyd_box = [
        [o.min[0], o.min[1]],
        [o.max[0], o.min[1]],
        [o.max[0], o.max[1]],
        [o.min[0], o.max[1]],
    ];
    for _ in 0..lloyd_iters {
        let mut next = sites.clone();
        for i in n_perim..sites.len() {
            let a = sites[i];
            let mut poly = lloyd_box.to_vec();
            for (j, &b) in sites.iter().enumerate() {
                if i == j || poly.len() < 3 {
                    continue;
                }
                let n = [b[0] - a[0], b[1] - a[1]];
                let d = 0.5 * (b[0] * b[0] + b[1] * b[1] - a[0] * a[0] - a[1] * a[1]);
                poly = clip_half_plane(&poly, n, d);
            }
            poly = clip_to_inner_cavity(&poly, o.min, o.max, spec.inner_r);
            if poly.len() < 3 {
                continue;
            }
            let [cx, cy] = polygon_centroid(&poly);
            let nx = a[0] + lloyd_alpha * (cx - a[0]);
            let ny = a[1] + lloyd_alpha * (cy - a[1]);
            if dist_to_inner_cavity(nx, ny, o.min, o.max, spec.inner_r) >= min_wall * 0.85
                && !perim_sites.iter().any(|&[px, py]| (nx - px).hypot(ny - py) < pitch_y * 0.65)
            {
                next[i] = [nx, ny];
            }
        }
        sites[n_perim..].copy_from_slice(&next[n_perim..]);
    }
}

pub fn emit_coupled_voronoi_floor(
    o: &CoupledFloorOptions<'_>,
    spec: &CoupleWallsSpec,
    custom_wall_rib_s: Option<&[f64]>,
    custom_wall_openings: Option<&[[f64; 2]]>,
) -> Vec<Vec<Pt>> {
    if o.max[0] - o.min[0] <= o.rib * 1.5
        || o.max[1] - o.min[1] <= o.rib * 1.5
        || spec.perimeter <= 0.0
    {
        return Vec::new();
    }
    let wall_openings = custom_wall_openings.map(|ops| normalize_wall_openings(ops, spec.perimeter));
    let mut s_ribs_raw: Vec<f64> = if let Some(ribs) = custom_wall_rib_s {
        ribs.iter().map(|&s| wrap_mod(s, spec.perimeter)).collect()
    } else if let Some(ref ops) = wall_openings
        && ops.len() >= 3
    {
        ops.iter()
            .enumerate()
            .map(|(k, &[_, s1])| {
                let next_s0 = if k + 1 == ops.len() {
                    spec.perimeter + ops[0][0]
                } else {
                    ops[k + 1][0]
                };
                wrap_mod(0.5 * (s1 + next_s0), spec.perimeter)
            })
            .collect()
    } else {
        compute_trabecular_wall_rib_s(spec)
    };
    s_ribs_raw.sort_by(|a, b| a.total_cmp(b));
    let mut s_ribs: Vec<f64> = Vec::with_capacity(s_ribs_raw.len());
    for s in s_ribs_raw {
        if s_ribs.last().is_some_and(|&prev| s - prev < 1e-3) {
            continue;
        }
        s_ribs.push(s);
    }
    if s_ribs.len() >= 2 && s_ribs[0] + spec.perimeter - s_ribs[s_ribs.len() - 1] < 1e-3 {
        s_ribs.pop();
    }
    let n_perim = s_ribs.len();
    if n_perim < 3 {
        return Vec::new();
    }
    let s_sites = relax_perimeter_sites(&s_ribs, o, spec, custom_wall_openings.is_some());
    let mut sites: Vec<Pt> = s_sites
        .iter()
        .map(|&s| gamma_on_inner_cavity(s, o.min, o.max, spec))
        .collect();
    populate_and_relax_interior_sites(&mut sites, n_perim, o, spec);

    let pad = 12.0;
    let b_box = [
        [o.min[0] - pad, o.min[1] - pad],
        [o.max[0] + pad, o.min[1] - pad],
        [o.max[0] + pad, o.max[1] + pad],
        [o.min[0] - pad, o.max[1] + pad],
    ];
    let flare_out = if o.radius > 0.1 { o.radius + 1.5 } else { 0.0 };
    let clip_min = [o.min[0] - flare_out, o.min[1] - flare_out];
    let clip_max = [o.max[0] + flare_out, o.max[1] + flare_out];
    let clip_r = if spec.inner_r > 0.0 { spec.inner_r + flare_out } else { 0.0 };
    let int_min = [o.min[0] + o.rib, o.min[1] + o.rib];
    let int_max = [o.max[0] - o.rib, o.max[1] - o.rib];
    let int_r = (spec.inner_r - o.rib).max(0.0);
    let w = o.max[0] - o.min[0];
    let h = o.max[1] - o.min[1];
    let ox = 0.5 * (o.min[0] + o.max[0]);
    let oy = 0.5 * (o.min[1] + o.max[1]);

    let mut kept_cells: Vec<(Vec<Pt>, Vec<Pt>, Option<usize>)> = Vec::new();
    for (i, &a) in sites.iter().enumerate() {
        let mut poly = b_box.to_vec();
        for (j, &b) in sites.iter().enumerate() {
            if i == j || poly.len() < 3 {
                continue;
            }
            let n = [b[0] - a[0], b[1] - a[1]];
            let d = 0.5 * (b[0] * b[0] + b[1] * b[1] - a[0] * a[0] - a[1] * a[1]);
            poly = clip_half_plane(&poly, n, d);
        }
        if poly.len() < 3 {
            continue;
        }
        let cx = a[0].clamp(o.min[0], o.max[0]);
        let cy = a[1].clamp(o.min[1], o.max[1]);
        let rx_n = ((cx - ox).abs() / (0.5 * w).max(1e-6)).min(1.0);
        let ry_n = ((cy - oy).abs() / (0.5 * h).max(1e-6)).min(1.0);
        let local_rib = o.rib * (1.0 + o.gradient * (-0.18 + 0.3 * rx_n.max(ry_n))).max(0.45);
        let inset = inset_cell(&poly, local_rib * 0.5);
        if inset.len() < 3 {
            continue;
        }
        if i < n_perim {
            let inner = clip_to_inner_cavity(&inset, o.min, o.max, spec.inner_r);
            if inner.len() < 3 {
                continue;
            }
            let bb = bbox_of_poly(&inner);
            if bb.width < o.rib * 1.1 || bb.height < o.rib * 1.1 || signed_area(&inner).abs() < o.rib * o.rib * 0.75 {
                continue;
            }
            if !o.keep_out.iter().any(|&rect| overlaps_keep_out(&inner, rect)) {
                let fallback = if flare_out > 0.0 {
                    clip_to_inner_cavity(&inset, clip_min, clip_max, clip_r)
                } else {
                    inner
                };
                kept_cells.push((inset, fallback, Some(i)));
            }
        } else {
            if int_max[0] - int_min[0] <= o.rib * 1.1 || int_max[1] - int_min[1] <= o.rib * 1.1 {
                continue;
            }
            let inner = clip_to_inner_cavity(&inset, int_min, int_max, int_r);
            if inner.len() < 3 {
                continue;
            }
            let bb = bbox_of_poly(&inner);
            if bb.width < o.rib * 1.1 || bb.height < o.rib * 1.1 || signed_area(&inner).abs() < o.rib * o.rib * 0.75 {
                continue;
            }
            if !o.keep_out.iter().any(|&rect| overlaps_keep_out(&inner, rect)) {
                kept_cells.push((inset, inner, None));
            }
        }
    }

    let total_corners: usize = kept_cells.iter().map(|(_, fb, _)| fb.len()).sum();
    let vertex_budget = if kept_cells.len() > 55 { 1850 } else { 2500 };
    let max_segs = ((vertex_budget / total_corners.max(1)).saturating_sub(1)).clamp(2, 8);
    let mut out = Vec::with_capacity(kept_cells.len());
    for (inset, fallback, perim_idx) in kept_cells {
        if let (Some(p_idx), Some(ops)) = (perim_idx, wall_openings.as_ref()) {
            let site_s = s_sites[p_idx];
            let prev_rib = if p_idx == 0 {
                s_ribs[n_perim - 1] - spec.perimeter
            } else {
                s_ribs[p_idx - 1]
            };
            let curr_rib = s_ribs[p_idx];
            let mut best: Option<[f64; 2]> = None;
            let mut best_dist = f64::INFINITY;
            for &[raw0, raw1] in ops {
                for shift in [-spec.perimeter, 0.0, spec.perimeter] {
                    let s0 = raw0 + shift;
                    let s1 = raw1 + shift;
                    let mid = 0.5 * (s0 + s1);
                    if mid < prev_rib - 0.5 || mid > curr_rib + 0.5 {
                        continue;
                    }
                    let d = (mid - site_s).abs();
                    if d < best_dist && d < (curr_rib - prev_rib).max(s1 - s0) * 0.65 {
                        best_dist = d;
                        best = Some([s0, s1]);
                    }
                }
            }
            if let Some([s0, s1]) = best
                && let Some(funneled) = funnel_perimeter_cell(&inset, s0, s1, o, spec, max_segs)
            {
                out.push(funneled);
                continue;
            }
        }
        let rounded = prune_collinear(
            &sanitize_and_ccw(&round_voronoi_cell(&fallback, o.radius, 0.0, max_segs, None), 0.02),
            1e-3,
        );
        if rounded.len() >= 3 {
            out.push(rounded);
        }
    }
    out
}
