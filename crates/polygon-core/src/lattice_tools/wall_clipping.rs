//! Rim-notch warping, cavity/box clipping, `clip_out` splitting, and wall-cell
//! finalization for the unified `viewer_voronoi` lattice engine.

use super::trabecular_geom::{
    FinalizeWallCellOptions, Pt, RimNotchSpec, bbox_of_poly, clip_half_plane, clip_overhang_roof,
    extend_bottom_chords, overlaps_keep_out, prune_collinear, round_voronoi_cell, sanitize_and_ccw,
    signed_area,
};

const WAVE_TANGENT_U: [f64; 11] = [-0.5, -0.4, -0.3, -0.2, -0.1, 0.0, 0.1, 0.2, 0.3, 0.4, 0.5];

pub fn warp_point_under_notches(
    x: f64,
    y: f64,
    min_y: f64,
    max_y: f64,
    notches: &[RimNotchSpec],
) -> Pt {
    if notches.is_empty() || y <= min_y + 1e-6 || max_y <= min_y + 1e-3 {
        return [x, y];
    }
    let mut max_dip = 0.0_f64;
    for notch in notches {
        if notch.nw <= 1e-6 || notch.nd <= 1e-6 {
            continue;
        }
        let hw = (notch.nw * 1.15).max(24.0);
        let dx = (x - notch.u_center).abs();
        if dx >= hw {
            continue;
        }
        let dip = notch.nd * 0.5 * (1.0 + ((std::f64::consts::PI * dx) / hw).cos());
        max_dip = max_dip.max(dip);
    }
    if max_dip <= 1e-5 {
        return [x, y];
    }
    let span_y = max_y - min_y;
    let max_safe_dip = max_dip.min(span_y * 0.32);
    let u = (y - min_y) / span_y;
    // The lowest rows keep their place: a coupled floor joins them without knowing the notches.
    let t = ((u - 0.15) / 0.85).max(0.0);
    let w = if t <= 1.0 {
        t.powf(1.5)
    } else {
        1.0 + 1.5 * (t - 1.0)
    };
    [x, (min_y + 0.05 * u.min(1.0)).max(y - max_safe_dip * w)]
}

fn collar_y_at(x: f64, notch: &RimNotchSpec) -> f64 {
    let hw = notch.nw * 0.5 + notch.pad;
    let dx = (x - notch.u_center).abs();
    if dx >= hw {
        notch.top_y - notch.pad
    } else {
        notch.top_y
            - notch.pad
            - notch.nd * 0.5 * (1.0 + ((std::f64::consts::PI * dx) / hw).cos())
    }
}

#[derive(Clone, Debug)]
pub struct NotchClippedPiece {
    pub poly: Vec<Pt>,
    pub touched_notch: bool,
}

fn clip_single_outside_collar(
    poly: &[Pt],
    notch: &RimNotchSpec,
) -> Option<(Vec<Pt>, bool, bool)> {
    let hw = notch.nw * 0.5 + notch.pad;
    let y_min_collar = notch.top_y - notch.pad - notch.nd;
    let bb = bbox_of_poly(poly);
    if bb.max_x <= notch.u_center - hw + 1e-5
        || bb.min_x >= notch.u_center + hw - 1e-5
        || bb.max_y <= y_min_collar - 4.0
    {
        return Some((poly.to_vec(), false, false));
    }
    let mut clears_collar = true;
    let mut near_collar = false;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        for [px, py] in [a, [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])]] {
            let yc = collar_y_at(px, notch);
            if py > yc - 4.0 && (px - notch.u_center).abs() < hw * 0.95 {
                near_collar = true;
            }
            if py > yc + 0.02 {
                clears_collar = false;
            }
        }
    }
    if clears_collar {
        return Some((poly.to_vec(), false, near_collar));
    }
    let mut best_poly: Option<Vec<Pt>> = None;
    let mut best_area = 0.0;
    for u0 in WAVE_TANGENT_U {
        let x0 = notch.u_center + u0 * hw;
        let y0 =
            notch.top_y - notch.pad - notch.nd * 0.5 * (1.0 + (std::f64::consts::PI * u0).cos());
        let slope =
            (0.5 * notch.nd * std::f64::consts::PI * (std::f64::consts::PI * u0).sin()) / hw;
        let inv = 1.0 / slope.hypot(1.0);
        let nx = -slope * inv;
        let ny = inv;
        let d = x0 * nx + y0 * ny;
        let cand = sanitize_and_ccw(&clip_half_plane(poly, [nx, ny], d), 1e-4);
        if cand.len() < 3 {
            continue;
        }
        let area = signed_area(&cand).abs();
        if area > best_area {
            best_area = area;
            best_poly = Some(cand);
        }
    }
    best_poly.map(|p| (p, true, true))
}

pub fn clip_cells_around_notches(
    raw_poly: &[Pt],
    notches: &[RimNotchSpec],
    roof_limit_deg: f64,
) -> Vec<NotchClippedPiece> {
    let mut poly = raw_poly.to_vec();
    let mut touched_notch = false;
    for notch in notches {
        if notch.nw <= 1e-6 || notch.nd <= 1e-6 {
            continue;
        }
        let Some((next, clipped, near)) = clip_single_outside_collar(&poly, notch) else {
            return Vec::new();
        };
        poly = next;
        if clipped || near {
            touched_notch = true;
        }
    }
    if touched_notch && roof_limit_deg > 0.0 {
        poly = clip_overhang_roof(&poly, roof_limit_deg);
        if poly.len() < 3 {
            return Vec::new();
        }
    }
    vec![NotchClippedPiece {
        poly,
        touched_notch,
    }]
}

pub fn deterministic_wall_max_segs(
    perimeter: f64,
    panel_width: f64,
    height: f64,
    col_pitch: f64,
    row_pitch: f64,
) -> usize {
    let span_est = if perimeter > 0.0 {
        (perimeter * 0.45).max(panel_width)
    } else {
        panel_width
    };
    let est_corners = (span_est / col_pitch.max(1.0)).ceil()
        * (height / row_pitch.max(1.0)).ceil()
        * 6.0;
    (3000.0 / est_corners.max(1.0)).floor().clamp(6.0, 10.0) as usize
}

pub fn clamp_max_segs_for_panel(
    polys: &[Vec<Pt>],
    base_max_segs: usize,
    is_tilted: bool,
) -> usize {
    let panel_corners: usize = polys.iter().map(Vec::len).sum();
    if is_tilted && panel_corners > 180 {
        return (840 / panel_corners).clamp(2, base_max_segs.max(2));
    }
    if panel_corners > 460 {
        return (1650 / panel_corners).clamp(3, base_max_segs.max(3));
    }
    if panel_corners > 300 {
        return (2850 / panel_corners).clamp(6, base_max_segs.max(6));
    }
    base_max_segs
}

pub fn clip_to_box(poly: &[Pt], min: [f64; 2], max: [f64; 2]) -> Vec<Pt> {
    let out = clip_half_plane(poly, [0.0, -1.0], -min[1]);
    let out = clip_half_plane(&out, [0.0, 1.0], max[1]);
    let out = clip_half_plane(&out, [-1.0, 0.0], -min[0]);
    let out = clip_half_plane(&out, [1.0, 0.0], max[0]);
    sanitize_and_ccw(&out, 1e-5)
}

pub fn clip_to_inner_cavity(poly: &[Pt], min: [f64; 2], max: [f64; 2], inner_r: f64) -> Vec<Pt> {
    let mut out = clip_to_box(poly, min, max);
    if out.len() < 3 || inner_r <= 0.05 {
        return out;
    }
    let r = inner_r
        .min(0.5 * (max[0] - min[0]) - 0.05)
        .min(0.5 * (max[1] - min[1]) - 0.05);
    if r <= 0.05 {
        return out;
    }
    let corners: [(f64, f64, f64, f64, f64); 4] = [
        (min[0] + r, min[1] + r, -1.0, -1.0, std::f64::consts::PI),
        (
            max[0] - r,
            min[1] + r,
            1.0,
            -1.0,
            -std::f64::consts::FRAC_PI_2,
        ),
        (max[0] - r, max[1] - r, 1.0, 1.0, 0.0),
        (
            min[0] + r,
            max[1] - r,
            -1.0,
            1.0,
            std::f64::consts::FRAC_PI_2,
        ),
    ];
    let segs = 6;
    for (cx, cy, sx, sy, a0) in corners {
        if !out
            .iter()
            .any(|&[px, py]| (px - cx) * sx > 0.0 && (py - cy) * sy > 0.0)
        {
            continue;
        }
        for k in 1..segs {
            if out.len() < 3 {
                break;
            }
            let th = a0 + (k as f64 / segs as f64) * std::f64::consts::FRAC_PI_2;
            let (ny, nx) = th.sin_cos();
            out = clip_half_plane(&out, [nx, ny], cx * nx + cy * ny + r);
        }
    }
    sanitize_and_ccw(&out, 1e-5)
}

pub fn clip_cells_against_clip_out(
    cells: Vec<Vec<Pt>>,
    clip_out: &[[f64; 4]],
    rib: f64,
    radius: f64,
    bounds: Option<([f64; 2], [f64; 2])>,
) -> Vec<Vec<Pt>> {
    let mut current = cells;
    for rect in clip_out {
        let rx0 = rect[0].min(rect[2]);
        let ry0 = rect[1].min(rect[3]);
        let rx1 = rect[0].max(rect[2]);
        let ry1 = rect[1].max(rect[3]);
        if rx1 - rx0 <= 1e-6 || ry1 - ry0 <= 1e-6 {
            continue;
        }
        let spans_full_y =
            bounds.is_some_and(|(min, max)| ry0 <= min[1] + 1e-3 && ry1 >= max[1] - 1e-3);
        let spans_full_x =
            bounds.is_some_and(|(min, max)| rx0 <= min[0] + 1e-3 && rx1 >= max[0] - 1e-3);
        let pad = 0.08;
        let cx0 = rx0 - pad;
        let cy0 = ry0 - pad;
        let cx1 = rx1 + pad;
        let cy1 = ry1 + pad;
        let half_spaces: [([f64; 2], f64); 4] = [
            ([1.0, 0.0], cx0),
            ([-1.0, 0.0], -cx1),
            ([0.0, 1.0], cy0),
            ([0.0, -1.0], -cy1),
        ];
        let mut next = Vec::with_capacity(current.len());
        for poly in current {
            if !overlaps_keep_out(&poly, [rx0, ry0, rx1, ry1]) {
                next.push(poly);
                continue;
            }
            let mut candidates = split_poly_around_rect(
                &poly,
                &half_spaces,
                [cx0, cy0, cx1, cy1],
                rib,
                radius,
                bounds,
            );
            if spans_full_y {
                for (kind, _, p) in candidates {
                    if kind == 0 || kind == 1 {
                        next.push(p);
                    }
                }
            } else if spans_full_x {
                for (kind, _, p) in candidates {
                    if kind == 2 || kind == 3 {
                        next.push(p);
                    }
                }
            } else if !candidates.is_empty() {
                candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
                next.push(candidates.swap_remove(0).2);
            }
        }
        current = next;
    }
    current
}

fn split_poly_around_rect(
    poly: &[Pt],
    half_spaces: &[([f64; 2], f64); 4],
    collar: [f64; 4],
    rib: f64,
    radius: f64,
    bounds: Option<([f64; 2], [f64; 2])>,
) -> Vec<(usize, f64, Vec<Pt>)> {
    let [cx0, cy0, cx1, cy1] = collar;
    let mut candidates: Vec<(usize, f64, Vec<Pt>)> = Vec::new();
    for (kind, &(n, d)) in half_spaces.iter().enumerate() {
        let cand = sanitize_and_ccw(&clip_half_plane(poly, n, d), 0.01);
        if cand.len() < 3 {
            continue;
        }
        let measured = match bounds {
            Some((bmin, bmax)) => clip_to_box(&cand, bmin, bmax),
            None => cand.clone(),
        };
        if measured.len() < 3 {
            continue;
        }
        let bb = bbox_of_poly(&measured);
        let area = signed_area(&measured).abs();
        if bb.width < rib * 1.2 || bb.height < rib * 1.2 || area < rib * rib * 0.85 {
            continue;
        }
        let out_poly = if radius > 1e-4 {
            let skip = |idx: usize| -> bool {
                let pt = cand[idx];
                if let Some((bmin, bmax)) = bounds
                    && (pt[0] <= bmin[0] + 0.05
                        || pt[0] >= bmax[0] - 0.05
                        || pt[1] <= bmin[1] + 0.05
                        || pt[1] >= bmax[1] - 0.05)
                {
                    return true;
                }
                !((pt[0] - cx0).abs() < 0.05
                    || (pt[0] - cx1).abs() < 0.05
                    || (pt[1] - cy0).abs() < 0.05
                    || (pt[1] - cy1).abs() < 0.05)
            };
            sanitize_and_ccw(
                &round_voronoi_cell(&cand, radius.min(rib * 0.5), 0.0, 3, Some(&skip)),
                0.02,
            )
        } else {
            cand
        };
        if out_poly.len() >= 3 {
            candidates.push((kind, area, out_poly));
        }
    }
    candidates
}

pub(crate) fn pre_filter_wall_cells(
    raw_poly: &[Pt],
    opts: &FinalizeWallCellOptions<'_>,
) -> Vec<(Vec<Pt>, f64)> {
    let inv = 1.0 / 1.0_f64.hypot(opts.slope);
    let mut poly = raw_poly.to_vec();
    if !opts.open_bottom {
        poly = clip_half_plane(&poly, [0.0, -1.0], -(opts.min[1] + opts.frame));
    }
    poly = clip_half_plane(&poly, [0.0, 1.0], opts.max[1] - opts.frame);
    if !opts.open_left {
        poly = clip_half_plane(&poly, [-1.0, 0.0], -(opts.min[0] + opts.frame));
    }
    if !opts.open_right || opts.slope.abs() > 1e-6 {
        poly = clip_half_plane(
            &poly,
            [inv, -opts.slope * inv],
            (opts.max[0] - opts.slope * opts.min[1]) * inv - opts.frame,
        );
    }
    poly = sanitize_and_ccw(&poly, 1e-5);
    if poly.len() < 3 {
        return Vec::new();
    }
    let roof_limit = if opts.overhang > 0.0 {
        opts.overhang
    } else {
        45.0
    };
    let notch_pieces = if !opts.notches.is_empty() {
        clip_cells_around_notches(&poly, opts.notches, roof_limit)
    } else {
        vec![NotchClippedPiece {
            poly,
            touched_notch: false,
        }]
    };
    let mut out = Vec::new();
    for item in notch_pieces {
        let mut piece = item.poly;
        let eff_overhang = if opts.overhang > 0.0 {
            opts.overhang
        } else if item.touched_notch {
            45.0
        } else {
            0.0
        };
        if opts.overhang > 0.0 {
            piece = clip_overhang_roof(&piece, opts.overhang);
            if piece.len() < 3 {
                continue;
            }
        }
        let check_poly = if opts.open_bottom {
            sanitize_and_ccw(&clip_half_plane(&piece, [0.0, -1.0], -opts.min[1]), 1e-5)
        } else {
            piece.clone()
        };
        if check_poly.len() < 3 {
            continue;
        }
        let bb = bbox_of_poly(&check_poly);
        let min_factor = if item.touched_notch { 1.2 } else { 1.35 };
        let area_factor = if item.touched_notch { 0.8 } else { 0.9 };
        let area = signed_area(&check_poly).abs();
        if bb.width < opts.rib * min_factor
            || bb.height < opts.rib * min_factor
            || area < opts.rib * opts.rib * area_factor
        {
            continue;
        }
        if item.touched_notch {
            let mut perim = 0.0;
            for i in 0..check_poly.len() {
                let a = check_poly[i];
                let b = check_poly[(i + 1) % check_poly.len()];
                perim += (b[0] - a[0]).hypot(b[1] - a[1]);
            }
            if perim > 1e-6 && (2.0 * area) / perim < opts.rib * 0.65 {
                continue;
            }
        }
        if opts
            .keep_out
            .iter()
            .any(|&rect| overlaps_keep_out(&check_poly, rect))
        {
            continue;
        }
        out.push((piece, eff_overhang));
    }
    out
}

pub(crate) fn post_round_wall_cell(
    poly: &[Pt],
    opts: &FinalizeWallCellOptions<'_>,
    eff_overhang: f64,
) -> Option<Vec<Pt>> {
    let input_poly = if opts.open_bottom {
        extend_bottom_chords(
            poly,
            opts.min[1] - opts.rib,
            (opts.radius * 3.0).max(12.0),
            2e-3,
        )
    } else {
        poly.to_vec()
    };
    let mut rounded = round_voronoi_cell(
        &input_poly,
        opts.radius,
        eff_overhang,
        opts.max_segs,
        None,
    );
    if opts.open_left {
        rounded = clip_half_plane(&rounded, [-1.0, 0.0], -(opts.min[0] - 0.5));
    }
    if opts.open_right {
        rounded = clip_half_plane(&rounded, [1.0, 0.0], opts.max[0] + 0.5);
    }
    if opts.open_bottom {
        rounded = clip_half_plane(&rounded, [0.0, -1.0], -opts.min[1]);
        rounded = prune_collinear(&sanitize_and_ccw(&rounded, 0.02), 1e-3);
        if rounded.len() < 3 || signed_area(&rounded).abs() <= 0.05 {
            return None;
        }
        let bb = bbox_of_poly(&rounded);
        if bb.max_x <= opts.min[0] + 0.02
            || bb.min_x >= opts.max[0] - 0.02
            || bb.max_y <= opts.min[1] + 0.02
        {
            return None;
        }
        return Some(extend_bottom_chords(&rounded, opts.min[1], 10.0, 0.35));
    }
    rounded = prune_collinear(&sanitize_and_ccw(&rounded, 0.02), 1e-3);
    if rounded.len() < 3 || signed_area(&rounded).abs() <= 0.05 {
        return None;
    }
    let bb = bbox_of_poly(&rounded);
    if bb.max_x <= opts.min[0] + 0.02 || bb.min_x >= opts.max[0] - 0.02 {
        return None;
    }
    Some(rounded)
}

pub fn finalize_wall_cells(raw_poly: &[Pt], opts: &FinalizeWallCellOptions<'_>) -> Vec<Vec<Pt>> {
    pre_filter_wall_cells(raw_poly, opts)
        .into_iter()
        .filter_map(|(poly, eff_overhang)| post_round_wall_cell(&poly, opts, eff_overhang))
        .collect()
}
