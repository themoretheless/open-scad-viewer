//! Planar cell generation shared by exact prismatic cuts and mesh lattice tools.
//! Only the output polygons cross the boundary between these kernels.
use crate::{Error, Result};

fn input(message: impl Into<String>) -> Error {
    Error::new("GEOMETRY_INVALID_INPUT", message)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GradientMode {
    None,
    Vertical,
    Radial,
}

#[derive(Clone, Debug)]
pub struct VoronoiLatticeOptions {
    pub min: [f64; 2],
    pub max: [f64; 2],
    pub pattern: String,
    pub cell: f64,
    pub rib: f64,
    pub seed: f64,
    pub jitter: f64,
    pub overhang_angle: Option<f64>,
    pub stress_gradient: f64,
    pub gradient_mode: GradientMode,
    pub corner_radius: f64,
    pub slope: f64,
    pub frame: f64,
    pub keep_out: Vec<[f64; 4]>,
    pub max_sites: usize,
}

mod clipping;
use clipping::*;

fn validate_voronoi_options(o: &VoronoiLatticeOptions) -> Result<()> {
    if !o.min.iter().chain(o.max.iter()).all(|v| v.is_finite())
        || !o.cell.is_finite()
        || o.cell <= 0.0
        || !o.rib.is_finite()
        || o.rib <= 0.0
        || !o.seed.is_finite()
        || o.seed.fract() != 0.0
        || !o.stress_gradient.is_finite()
        || !(0.0..=2.0).contains(&o.stress_gradient)
        || !o.corner_radius.is_finite()
        || o.corner_radius < 0.0
        || !o.slope.is_finite()
        || !o.frame.is_finite()
        || o.frame < 0.0
    {
        return Err(input(
            "Lightening cells must use positive finite parameters.",
        ));
    }
    if !o.jitter.is_finite() || !(0.0..=1.0).contains(&o.jitter) {
        return Err(input("Lightening jitter must be between 0 and 1."));
    }
    if let Some(angle) = o.overhang_angle
        && (!angle.is_finite() || !(10.0..=80.0).contains(&angle))
    {
        return Err(input("Overhang angle must be between 10 and 80 degrees."));
    }
    if o.max_sites == 0 || o.keep_out.iter().flatten().any(|v| !v.is_finite()) {
        return Err(input(
            "Voronoi lattice limits or keep-out bounds are invalid.",
        ));
    }
    Ok(())
}

fn generate_raw_cells(
    pattern: &str,
    boundary: &[[f64; 2]],
    b_min: [f64; 2],
    b_max: [f64; 2],
    o: &VoronoiLatticeOptions,
) -> Result<Vec<Vec<[f64; 2]>>> {
    let width = b_max[0] - b_min[0];
    let height = b_max[1] - b_min[1];
    let nx_f = (width / o.cell).ceil().max(1.0);
    let ny_f = (height / o.cell).ceil().max(1.0);
    if !nx_f.is_finite() || !ny_f.is_finite() {
        return Err(input("Lightening domain has non-finite size."));
    }
    let nx = nx_f as usize;
    let ny = ny_f as usize;
    let dx = width / nx as f64;
    let dy = height / ny as f64;
    let rect = |x: f64, y: f64, w: f64, h: f64| -> Vec<[f64; 2]> {
        vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
    };
    let planes = domain_planes(o.min, o.max, o.slope, o.frame);
    let clip_to_domain = |mut poly: Vec<[f64; 2]>| -> Vec<[f64; 2]> {
        for (n, d) in planes {
            poly = clip_polygon(poly, n, d);
            if poly.len() < 3 {
                return Vec::new();
            }
        }
        poly
    };
    let mut cells = Vec::new();
    match pattern {
        "grid" | "triangles" => {
            if nx.saturating_mul(ny) > o.max_sites {
                return Err(input(format!(
                    "More than {} cells. Increase cell size.",
                    o.max_sites
                )));
            }
            for y in 0..ny {
                for x in 0..nx {
                    let p = rect(b_min[0] + x as f64 * dx, b_min[1] + y as f64 * dy, dx, dy);
                    let candidates = if pattern == "grid" {
                        vec![p]
                    } else {
                        vec![vec![p[0], p[1], p[2]], vec![p[0], p[2], p[3]]]
                    };
                    for tri in candidates {
                        let clipped = if o.frame > 0.0 || o.slope != 0.0 {
                            clip_to_domain(tri)
                        } else {
                            tri
                        };
                        if clipped.len() >= 3 {
                            cells.push(clipped);
                        }
                    }
                }
            }
        }
        "isogrid" => {
            let h = o.cell * 3_f64.sqrt() / 2.0;
            if !h.is_finite() || h <= 0.0 {
                return Err(input("Isogrid requires finite increasing bounds."));
            }
            let cols = (width / o.cell).ceil() + 2.0;
            let rows = (height / h).ceil() + 2.0;
            if !cols.is_finite() || !rows.is_finite() || cols * rows * 2.0 > o.max_sites as f64 {
                return Err(input(format!(
                    "More than {} cells. Increase cell size.",
                    o.max_sites
                )));
            }
            let at = |i: i32, j: i32| {
                [
                    b_min[0] + (i as f64 + j as f64 * 0.5) * o.cell,
                    b_min[1] + j as f64 * h,
                ]
            };
            for j in -1_i32..rows as i32 {
                for i in -j.div_euclid(2) - 2..cols as i32 {
                    for tri in [
                        vec![at(i, j), at(i + 1, j), at(i, j + 1)],
                        vec![at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)],
                    ] {
                        if tri.iter().flatten().any(|v| !v.is_finite()) {
                            return Err(input("Isogrid exceeds finite numeric range."));
                        }
                        let polygon = clip_to_domain(tri);
                        if polygon.len() >= 3 && polygon_area(&polygon) > o.rib * o.rib / 4.0 {
                            cells.push(polygon);
                        }
                    }
                }
            }
        }
        "honeycomb" | "web" | "voronoi" => {
            let mut seed = o.seed.rem_euclid(4_294_967_296.0) as u32;
            let mut random = || {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                seed as f64 / 4_294_967_296.0
            };
            let rows = (height / (o.cell * 3_f64.sqrt() / 2.0)).ceil().max(1.0) as usize;
            if nx.saturating_mul(rows) > o.max_sites {
                return Err(input(format!(
                    "More than {} sites. Increase cell size.",
                    o.max_sites
                )));
            }
            let mut sites = Vec::with_capacity(nx * rows);
            let jit = if pattern == "honeycomb" {
                0.0
            } else {
                o.jitter
            };
            for y in 0..rows {
                for x in 0..nx {
                    let xx = b_min[0]
                        + (x as f64 + 0.25 + (y % 2) as f64 * 0.5 + (random() - 0.5) * jit) * dx;
                    let yy = b_min[1]
                        + (y as f64 + 0.5 + (random() - 0.5) * jit) * (height / rows as f64);
                    sites.push([xx, yy]);
                }
            }
            for a in &sites {
                let mut polygon = boundary.to_vec();
                for b in &sites {
                    if a == b {
                        continue;
                    }
                    let n = [b[0] - a[0], b[1] - a[1]];
                    let d = (b[0] * b[0] + b[1] * b[1] - a[0] * a[0] - a[1] * a[1]) / 2.0;
                    polygon = clip_polygon(polygon, n, d);
                    if polygon.len() < 3 {
                        break;
                    }
                }
                if polygon.len() >= 3 {
                    cells.push(polygon);
                }
            }
        }
        _ => return Err(input("Unknown lightening pattern.")),
    }
    Ok(cells)
}

pub fn generate_voronoi_cells(options: &VoronoiLatticeOptions) -> Result<Vec<Vec<[f64; 2]>>> {
    validate_voronoi_options(options)?;
    if options.pattern == "isogrid"
        && (options.max[0] <= options.min[0] || options.max[1] <= options.min[1])
    {
        return Err(input("Isogrid requires finite increasing bounds."));
    }
    let boundary = framed_boundary(options.min, options.max, options.slope, options.frame);
    if boundary.len() < 3 {
        return Ok(Vec::new());
    }
    let (b_min, b_max) = bounds_of(&boundary);
    if b_max[0] - b_min[0] <= options.rib || b_max[1] - b_min[1] <= options.rib {
        return Ok(Vec::new());
    }
    let raw_cells = generate_raw_cells(&options.pattern, &boundary, b_min, b_max, options)?;
    let mut out = Vec::with_capacity(raw_cells.len());
    for cell in raw_cells {
        let c = centroid_of(&cell);
        let local_rib = local_rib_width(
            c,
            b_min,
            b_max,
            options.rib,
            options.stress_gradient,
            options.gradient_mode,
        );
        let mut poly = inset_polygon(cell, local_rib * 0.5);
        if poly.len() < 3 {
            continue;
        }
        if !options.keep_out.is_empty()
            && options
                .keep_out
                .iter()
                .any(|&rect| polygon_overlaps_aabb(&poly, rect))
        {
            continue;
        }
        if let Some(angle) = options.overhang_angle {
            poly = clip_overhang_roof(poly, angle);
        } else if options.corner_radius > 1e-4 {
            poly = round_convex_polygon(poly, options.corner_radius);
        } else {
            poly = sanitize_polygon(poly, 1e-6);
        }
        if poly.len() >= 3 && polygon_area(&poly) > local_rib * local_rib / 8.0 {
            out.push(poly);
        }
    }
    Ok(out)
}

pub fn generate_lightening_cells(
    min: [f64; 2],
    max: [f64; 2],
    pattern: &str,
    cell: f64,
    rib: f64,
    seed0: f64,
    jitter: f64,
) -> Result<Vec<Vec<[f64; 2]>>> {
    generate_voronoi_cells(&VoronoiLatticeOptions {
        min,
        max,
        pattern: pattern.to_string(),
        cell,
        rib,
        seed: seed0,
        jitter,
        overhang_angle: None,
        stress_gradient: 0.0,
        gradient_mode: GradientMode::None,
        corner_radius: 0.0,
        slope: 0.0,
        frame: 0.0,
        keep_out: Vec::new(),
        max_sites: 144,
    })
}

#[cfg(test)]
mod cases;
