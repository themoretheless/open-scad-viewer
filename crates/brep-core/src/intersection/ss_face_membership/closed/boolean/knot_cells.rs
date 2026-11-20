//! Transfer an inner difference from a quadratic reference to the original
//! piecewise roofs. All four surfaces are restricted on the same exact grid.
use super::*;
use crate::Surface;
use nurbs_core::editing::exact_surface_knot_insertion::tile_tensor_surface;

fn cuts(knots: &[f64]) -> Option<Vec<f64>> {
    if knots.len() < 6 || knots[..3] != [0.; 3] || knots[knots.len() - 3..] != [1.; 3] {
        return None;
    }
    let mut cuts = knots[3..knots.len() - 3].to_vec();
    if cuts.iter().any(|&k| !(0. < k && k < 1.)) || cuts.windows(3).any(|w| w[0] == w[2]) {
        return None;
    }
    cuts.dedup();
    Some(cuts)
}

fn tiles(s: &Surface, grid: &[Vec<f64>; 2], budget: &mut u64) -> Option<Vec<Surface>> {
    if *budget == 0 {
        return None;
    }
    let report = tile_tensor_surface(s, &grid[0], &grid[1], *budget).ok()?;
    *budget -= report.work_used;
    let patches = report.patches?;
    patches
        .iter()
        .all(|cell| {
            cell.control_points.len() == 3
                && cell.control_points.iter().all(|row| row.len() == 3)
                && cell
                    .weights
                    .iter()
                    .flatten()
                    .all(|&w| w == cell.weights[0][0])
        })
        .then_some(patches)
}

// Floating extrapolation only proposes a reference. Every accepted identity
// and inequality below uses exact restrictions of its actual stored poles.
fn reference(tile: &Surface) -> Surface {
    let mut s = tile.clone();
    for axis in 0..2 {
        let end = if axis == 0 {
            s.knots_u[3]
        } else {
            s.knots_v[3]
        };
        let t = 1. / end;
        for n in 0..3 {
            for k in 0..3 {
                let read = |i: usize| {
                    if axis == 0 {
                        s.control_points[i][n][k]
                    } else {
                        s.control_points[n][i][k]
                    }
                };
                let (a, b, c) = (read(0), read(1), read(2));
                let middle = a + t * (b - a);
                let last = a + t * (2. * (b - a) + t * ((c - b) - (b - a)));
                if axis == 0 {
                    s.control_points[1][n][k] = middle;
                    s.control_points[2][n][k] = last;
                } else {
                    s.control_points[n][1][k] = middle;
                    s.control_points[n][2][k] = last;
                }
            }
        }
    }
    s.knots_u = vec![0., 0., 0., 1., 1., 1.];
    s.knots_v = s.knots_u.clone();
    s.weights = vec![vec![1.; 3]; 3];
    s
}

pub(super) fn subtract(a: &Model, b: &Model, ac: [usize; 2], bc: [usize; 2]) -> Result<Model> {
    let roofs = [&a.faces[ac[0]].surface, &b.faces[bc[0]].surface];
    if roofs.iter().any(|s| {
        s.degree_u != 2
            || s.degree_v != 2
            || s.periodic_u
            || s.periodic_v
            || s.weights.iter().flatten().any(|&w| w != s.weights[0][0])
    }) {
        return Err(unproven("Unsupported quadratic roof basis"));
    }
    let mut grid = [
        cuts(&roofs[0].knots_u).ok_or_else(|| unproven("Invalid roof U knots"))?,
        cuts(&roofs[0].knots_v).ok_or_else(|| unproven("Invalid roof V knots"))?,
    ];
    for (v, k) in grid.iter_mut().zip([&roofs[1].knots_u, &roofs[1].knots_v]) {
        v.extend(cuts(k).ok_or_else(|| unproven("Invalid cutter knots"))?);
        v.sort_by(f64::total_cmp);
        v.dedup();
    }
    let cols = grid[0].len() + 1;
    let rows = grid[1].len() + 1;
    if !(2..=64).contains(&cols.saturating_mul(rows)) {
        return Err(unproven("Need a bounded multispan roof grid"));
    }
    let floor = a.faces[ac[1]].surface.control_points[0][0][2];
    if b.faces[bc[1]].surface.control_points[0][0][2] != floor {
        return Err(unproven("Mismatched column floors"));
    }
    let mut budget = 1_000_000;
    let original = [
        tiles(roofs[0], &grid, &mut budget).ok_or_else(|| unproven("Exact roof tiling refused"))?,
        tiles(roofs[1], &grid, &mut budget).ok_or_else(|| unproven("Exact roof tiling refused"))?,
    ];
    let refs = [reference(&original[0][0]), reference(&original[1][0])];
    let comparison = [
        tiles(&refs[0], &grid, &mut budget).ok_or_else(|| unproven("Exact roof tiling refused"))?,
        tiles(&refs[1], &grid, &mut budget).ok_or_else(|| unproven("Exact roof tiling refused"))?,
    ];
    for n in 0..cols * rows {
        let mut equal = true;
        let mut outside = true;
        for u in 0..3 {
            for v in 0..3 {
                let boundary = (n % cols == 0 && u == 0)
                    || (n % cols + 1 == cols && u == 2)
                    || (n / cols == 0 && v == 0)
                    || (n / cols + 1 == rows && v == 2);
                let mut z = [[0.; 2]; 2];
                for (kind, cells) in [&original, &comparison].iter().enumerate() {
                    for side in 0..2 {
                        let cell = &cells[side][n];
                        let p = &cell.control_points[u][v];
                        if p[..2] != comparison[0][n].control_points[u][v][..2] || p[2] <= floor {
                            return Err(unproven("Projection identity or floor clearance refused"));
                        }
                        z[kind][side] = p[2];
                    }
                }
                if z[0] != z[1] && boundary {
                    return Err(unproven("Source perimeter differs from the reference"));
                }
                equal &= z[0] == z[1];
                outside &= z[0][0] < z[0][1] && z[1][0] < z[1][1];
            }
        }
        if !equal && !outside {
            return Err(unproven(
                "Unclassified intersection inside a changed knot cell",
            ));
        }
    }
    // The certified reference columns prove a common injective XY chart and
    // the actual floor, walls, trims and orientation. The original XY and
    // perimeter agree identically; every roof stays strictly above the floor.
    // In changed cells the entire stock column is removed in both models.
    let (mut first, mut second) = (a.clone(), b.clone());
    let [ra, rb] = refs;
    first.faces[ac[0]].surface = ra;
    second.faces[bc[0]].surface = rb;
    let mut result = super::closed_difference(&first, &second, ac, bc)?;
    result.refresh_change_set(&[a, b]);
    Ok(result)
}
