//! Trivalent `trabecular` cell generator (radial floor, support-free vertical walls,
//! organic vertical walls, and coupled wall-opening probing).

use super::coupled_floor::{CoupledFloorOptions, emit_coupled_voronoi_floor, normalize_wall_openings};
use super::trabecular_geom::{
    CoupleWallsSpec, FinalizeWallCellOptions, Pt, RimNotchSpec, bbox_of_poly, clip_half_plane,
    hash2, inset_cell, overlaps_keep_out, round_voronoi_cell, sanitize_and_ccw, signed_area,
    wrap_mod,
};
use super::voronoi::GradientMode;
use super::wall_clipping::{
    clamp_max_segs_for_panel, deterministic_wall_max_segs, post_round_wall_cell,
    pre_filter_wall_cells, warp_point_under_notches,
};

#[derive(Clone, Debug)]
pub(crate) struct TrabecularOptions<'a> {
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub cell: f64,
    pub rib: f64,
    pub seed: f64,
    pub jitter: f64,
    pub overhang: f64,
    pub gradient: f64,
    pub gradient_mode: GradientMode,
    pub slope: f64,
    pub frame: f64,
    pub radius: f64,
    pub keep_out: &'a [[f64; 4]],
    pub notches: &'a [RimNotchSpec],
    pub seam_offset: f64,
    pub seam_dir: f64,
    pub perimeter: f64,
    pub open_left: bool,
    pub open_right: bool,
    pub open_bottom: bool,
    pub couple_walls: Option<&'a CoupleWallsSpec>,
}

fn finalize_or_drop_for_panel(
    raw_polys: Vec<Vec<Pt>>,
    o: &TrabecularOptions<'_>,
    col_pitch: f64,
    row_pitch: f64,
) -> Vec<Vec<Pt>> {
    let height = o.max[1] - o.min[1];
    let base_max_segs = deterministic_wall_max_segs(
        o.perimeter,
        o.max[0] - o.min[0],
        height,
        col_pitch,
        row_pitch,
    );
    let wall_opts = FinalizeWallCellOptions {
        min: o.min,
        max: o.max,
        rib: o.rib,
        overhang: o.overhang,
        slope: o.slope,
        frame: o.frame,
        radius: o.radius,
        max_segs: base_max_segs,
        keep_out: o.keep_out,
        notches: o.notches,
        open_left: o.open_left,
        open_right: o.open_right,
        open_bottom: o.open_bottom,
    };
    let mut pre_filtered = Vec::new();
    for inset in &raw_polys {
        pre_filtered.extend(pre_filter_wall_cells(inset, &wall_opts));
    }
    let is_tilted = o.slope.abs() > 1e-6
        || (o.perimeter > 0.0 && !o.open_left && !o.open_right && !o.open_bottom);
    let pre_polys: Vec<Vec<Pt>> = pre_filtered.iter().map(|(p, _)| p.clone()).collect();
    let max_segs = clamp_max_segs_for_panel(&pre_polys, base_max_segs, is_tilted);
    let post_opts = FinalizeWallCellOptions {
        max_segs,
        ..wall_opts
    };
    pre_filtered
        .into_iter()
        .filter_map(|(poly, eff_overhang)| post_round_wall_cell(&poly, &post_opts, eff_overhang))
        .collect()
}

fn emit_floor_cells(o: &TrabecularOptions<'_>, j_scale: f64) -> Vec<Vec<Pt>> {
    let width = o.max[0] - o.min[0];
    let height = o.max[1] - o.min[1];
    let ox = 0.5 * (o.min[0] + o.max[0]);
    let oy = 0.5 * (o.min[1] + o.max[1]);
    let r = (o.rib * 2.2).max(o.cell);
    let dx = r * 0.5;
    let dy = r * 3_f64.sqrt() * 0.5;
    let nc = ((width / (3.0 * r)).ceil() as i32 + 2).min(80);
    let nr = ((height / (3_f64.sqrt() * r)).ceil() as i32 + 2).min(80);
    let node = |u: i32, v: i32| -> Pt {
        [
            ox + u as f64 * dx + hash2(u as f64, v as f64, o.seed, 17.0) * r * 0.28 * j_scale,
            oy + v as f64 * dy + hash2(u as f64, v as f64, o.seed, 83.0) * r * 0.28 * j_scale,
        ]
    };
    let inv = 1.0 / 1.0_f64.hypot(o.slope);
    let mut pre_filtered = Vec::new();
    for col in -nc..=nc {
        if pre_filtered.len() >= 1200 {
            break;
        }
        for row in -nr..=nr {
            if pre_filtered.len() >= 1200 {
                break;
            }
            let ix = 3 * col;
            let iy = 2 * row + (col.abs() % 2);
            let stress = o.gradient
                * (-0.18
                    + 0.32
                        * ((ix as f64 * r).abs() / width)
                            .max((iy as f64 * 3_f64.sqrt() * r).abs() / height)
                            .min(1.0));
            let local_rib = o.rib * (1.0 + stress).max(0.45);
            let hex = [
                node(ix + 2, iy),
                node(ix + 1, iy + 1),
                node(ix - 1, iy + 1),
                node(ix - 2, iy),
                node(ix - 1, iy - 1),
                node(ix + 1, iy - 1),
            ];
            let border = o.frame + local_rib * 0.5;
            let mut poly = inset_cell(&hex, local_rib * 0.5);
            poly = clip_half_plane(&poly, [0.0, -1.0], -(o.min[1] + border));
            poly = clip_half_plane(&poly, [0.0, 1.0], o.max[1] - border);
            poly = clip_half_plane(&poly, [-1.0, 0.0], -(o.min[0] + border));
            poly = clip_half_plane(
                &poly,
                [inv, -o.slope * inv],
                (o.max[0] - o.slope * o.min[1]) * inv - border,
            );
            poly = sanitize_and_ccw(&poly, 1e-5);
            if poly.len() < 3 {
                continue;
            }
            let bb = bbox_of_poly(&poly);
            if bb.width < o.rib * 1.25
                || bb.height < o.rib * 1.25
                || signed_area(&poly).abs() < o.rib * o.rib * 0.75
            {
                continue;
            }
            if !o.keep_out.iter().any(|&rect| overlaps_keep_out(&poly, rect)) {
                pre_filtered.push(poly);
            }
        }
    }
    if o.radius <= 1e-4 {
        return pre_filtered;
    }
    let max_segs = clamp_max_segs_for_panel(&pre_filtered, 5, false);
    pre_filtered
        .into_iter()
        .map(|poly| {
            sanitize_and_ccw(&round_voronoi_cell(&poly, o.radius, 0.0, max_segs, None), 1e-5)
        })
        .filter(|p| p.len() >= 3)
        .collect()
}

fn emit_support_free_wall_cells(o: &TrabecularOptions<'_>, j_scale: f64) -> Vec<Vec<Pt>> {
    let width = o.max[0] - o.min[0];
    let height = o.max[1] - o.min[1];
    let usable_h = (height - 2.0 * o.frame).max(1.0);
    let local_ratio = ((o.overhang.to_radians().tan() - o.slope.abs()) * 0.9).max(0.25);
    let eff_cell = (26.0 + o.cell).clamp(30.0, 40.0);
    let rows = (usable_h / (eff_cell * 0.65)).ceil().clamp(1.0, 80.0);
    let ch = usable_h / (0.542 * rows + 0.72);
    let cw_nom = (ch * 0.56).min((o.rib * 2.8).max(eff_cell * 0.8)) * local_ratio;
    let period_cols = if o.perimeter > 0.0 {
        (o.perimeter / cw_nom.max(1.0)).round().max(4.0)
    } else {
        0.0
    };
    let period_u = period_cols * 2.0;
    let cw = if period_cols > 0.0 {
        o.perimeter / period_cols
    } else {
        cw_nom
    };
    let span_x = width.max(width + o.slope.abs() * height);
    let s_a = if o.perimeter > 0.0 { o.seam_offset } else { 0.0 };
    let s_b = if o.perimeter > 0.0 {
        o.seam_offset + o.seam_dir * span_x
    } else {
        span_x
    };
    let s_min = s_a.min(s_b);
    let s_max = s_a.max(s_b);
    let c0 = (s_min / cw.max(1.0)).floor() as i32 - 2;
    let c1 = (c0 + 200).min((s_max / cw.max(1.0)).ceil() as i32 + 2);
    let s_dir = if o.perimeter > 0.0 { o.seam_dir } else { 1.0 };
    let s_off = if o.perimeter > 0.0 { o.seam_offset } else { 0.0 };
    let ox = o.min[0] + if o.perimeter > 0.0 { 0.0 } else { o.frame };
    let oy = o.min[1] + o.frame;

    let node = |ix: i32, jy: i32| -> Pt {
        let ix_mod = if period_u > 0.0 {
            wrap_mod(ix as f64, period_u)
        } else {
            ix as f64
        };
        let row_idx = (jy as f64 / 3.0).floor();
        let phase = if jy as f64 - 3.0 * row_idx > 1.5 {
            1.0
        } else {
            0.16
        };
        let s_node =
            ix as f64 * cw * 0.5 + hash2(ix_mod, jy as f64, o.seed, 17.0) * cw * 0.21 * j_scale;
        let px = ox + (s_node - s_off) * s_dir;
        let py = oy
            + (1.29 * row_idx + phase) * ch * 0.42
            + hash2(ix_mod, jy as f64, o.seed, 83.0) * ch * 0.052 * j_scale
            + (ix_mod * 1.7 + row_idx * 2.3 + o.seed * 53.0).sin() * ch * 0.052 * j_scale;
        warp_point_under_notches(px, py, o.min[1], o.max[1], o.notches)
    };
    let mut raw_polys = Vec::new();
    let rows_i = rows as i32;
    for row in -1..=(rows_i + 1) {
        if raw_polys.len() >= 1200 {
            break;
        }
        for col in c0..=c1 {
            if raw_polys.len() >= 1200 {
                break;
            }
            let ix = 2 * col + (row.abs() % 2);
            let jy = 3 * row;
            let cy = oy + (1.29 * row as f64 + 0.5) * ch * 0.42;
            let t = ((cy - o.min[1]) / height.max(1.0)).clamp(0.0, 1.0);
            let local_rib = o.rib * (1.0 + o.gradient * (0.12 - 0.24 * t)).max(0.45);
            let raw = [
                node(ix, jy + 2),
                node(ix - 1, jy + 1),
                node(ix - 1, jy - 1),
                node(ix, jy - 2),
                node(ix + 1, jy - 1),
                node(ix + 1, jy + 1),
            ];
            let poly = inset_cell(&raw, local_rib * 0.5);
            if poly.len() >= 3 {
                raw_polys.push(poly);
            }
        }
    }
    finalize_or_drop_for_panel(raw_polys, o, cw, ch * 0.542)
}

fn emit_organic_wall_cells(o: &TrabecularOptions<'_>, j_scale: f64) -> Vec<Vec<Pt>> {
    let width = o.max[0] - o.min[0];
    let height = o.max[1] - o.min[1];
    let r = (o.rib * 2.2).max(o.cell);
    let rx_nom = r * 3_f64.sqrt() * 0.5;
    let ry = r * 0.58;
    let period_cols = if o.perimeter > 0.0 {
        (o.perimeter / (2.0 * rx_nom)).round().max(4.0)
    } else {
        0.0
    };
    let period_u = period_cols * 2.0;
    let rx = if period_u > 0.0 {
        o.perimeter / period_u
    } else {
        rx_nom
    };
    let span = width.max(width + o.slope.abs() * height);
    let s_a = o.seam_offset;
    let s_b = o.seam_offset + o.seam_dir * span;
    let s_min = s_a.min(s_b);
    let s_max = s_a.max(s_b);
    let c0 = (s_min / (2.0 * rx)).floor() as i32 - 2;
    let c1 = (c0 + 200).min((s_max / (2.0 * rx)).ceil() as i32 + 2);
    let r0 = -2;
    let r1 = ((height / (3.0 * ry)).ceil() as i32 + 2).min(80);
    let node = |u: i32, v: i32| -> Pt {
        let u_mod = if period_u > 0.0 {
            wrap_mod(u as f64, period_u)
        } else {
            u as f64
        };
        let s_node = u as f64 * rx + hash2(u_mod, v as f64, o.seed, 17.0) * rx * 0.32 * j_scale;
        warp_point_under_notches(
            o.min[0] + (s_node - o.seam_offset) * o.seam_dir,
            o.min[1] + v as f64 * ry + hash2(u_mod, v as f64, o.seed, 83.0) * ry * 0.48 * j_scale,
            o.min[1],
            o.max[1],
            o.notches,
        )
    };
    let mut raw_polys = Vec::new();
    for row in r0..=r1 {
        if raw_polys.len() >= 1200 {
            break;
        }
        for col in c0..=c1 {
            if raw_polys.len() >= 1200 {
                break;
            }
            let ix = 2 * col + (row.abs() % 2);
            let iy = 3 * row;
            let cy = o.min[1] + iy as f64 * ry;
            let t = ((cy - o.min[1]) / height.max(1.0)).clamp(0.0, 1.0);
            let local_rib = o.rib * (1.0 + o.gradient * (0.12 - 0.24 * t)).max(0.45);
            let raw = [
                node(ix, iy + 2),
                node(ix - 1, iy + 1),
                node(ix - 1, iy - 1),
                node(ix, iy - 2),
                node(ix + 1, iy - 1),
                node(ix + 1, iy + 1),
            ];
            let poly = inset_cell(&raw, local_rib * 0.5);
            if poly.len() >= 3 {
                raw_polys.push(poly);
            }
        }
    }
    finalize_or_drop_for_panel(raw_polys, o, 2.0 * rx, 3.0 * ry)
}

fn compute_trabecular_wall_openings(
    spec: &CoupleWallsSpec,
    gradient: f64,
    radius: f64,
) -> Vec<[f64; 2]> {
    let cells = generate_trabecular_cells(&TrabecularOptions {
        min: [0.0, 0.0],
        max: [spec.perimeter, spec.wall_height.unwrap_or(76.0).max(20.0)],
        cell: spec.wall_cell,
        rib: spec.wall_rib,
        seed: spec.wall_seed,
        jitter: spec.wall_jitter,
        overhang: spec.wall_overhang,
        gradient,
        gradient_mode: GradientMode::Vertical,
        slope: 0.0,
        frame: 0.0,
        radius,
        keep_out: &[],
        notches: &[],
        seam_offset: -spec.s_shift,
        seam_dir: 1.0,
        perimeter: spec.perimeter,
        open_left: true,
        open_right: true,
        open_bottom: true,
        couple_walls: None,
    });
    let mut raw_iv: Vec<[f64; 2]> = Vec::new();
    let y_probe = 0.01;
    for poly in cells {
        let mut xs = Vec::new();
        for i in 0..poly.len() {
            let a = poly[i];
            let b = poly[(i + 1) % poly.len()];
            if (a[1] <= y_probe && b[1] >= y_probe) || (b[1] <= y_probe && a[1] >= y_probe) {
                let dy = b[1] - a[1];
                if dy.abs() > 1e-9 {
                    xs.push(a[0] + ((y_probe - a[1]) / dy) * (b[0] - a[0]));
                }
            }
        }
        if xs.len() >= 2 {
            let s0 = xs.iter().copied().fold(f64::INFINITY, f64::min).max(0.0);
            let s1 = xs
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max)
                .min(spec.perimeter);
            if s1 - s0 > 0.05 {
                raw_iv.push([s0, s1]);
            }
        }
    }
    raw_iv.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut deduped: Vec<[f64; 2]> = Vec::new();
    for iv in raw_iv {
        if let Some(prev) = deduped.last_mut()
            && iv[0] < prev[1] - 0.05
        {
            prev[1] = prev[1].max(iv[1]);
        } else {
            deduped.push(iv);
        }
    }
    normalize_wall_openings(&deduped, spec.perimeter)
}

pub(crate) fn generate_trabecular_cells(o: &TrabecularOptions<'_>) -> Vec<Vec<Pt>> {
    if o.max[0] - o.min[0] <= o.rib * 1.5 || o.max[1] - o.min[1] <= o.rib * 1.5 {
        return Vec::new();
    }
    let j_scale = (o.jitter / 0.7).clamp(0.0, 1.4);
    if o.gradient_mode == GradientMode::Radial {
        if let Some(spec) = o.couple_walls {
            let ops = compute_trabecular_wall_openings(
                spec,
                o.gradient,
                spec.wall_radius.unwrap_or(o.radius),
            );
            return emit_coupled_voronoi_floor(
                &CoupledFloorOptions {
                    min: o.min,
                    max: o.max,
                    cell: o.cell,
                    rib: o.rib,
                    seed: o.seed,
                    jitter: o.jitter,
                    gradient: o.gradient,
                    radius: o.radius,
                    keep_out: o.keep_out,
                },
                spec,
                None,
                Some(&ops),
            );
        }
        return emit_floor_cells(o, j_scale);
    }
    if o.overhang > 0.0 {
        emit_support_free_wall_cells(o, j_scale)
    } else {
        emit_organic_wall_cells(o, j_scale)
    }
}
