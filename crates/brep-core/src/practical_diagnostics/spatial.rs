//! Spatial grid, control-net AABB culling, and bounded sampling helpers for practical B-rep diagnostics.

use super::{checked, point_distance};
use crate::Result;
use nurbs_core::{curve::Curve, surface::Surface};

pub(super) fn control_points_aabb_3d<'a>(
    points: impl Iterator<Item = &'a Vec<f64>>,
) -> Result<[[f64; 3]; 2]> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for p in points {
        checked(p.len() == 3, "Expected three-dimensional control point")?;
        for axis in 0..3 {
            min[axis] = min[axis].min(p[axis]);
            max[axis] = max[axis].max(p[axis]);
        }
    }
    Ok([min, max])
}

pub(super) fn aabb_min_distance_sq(a: &[[f64; 3]; 2], b: &[[f64; 3]; 2]) -> f64 {
    let mut sq = 0_f64;
    for axis in 0..3 {
        let gap = (a[0][axis] - b[1][axis])
            .max(b[0][axis] - a[1][axis])
            .max(0.);
        sq += gap * gap;
    }
    sq
}

pub(super) fn spatial_grid_cell(point: &[f64; 3], inv_cell: f64) -> Option<[i64; 3]> {
    const LIMIT: f64 = (i64::MAX / 8) as f64;
    let mut cell = [0i64; 3];
    for axis in 0..3 {
        let scaled = (point[axis] * inv_cell).floor();
        if !scaled.is_finite() || scaled.abs() > LIMIT {
            return None;
        }
        cell[axis] = scaled as i64;
    }
    Some(cell)
}

pub(super) fn index_vertices_by_cell(
    points: impl Iterator<Item = [f64; 3]>,
    inv_cell: f64,
) -> Option<std::collections::HashMap<[i64; 3], Vec<usize>>> {
    if !inv_cell.is_finite() || inv_cell <= 0. {
        return None;
    }
    let mut grid: std::collections::HashMap<[i64; 3], Vec<usize>> =
        std::collections::HashMap::new();
    for (idx, point) in points.enumerate() {
        let cell = spatial_grid_cell(&point, inv_cell)?;
        grid.entry(cell).or_default().push(idx);
    }
    Some(grid)
}

pub(super) fn collect_upper_cell_neighbors(
    grid: &std::collections::HashMap<[i64; 3], Vec<usize>>,
    base: [i64; 3],
    min_exclusive: usize,
    out: &mut Vec<usize>,
) {
    out.clear();
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if let Some(bucket) = grid.get(&[base[0] + dx, base[1] + dy, base[2] + dz]) {
                    for &j in bucket {
                        if j > min_exclusive {
                            out.push(j);
                        }
                    }
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
}

pub(super) fn edge_sample_residual_bounded(
    a: &Curve,
    b: &Curve,
    reversed: bool,
    samples: usize,
    tolerance_mm: f64,
) -> Result<Option<f64>> {
    let da = a.domain();
    let db = b.domain();
    let mut maximum = 0_f64;
    for i in 0..samples {
        let ta = i as f64 / (samples - 1) as f64;
        let tb = if reversed { 1. - ta } else { ta };
        let pa = a.evaluate(da[0] + ta * (da[1] - da[0]))?.point;
        let pb = b.evaluate(db[0] + tb * (db[1] - db[0]))?.point;
        let dist = point_distance(&pa, &pb)?;
        if dist > tolerance_mm {
            return Ok(None);
        }
        maximum = maximum.max(dist);
    }
    Ok(Some(maximum))
}

pub(super) fn surface_domain(surface: &Surface) -> Result<[[f64; 2]; 2]> {
    surface.validate()?;
    Ok([
        [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ],
        [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ],
    ])
}

pub(super) fn surface_sample_residual_bounded(
    a: &Surface,
    da: [[f64; 2]; 2],
    b: &Surface,
    db: [[f64; 2]; 2],
    samples: usize,
    tolerance_mm: f64,
) -> Result<Option<f64>> {
    let mut maximum = 0_f64;
    for i in 0..samples {
        let s = i as f64 / (samples - 1) as f64;
        let ua = da[0][0] + s * (da[0][1] - da[0][0]);
        let ub = db[0][0] + s * (db[0][1] - db[0][0]);
        for j in 0..samples {
            let t = j as f64 / (samples - 1) as f64;
            let va = da[1][0] + t * (da[1][1] - da[1][0]);
            let vb = db[1][0] + t * (db[1][1] - db[1][0]);
            let dist = point_distance(&a.evaluate(ua, va)?.point, &b.evaluate(ub, vb)?.point)?;
            if dist > tolerance_mm {
                return Ok(None);
            }
            maximum = maximum.max(dist);
        }
    }
    Ok(Some(maximum))
}

pub(super) fn single_coedge_residual(
    model: &crate::Model,
    record: &super::EdgeUseRecord,
    tolerance_mm: f64,
    samples: usize,
) -> Result<super::CoedgeResidual> {
    let coedge = &model.loops[record.address.loop_id].coedges[record.address.coedge];
    let edge = &model.edges[record.edge];
    let face = &model.faces[record.address.face];
    edge.curve.validate()?;
    coedge.pcurve.validate()?;
    let domain = surface_domain(&face.surface)?;
    let ed = edge.curve.domain();
    let pd = coedge.pcurve.domain();
    let trim = coedge.trim();
    let curve_clock = trim.map_or(ed, |t| t.curve_parameter);
    let pcurve_clock = trim.map_or(pd, |t| t.pcurve_parameter);
    let mut maximum = 0_f64;
    let mut worst = 0;
    for i in 0..samples {
        let s = i as f64 / (samples - 1) as f64;
        let edge_s = if coedge.reversed { 1. - s } else { s };
        let world_t = curve_clock[0] + edge_s * (curve_clock[1] - curve_clock[0]);
        let uv_t = pcurve_clock[0] + s * (pcurve_clock[1] - pcurve_clock[0]);
        let world = edge.curve.evaluate(world_t)?.point;
        let mut uv = coedge.pcurve.evaluate(uv_t)?.point;
        checked(uv.len() == 2, "Pcurve must be two-dimensional")?;
        if let Some(trim) = trim {
            let lift = if s < 0.5 { trim.periodic_lift[0] } else { trim.periodic_lift[1] };
            if face.surface.periodic_u {
                uv[0] += lift[0] as f64 * (domain[0][1] - domain[0][0]);
            }
            if face.surface.periodic_v {
                uv[1] += lift[1] as f64 * (domain[1][1] - domain[1][0]);
            }
        }
        let lifted = face.surface.evaluate(uv[0], uv[1])?.point;
        let residual = point_distance(&world, &lifted)?;
        if residual > maximum {
            maximum = residual;
            worst = i;
        }
    }
    Ok(super::CoedgeResidual {
        address: record.address,
        maximum_residual_mm: maximum,
        worst_sample: worst,
        within_tolerance: maximum <= tolerance_mm,
    })
}

#[derive(Default)]
pub(super) struct DisjointSet {
    parent: Vec<usize>,
    rank: Vec<usize>,
}
impl DisjointSet {
    pub(super) fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }
    pub(super) fn find(&mut self, value: usize) -> usize {
        let mut root = value;
        while self.parent[root] != root {
            root = self.parent[root];
        }
        let mut current = value;
        while self.parent[current] != current {
            let next = self.parent[current];
            self.parent[current] = root;
            current = next;
        }
        root
    }
    pub(super) fn union(&mut self, a: usize, b: usize) {
        let mut a = self.find(a);
        let mut b = self.find(b);
        if a == b {
            return;
        }
        if self.rank[a] < self.rank[b] || (self.rank[a] == self.rank[b] && a > b) {
            std::mem::swap(&mut a, &mut b);
        }
        self.parent[b] = a;
        if self.rank[a] == self.rank[b] {
            self.rank[a] += 1;
        }
    }
}
