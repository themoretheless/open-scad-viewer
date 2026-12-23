//! Canonical Rust `viewer_voronoi` cell generator supporting both trivalent
//! `trabecular` lattices and Voronoi/honeycomb/isogrid/triangles/grid patterns
//! with periodic perimeter wrapping, coupled floor mouths, rim notches, and clip-out.

use super::coupled_floor::{CoupledFloorOptions, emit_coupled_voronoi_floor};
use super::trabecular_cells::{TrabecularOptions, generate_trabecular_cells};
use super::trabecular_geom::{
    CoupleWallsSpec, FinalizeWallCellOptions, Pt, RimNotchSpec, bbox_of_poly, clip_overhang_roof,
    overlaps_keep_out, round_voronoi_cell, sanitize_and_ccw, signed_area,
};
use super::voronoi::{GradientMode, VoronoiLatticeOptions, generate_voronoi_cells};
use super::wall_clipping::{
    clamp_max_segs_for_panel, clip_cells_against_clip_out, clip_cells_around_notches,
    clip_to_inner_cavity, deterministic_wall_max_segs, finalize_wall_cells,
    warp_point_under_notches,
};
use crate::{Error, Result};

fn input(message: impl Into<String>) -> Error {
    Error::new("GEOMETRY_INVALID_INPUT", message)
}

#[derive(Clone, Debug)]
pub struct ViewerVoronoiOptions {
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub pattern: String,
    pub cell: f64,
    pub rib: f64,
    pub seed: f64,
    pub jitter: f64,
    pub overhang: f64,
    pub gradient: f64,
    pub gradient_mode: GradientMode,
    pub radius: f64,
    pub slope: f64,
    pub frame: f64,
    pub max_sites: usize,
    pub seam_offset: f64,
    pub seam_dir: f64,
    pub perimeter: f64,
    pub open_left: bool,
    pub open_right: bool,
    pub open_bottom: bool,
    pub keep_out: Vec<[f64; 4]>,
    pub clip_out: Vec<[f64; 4]>,
    pub notches: Vec<RimNotchSpec>,
    pub couple_walls: Option<CoupleWallsSpec>,
}

fn estimate_voronoi_sites(pattern: &str, w: f64, h: f64, cell: f64) -> usize {
    let nx = (w / cell).ceil().max(1.0) as usize;
    let ny = (h / cell).ceil().max(1.0) as usize;
    if pattern == "isogrid" {
        let rows = (h / (cell * 3_f64.sqrt() * 0.5)).ceil() as usize + 2;
        return (nx + 2) * rows * 2;
    }
    if pattern == "grid" || pattern == "triangles" {
        return nx * ny;
    }
    let rows = (h / (cell * 3_f64.sqrt() * 0.5)).ceil().max(1.0) as usize;
    nx * rows
}

#[allow(clippy::too_many_arguments)]
fn generate_tiled_deterministic_cells(
    pattern: &str,
    min_x: f64,
    max_x: f64,
    min_y: f64,
    max_y: f64,
    cell: f64,
    rib: f64,
    seed: f64,
    jitter: f64,
    overhang: f64,
    gradient: f64,
    gradient_mode: GradientMode,
    frame: f64,
) -> Result<Option<Vec<Vec<Pt>>>> {
    let h = max_y - min_y;
    let iso_rows = (h / (cell * 3_f64.sqrt() * 0.5)).ceil() as usize + 2;
    let ny = (h / cell).ceil().max(1.0) as usize;
    let hex_rows = (h / (cell * 3_f64.sqrt() * 0.5)).ceil().max(1.0) as usize;
    let raw_max_cols = if pattern == "isogrid" {
        (540 / (2 * iso_rows.max(1))).saturating_sub(2)
    } else if pattern == "grid" || pattern == "triangles" {
        540 / ny.max(1)
    } else {
        540 / hex_rows.max(1)
    };
    if raw_max_cols < 4 {
        return Ok(None);
    }
    let overlap_cols = (raw_max_cols / 4).min(3);
    let stride_cols = raw_max_cols.saturating_sub(2 * overlap_cols).max(1);
    let mut out = Vec::new();
    for chunk in 0..64 {
        let start_col = chunk * stride_cols;
        let tile_min_x = min_x + start_col as f64 * cell;
        let tile_max_x = tile_min_x + raw_max_cols as f64 * cell;
        let is_last = tile_max_x >= max_x - 1e-6;
        let keep_min_x = if chunk == 0 {
            f64::NEG_INFINITY
        } else {
            tile_min_x + overlap_cols as f64 * cell
        };
        let keep_max_x = if is_last {
            f64::INFINITY
        } else {
            tile_min_x + (overlap_cols + stride_cols) as f64 * cell
        };
        let chunk_cells = generate_voronoi_cells(&VoronoiLatticeOptions {
            min: [tile_min_x, min_y],
            max: [tile_max_x, max_y],
            pattern: pattern.into(),
            cell,
            rib,
            seed,
            jitter,
            overhang_angle: (overhang > 0.0).then_some(overhang),
            stress_gradient: gradient,
            gradient_mode,
            corner_radius: 0.0,
            slope: 0.0,
            frame,
            keep_out: Vec::new(),
            max_sites: 600,
        })?;
        for poly in chunk_cells {
            if poly.len() < 3 {
                continue;
            }
            let cx = poly.iter().map(|pt| pt[0]).sum::<f64>() / poly.len() as f64;
            if cx >= keep_min_x && cx < keep_max_x {
                out.push(poly);
            }
        }
        if is_last {
            break;
        }
    }
    Ok(Some(out))
}

#[allow(clippy::too_many_arguments)]
fn perimeter_voronoi_cells(
    pattern: &str,
    perimeter: f64,
    min_y: f64,
    max_y: f64,
    cell: f64,
    rib: f64,
    seed: f64,
    jitter: f64,
    overhang: f64,
    gradient: f64,
    gradient_mode: GradientMode,
    frame: f64,
    max_sites: usize,
) -> Result<Option<Vec<(Vec<Pt>, f64, f64)>>> {
    let pad = (cell * 1.5).max(20.0);
    let min_x = -pad;
    let max_x = perimeter + pad;
    let est = estimate_voronoi_sites(pattern, max_x - min_x, max_y - min_y, cell);
    let raw = if est <= 560 {
        Some(generate_voronoi_cells(&VoronoiLatticeOptions {
            min: [min_x, min_y],
            max: [max_x, max_y],
            pattern: pattern.into(),
            cell,
            rib,
            seed,
            jitter,
            overhang_angle: (overhang > 0.0).then_some(overhang),
            stress_gradient: gradient,
            gradient_mode,
            corner_radius: 0.0,
            slope: 0.0,
            frame,
            keep_out: Vec::new(),
            max_sites: max_sites.clamp(600, 600),
        })?)
    } else if pattern != "voronoi" && pattern != "web" {
        generate_tiled_deterministic_cells(
            pattern,
            min_x,
            max_x,
            min_y,
            max_y,
            cell,
            rib,
            seed,
            jitter,
            overhang,
            gradient,
            gradient_mode,
            frame,
        )?
    } else {
        None
    };
    Ok(raw.map(|polys| {
        polys
            .into_iter()
            .map(|poly| {
                let bb = bbox_of_poly(&poly);
                (poly, bb.min_x, bb.max_x)
            })
            .collect()
    }))
}

fn emit_coupled_organic_floor(
    o: &ViewerVoronoiOptions,
    spec: &CoupleWallsSpec,
) -> Result<Option<Vec<Vec<Pt>>>> {
    let pattern = o.pattern.as_str();
    let wall_max_y = match spec.wall_height {
        Some(wh) => (wh + spec.wall_rib * 0.5).max(0.5),
        None => (spec.wall_cell * 3.0).max(20.0),
    };
    let eff_jitter = if pattern == "honeycomb" {
        0.0
    } else {
        spec.wall_jitter
    };
    let Some(cached) = perimeter_voronoi_cells(
        pattern,
        spec.perimeter,
        -spec.wall_rib,
        wall_max_y,
        spec.wall_cell,
        spec.wall_rib,
        spec.wall_seed,
        eff_jitter,
        spec.wall_overhang,
        o.gradient,
        GradientMode::Vertical,
        0.0,
        600,
    )?
    else {
        return Ok(None);
    };
    let pad = (spec.wall_cell * 1.5).max(20.0);
    let wall_base_max_segs = deterministic_wall_max_segs(
        spec.perimeter,
        spec.span_x,
        wall_max_y,
        spec.wall_cell,
        spec.wall_cell,
    );
    let y_probe = 0.01;
    let mut raw_intervals: Vec<(f64, f64, f64)> = Vec::new();
    for (poly, min_x, max_x) in cached {
        if max_x < -1.0 || min_x > spec.perimeter + 1.0 {
            continue;
        }
        let Some(finalized) = finalize_wall_cells(
            &sanitize_and_ccw(&poly, 1e-5),
            &FinalizeWallCellOptions {
                min: [-pad, 0.0],
                max: [spec.perimeter + pad, wall_max_y],
                rib: spec.wall_rib,
                overhang: spec.wall_overhang,
                slope: 0.0,
                frame: 0.0,
                radius: spec.wall_radius.unwrap_or(o.radius),
                max_segs: wall_base_max_segs,
                keep_out: &[],
                notches: &[],
                open_left: true,
                open_right: true,
                open_bottom: true,
            },
        )
        .into_iter()
        .next() else {
            continue;
        };
        let mut xs = Vec::new();
        for i in 0..finalized.len() {
            let a = finalized[i];
            let b = finalized[(i + 1) % finalized.len()];
            if (a[1] <= y_probe && b[1] >= y_probe) || (b[1] <= y_probe && a[1] >= y_probe) {
                let dy = b[1] - a[1];
                if dy.abs() <= 1e-9 {
                    xs.extend([a[0], b[0]]);
                } else {
                    xs.push(a[0] + ((y_probe - a[1]) / dy) * (b[0] - a[0]));
                }
            }
        }
        if xs.len() < 2 {
            continue;
        }
        let b_min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let b_max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if b_max_x - b_min_x <= 0.1 {
            continue;
        }
        let mid = 0.5 * (b_min_x + b_max_x);
        if mid >= 0.0 && mid < spec.perimeter {
            raw_intervals.push((b_min_x, b_max_x, mid));
        }
    }
    raw_intervals.sort_by(|a, b| a.2.total_cmp(&b.2));
    let mut intervals: Vec<(f64, f64, f64)> = Vec::new();
    for item in raw_intervals {
        if intervals
            .last()
            .is_some_and(|prev| item.2 - prev.2 < spec.wall_rib * 0.4)
        {
            continue;
        }
        intervals.push(item);
    }
    if intervals.len() < 3 {
        return Ok(None);
    }
    let mut ribs = Vec::with_capacity(intervals.len());
    for i in 0..(intervals.len() - 1) {
        ribs.push(0.5 * (intervals[i].1 + intervals[i + 1].0) + spec.s_shift);
    }
    ribs.push(
        0.5 * (intervals[intervals.len() - 1].1 + intervals[0].0 + spec.perimeter) + spec.s_shift,
    );
    let wall_openings: Vec<[f64; 2]> = intervals
        .iter()
        .map(|iv| [iv.0 + spec.s_shift, iv.1 + spec.s_shift])
        .collect();
    Ok(Some(emit_coupled_voronoi_floor(
        &CoupledFloorOptions {
            min: o.min,
            max: o.max,
            cell: o.cell,
            rib: o.rib,
            seed: o.seed,
            jitter: if pattern == "honeycomb" {
                0.0
            } else {
                o.jitter
            },
            gradient: o.gradient,
            radius: o.radius,
            keep_out: &o.keep_out,
        },
        spec,
        Some(&ribs),
        Some(&wall_openings),
    )))
}

fn emit_coupled_rust_floor(
    o: &ViewerVoronoiOptions,
    spec: &CoupleWallsSpec,
) -> Result<Option<Vec<Vec<Pt>>>> {
    let pattern = o.pattern.as_str();
    if matches!(pattern, "voronoi" | "web" | "honeycomb") {
        return emit_coupled_organic_floor(o, spec);
    }
    let aligned_min_x =
        o.min[0] + spec.inner_r - ((spec.inner_r + o.cell) / o.cell).ceil() * o.cell;
    let nx = ((o.max[0] - aligned_min_x + o.cell) / o.cell)
        .ceil()
        .max(1.0);
    let aligned_max_x = aligned_min_x + nx * o.cell;
    let aligned_min_y =
        o.min[1] + spec.inner_r - ((spec.inner_r + o.cell) / o.cell).ceil() * o.cell;
    let ny = ((o.max[1] - aligned_min_y + o.cell) / o.cell)
        .ceil()
        .max(1.0);
    let aligned_max_y = aligned_min_y + ny * o.cell;
    if estimate_voronoi_sites(
        pattern,
        aligned_max_x - aligned_min_x,
        aligned_max_y - aligned_min_y,
        o.cell,
    ) > 580
    {
        return Ok(None);
    }
    let raw_cells = generate_voronoi_cells(&VoronoiLatticeOptions {
        min: [aligned_min_x, aligned_min_y],
        max: [aligned_max_x, aligned_max_y],
        pattern: o.pattern.clone(),
        cell: o.cell,
        rib: o.rib,
        seed: o.seed,
        jitter: o.jitter,
        overhang_angle: None,
        stress_gradient: o.gradient,
        gradient_mode: GradientMode::Radial,
        corner_radius: 0.0,
        slope: 0.0,
        frame: 0.0,
        keep_out: Vec::new(),
        max_sites: 600,
    })?;
    let flare_out = if o.radius > 0.1 { o.radius + 1.5 } else { 0.0 };
    let clip_min = [o.min[0] - flare_out, o.min[1] - flare_out];
    let clip_max = [o.max[0] + flare_out, o.max[1] + flare_out];
    let clip_r = if spec.inner_r > 0.0 {
        spec.inner_r + flare_out
    } else {
        0.0
    };
    let mut kept = Vec::new();
    for poly in raw_cells {
        let inner = clip_to_inner_cavity(&poly, o.min, o.max, spec.inner_r);
        if inner.len() < 3 {
            continue;
        }
        let bb = bbox_of_poly(&inner);
        if bb.width < o.rib * 1.1
            || bb.height < o.rib * 1.1
            || signed_area(&inner).abs() < o.rib * o.rib * 0.75
        {
            continue;
        }
        if !o.keep_out.iter().any(|&rect| overlaps_keep_out(&inner, rect)) {
            kept.push(if flare_out > 0.0 {
                clip_to_inner_cavity(&poly, clip_min, clip_max, clip_r)
            } else {
                inner
            });
        }
    }
    if o.radius <= 1e-4 {
        return Ok(Some(kept));
    }
    let max_segs = clamp_max_segs_for_panel(&kept, 8, false);
    Ok(Some(
        kept.into_iter()
            .map(|poly| round_voronoi_cell(&poly, o.radius, 0.0, max_segs, None))
            .collect(),
    ))
}

fn emit_perimeter_sliced_cells(
    o: &ViewerVoronoiOptions,
    cached: Vec<(Vec<Pt>, f64, f64)>,
) -> Vec<Vec<Pt>> {
    let span = o.max[0] - o.min[0];
    let s_a = o.seam_offset;
    let s_b = o.seam_offset + o.seam_dir * span;
    let s_min = s_a.min(s_b);
    let s_max = s_a.max(s_b);
    let base_max_segs = deterministic_wall_max_segs(
        o.perimeter,
        span,
        o.max[1] - o.min[1],
        o.cell,
        o.cell,
    );
    let selected: Vec<_> = cached
        .into_iter()
        .filter(|(_, min_x, max_x)| *max_x >= s_min - 1.0 && *min_x <= s_max + 1.0)
        .collect();
    let sel_polys: Vec<Vec<Pt>> = selected.iter().map(|(p, _, _)| p.clone()).collect();
    let max_segs = clamp_max_segs_for_panel(&sel_polys, base_max_segs, false);
    let mut cells = Vec::new();
    for (poly, _, _) in selected {
        let mapped: Vec<Pt> = poly
            .into_iter()
            .map(|[sx, sy]| {
                let lx = o.min[0] + (sx - o.seam_offset) * o.seam_dir;
                if !o.notches.is_empty() {
                    warp_point_under_notches(lx, sy, o.min[1], o.max[1], &o.notches)
                } else {
                    [lx, sy]
                }
            })
            .collect();
        let local_poly = sanitize_and_ccw(&mapped, 1e-5);
        cells.extend(finalize_wall_cells(
            &local_poly,
            &FinalizeWallCellOptions {
                min: o.min,
                max: o.max,
                rib: o.rib,
                overhang: o.overhang,
                slope: 0.0,
                frame: o.frame,
                radius: o.radius,
                max_segs,
                keep_out: &o.keep_out,
                notches: &o.notches,
                open_left: o.open_left,
                open_right: o.open_right,
                open_bottom: o.open_bottom,
            },
        ));
    }
    cells
}

fn emit_local_voronoi_cells(o: &ViewerVoronoiOptions) -> Result<Vec<Vec<Pt>>> {
    let cells = generate_voronoi_cells(&VoronoiLatticeOptions {
        min: o.min,
        max: o.max,
        pattern: o.pattern.clone(),
        cell: o.cell,
        rib: o.rib,
        seed: o.seed,
        jitter: o.jitter,
        overhang_angle: (o.overhang > 0.0).then_some(o.overhang),
        stress_gradient: o.gradient,
        gradient_mode: o.gradient_mode,
        corner_radius: 0.0,
        slope: o.slope,
        frame: o.frame,
        keep_out: o.keep_out.clone(),
        max_sites: o.max_sites,
    })?;
    let roof_limit = if o.overhang > 0.0 { o.overhang } else { 45.0 };
    let filtered: Vec<(Vec<Pt>, f64)> = if !o.notches.is_empty() {
        let mut out = Vec::new();
        for cell_poly in cells {
            let warped: Vec<Pt> = cell_poly
                .into_iter()
                .map(|[px, py]| warp_point_under_notches(px, py, o.min[1], o.max[1], &o.notches))
                .collect();
            for item in clip_cells_around_notches(&warped, &o.notches, roof_limit) {
                let mut p = item.poly;
                let eff_ovh = if o.overhang > 0.0 {
                    o.overhang
                } else if item.touched_notch {
                    45.0
                } else {
                    0.0
                };
                if o.overhang > 0.0 {
                    p = clip_overhang_roof(&p, o.overhang);
                    if p.len() < 3 {
                        continue;
                    }
                }
                let bb = bbox_of_poly(&p);
                let min_f = if item.touched_notch { 1.2 } else { 1.35 };
                let area_f = if item.touched_notch { 0.8 } else { 0.9 };
                if bb.width < o.rib * min_f
                    || bb.height < o.rib * min_f
                    || signed_area(&p).abs() < o.rib * o.rib * area_f
                {
                    continue;
                }
                out.push((p, eff_ovh));
            }
        }
        out
    } else {
        cells.into_iter().map(|p| (p, o.overhang)).collect()
    };
    let total_corners: usize = if o.radius > 1e-4 {
        filtered.iter().map(|(p, _)| p.len()).sum()
    } else {
        0
    };
    let base_max_segs = 2000_usize
        .checked_div(total_corners)
        .map_or(12, |segments| segments.clamp(3, 12));
    let filt_polys: Vec<Vec<Pt>> = filtered.iter().map(|(p, _)| p.clone()).collect();
    let max_segs = clamp_max_segs_for_panel(&filt_polys, base_max_segs, false);
    Ok(if o.radius > 1e-4 {
        filtered
            .into_iter()
            .map(|(p, eff)| round_voronoi_cell(&p, o.radius, eff, max_segs, None))
            .collect()
    } else {
        filtered.into_iter().map(|(p, _)| p).collect()
    })
}

pub fn generate_viewer_voronoi(o: &ViewerVoronoiOptions) -> Result<Vec<Vec<Pt>>> {
    if ![
        "trabecular",
        "voronoi",
        "web",
        "honeycomb",
        "isogrid",
        "triangles",
        "grid",
    ]
    .contains(&o.pattern.as_str())
    {
        return Err(input(
            "viewer_voronoi pattern must be trabecular, voronoi, honeycomb, isogrid, triangles or grid",
        ));
    }
    if o.overhang < 0.0 {
        return Err(input("viewer_voronoi overhang must be non-negative"));
    }
    let mut out_cells = if o.pattern == "trabecular" {
        if o.cell <= 0.0 || o.rib <= 0.0 {
            return Err(input("viewer_voronoi cell and rib must be positive"));
        }
        generate_trabecular_cells(&TrabecularOptions {
            min: o.min,
            max: o.max,
            cell: o.cell,
            rib: o.rib,
            seed: o.seed,
            jitter: o.jitter,
            overhang: o.overhang,
            gradient: o.gradient,
            gradient_mode: o.gradient_mode,
            slope: o.slope,
            frame: o.frame,
            radius: o.radius,
            keep_out: &o.keep_out,
            notches: &o.notches,
            seam_offset: o.seam_offset,
            seam_dir: o.seam_dir,
            perimeter: o.perimeter,
            open_left: o.open_left,
            open_right: o.open_right,
            open_bottom: o.open_bottom,
            couple_walls: if o.gradient_mode == GradientMode::Radial {
                o.couple_walls.as_ref()
            } else {
                None
            },
        })
    } else {
        let coupled = if o.gradient_mode == GradientMode::Radial
            && let Some(ref spec) = o.couple_walls
        {
            emit_coupled_rust_floor(o, spec)?
        } else {
            None
        };
        if let Some(cells) = coupled {
            cells
        } else if o.perimeter > 0.0
            && o.slope.abs() < 1e-6
            && let Some(cached) = perimeter_voronoi_cells(
                &o.pattern,
                o.perimeter,
                if o.open_bottom {
                    o.min[1] - o.rib
                } else {
                    o.min[1]
                },
                o.max[1],
                o.cell,
                o.rib,
                o.seed,
                o.jitter,
                o.overhang,
                o.gradient,
                o.gradient_mode,
                o.frame,
                o.max_sites,
            )?
        {
            emit_perimeter_sliced_cells(o, cached)
        } else {
            emit_local_voronoi_cells(o)?
        }
    };

    if !o.clip_out.is_empty() {
        let bounds = if o.couple_walls.is_some() && o.gradient_mode == GradientMode::Radial {
            Some((o.min, o.max))
        } else {
            None
        };
        out_cells = clip_cells_against_clip_out(out_cells, &o.clip_out, o.rib, o.radius, bounds);
    }
    Ok(out_cells)
}
