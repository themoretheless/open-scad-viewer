//! Independent Cartesian material-volume bounds on the original qualified operands.
//! Cells touched by a conservative surface enclosure retain both possibilities.
use super::*;

pub struct PartitionVolume {
    cells: [[usize; 3]; 3],
    unit: [Q; 2],
}

impl PartitionVolume {
    /// Exact rational bounds for the selected material. Unresolved boundary
    /// cells contribute their full possible measure to the upper bound.
    pub fn bounds(&self, op: BooleanMaterialOp, side: BooleanSourceSide) -> [Q; 2] {
        let mut counts = [0usize; 2];
        for a in 0..3 {
            for b in 0..3 {
                let mut all = true;
                let mut any = false;
                for i in [false, true] {
                    for j in [false, true] {
                        if (a == 2 || a == usize::from(i)) && (b == 2 || b == usize::from(j)) {
                            let inside = match side {
                                BooleanSourceSide::First => op.material(i, j),
                                BooleanSourceSide::Second => op.material(j, i),
                            };
                            all &= inside;
                            any |= inside;
                        }
                    }
                }
                if all {
                    counts[0] += self.cells[a][b];
                }
                if any {
                    counts[1] += self.cells[a][b];
                }
            }
        }
        std::array::from_fn(|k| &self.unit[k] * Q::from_integer(counts[k].into()))
    }
}

pub(super) fn stations(lo: f64, hi: f64, n: usize) -> Result<Vec<f64>> {
    let mut out = Vec::with_capacity(n + 1);
    out.push(lo);
    for i in 1..n {
        let t = i as f64 / n as f64;
        out.push(lo * (1. - t) + hi * t);
    }
    out.push(hi);
    if out
        .windows(2)
        .any(|p| !p[0].is_finite() || !p[1].is_finite() || p[0] >= p[1])
    {
        return Err(unresolved("Volume lattice collapsed"));
    }
    Ok(out)
}

impl PartitionMaterial<'_> {
    pub fn reference_volume(
        &self,
        resolution: [usize; 3],
        patches_per_axis: usize,
        directions: &[[f64; 3]],
        limits: BooleanFaceSeedLimits,
    ) -> Result<PartitionVolume> {
        if resolution.iter().any(|&n| !(1..=256).contains(&n))
            || resolution.iter().product::<usize>() > 2_000_000
            || !(1..=128).contains(&patches_per_axis)
        {
            return Err(unresolved("Invalid reference volume resolution"));
        }
        let operands = self.cut.operands();
        let mut extent = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
        for solid in operands {
            for face in &solid.model().faces {
                let bounds = control_bounds(&face.surface)?;
                for k in 0..3 {
                    extent[k][0] = extent[k][0].min(bounds[k][0]);
                    extent[k][1] = extent[k][1].max(bounds[k][1]);
                }
            }
        }
        let [x, y, z] =
            std::array::from_fn(|k| stations(extent[k][0], extent[k][1], resolution[k]));
        let axes = [x?, y?, z?];
        let mut unit = [Q::from_integer(1.into()), Q::from_integer(1.into())];
        for axis in &axes {
            let widths: Vec<_> = axis
                .windows(2)
                .map(|p| Q::from_float(p[1]).unwrap() - Q::from_float(p[0]).unwrap())
                .collect();
            unit[0] *= widths.iter().min().unwrap();
            unit[1] *= widths.iter().max().unwrap();
        }
        let [a, b] =
            operands.map(|s| occupancy(s, &axes, resolution, patches_per_axis, directions, limits));
        let mut cells = [[0; 3]; 3];
        for (a, b) in a?.into_iter().zip(b?) {
            cells[a as usize][b as usize] += 1;
        }
        Ok(PartitionVolume { cells, unit })
    }
}

fn occupancy(
    solid: &QualifiedClosedSolid,
    axes: &[Vec<f64>; 3],
    n: [usize; 3],
    patches: usize,
    directions: &[[f64; 3]],
    limits: BooleanFaceSeedLimits,
) -> Result<Vec<u8>> {
    const UNKNOWN: u8 = 2;
    const UNVISITED: u8 = 3;
    let mut cells = vec![UNVISITED; n.iter().product()];
    let strides = [1, n[0], n[0] * n[1]];
    for face in &solid.model().faces {
        let s = &face.surface;
        let global = control_bounds(s)?;
        let [u, v] =
            crate::boolean_robustness::surface_uv_domains(s).map(|[a, b]| stations(a, b, patches));
        let (u, v) = (u?, v?);
        for a in u.windows(2) {
            for b in v.windows(2) {
                let image = nurbs_core::surface_distance::rectangle_bounds(
                    s,
                    [[a[0], a[1]], [b[0], b[1]]],
                )?;
                let [xs, ys, zs] = std::array::from_fn(|k| {
                    let lo = image[k][0].max(global[k][0]);
                    let hi = image[k][1].min(global[k][1]);
                    let first = axes[k][1..].partition_point(|&x| x < lo);
                    let end = axes[k][..n[k]].partition_point(|&x| x <= hi);
                    first..end
                });
                for z in zs {
                    for y in ys.clone() {
                        for x in xs.clone() {
                            cells[x + y * strides[1] + z * strides[2]] = UNKNOWN;
                        }
                    }
                }
            }
        }
    }
    for start in 0..cells.len() {
        if cells[start] != UNVISITED {
            continue;
        }
        let point = std::array::from_fn(|k| {
            let i = start / strides[k] % n[k];
            axes[k][i] * 0.5 + axes[k][i + 1] * 0.5
        });
        let inside = solid
            .classify_point(
                point,
                directions,
                limits.material.parity_cells,
                limits.material.parity_domain_cells,
            )?
            .parity;
        let label = inside.map_or(UNKNOWN, u8::from);
        let mut stack = vec![start];
        cells[start] = label;
        while let Some(i) = stack.pop() {
            for k in 0..3 {
                let p = i / strides[k] % n[k];
                for neighbour in [
                    (p > 0).then(|| i - strides[k]),
                    (p + 1 < n[k]).then(|| i + strides[k]),
                ]
                .into_iter()
                .flatten()
                {
                    if cells[neighbour] == UNVISITED {
                        cells[neighbour] = label;
                        stack.push(neighbour);
                    }
                }
            }
        }
    }
    Ok(cells)
}
