use super::{Pair, domain, rooted_pair_incompatible};
use crate::{Model, Result};
use nurbs_core::{
    normal_alignment,
    surface_distance::{enclosure_distance, rectangle_bounds},
};
use std::collections::HashMap;

#[derive(Clone, Copy)]
struct Cell {
    point: [[f64; 2]; 3],
    normal: Option<[[f64; 2]; 3]>,
}

type Region = [[f64; 2]; 2];

fn axis_plane(surface: &crate::Surface) -> Option<(usize, f64)> {
    let origin = &surface.control_points[0][0];
    (0..3)
        .find(|&axis| {
            surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[axis] == origin[axis])
        })
        .map(|axis| (axis, origin[axis]))
}

// When one face lies in a coordinate plane, every chord length is at least
// the other endpoint's axial gap. The endpoint only needs subdivision where
// both the gap and the angle to the plane's exact normal remain possible.
fn plane_gap_proven(
    surface: &crate::Surface,
    axis: usize,
    plane: f64,
    target: f64,
    necessary_sine: f64,
) -> Result<bool> {
    let mut direction = [0.; 3];
    direction[axis] = 1.;
    let mut queue = vec![(domain(surface), 0)];
    for _ in 0..4096 {
        let Some((uv, depth)) = queue.pop() else {
            return Ok(true);
        };
        let bounds = rectangle_bounds(surface, uv)?;
        let [low, high] = bounds[axis];
        if (plane - high).next_down().max((low - plane).next_down()) >= target
            || normal_alignment::inspect(surface, uv, direction, necessary_sine, 64)?.aligned
                == Some(false)
        {
            continue;
        }
        let split_axis = depth % 2;
        let [lo, hi] = uv[split_axis];
        let mid = lo * 0.5 + hi * 0.5;
        if !(lo < mid && mid < hi) {
            return Ok(false);
        }
        for range in [[lo, mid], [mid, hi]] {
            let mut child = uv;
            child[split_axis] = range;
            queue.push((child, depth + 1));
        }
    }
    Ok(queue.is_empty())
}

fn cell(surface: &crate::Surface, uv: Region, reversed: bool) -> Result<Cell> {
    let bounds = rectangle_bounds(surface, uv)?;
    let (mut normal, _) = normal_alignment::normal_bounds(surface, uv, 64)?;
    if reversed {
        normal = normal.map(|n| n.map(|[lo, hi]| [-hi, -lo]));
    }
    Ok(Cell {
        point: [bounds[0], bounds[1], bounds[2]],
        normal,
    })
}

/// A small complete partition tightens the full-support bound. Keeping
/// the entire support avoids assuming anything about algebraic trim cuts.
pub(crate) fn refine_rooted_zero_pairs(
    model: &Model,
    pairs: &mut [Pair],
    max_sine_squared: f64,
) -> Result<usize> {
    let faces: std::collections::BTreeSet<_> = pairs
        .iter()
        .filter(|p| p.lower_bound_mm == Some(0.))
        .flat_map(|p| p.faces)
        .collect();
    let mut prepared: Vec<Vec<Cell>> = (0..model.faces.len()).map(|_| Vec::new()).collect();
    for use_ in &model.shells[0].faces {
        if !faces.contains(&use_.face) {
            continue;
        }
        let surface = &model.faces[use_.face].surface;
        let halves = domain(surface).map(|[lo, hi]| {
            let mid = lo * 0.5 + hi * 0.5;
            [[lo, mid], [mid, hi]]
        });
        if halves.iter().flatten().any(|r| r[0] >= r[1]) {
            continue;
        }
        for u in halves[0] {
            for v in halves[1] {
                prepared[use_.face].push(cell(surface, [u, v], use_.reversed)?);
            }
        }
    }
    let mut improved = 0;
    for pair in pairs.iter_mut().filter(|p| p.lower_bound_mm == Some(0.)) {
        let [a, b] = pair.faces.map(|face| &prepared[face]);
        if a.is_empty() || b.is_empty() {
            continue;
        }
        let mut lower = f64::INFINITY;
        'products: for a in a {
            for b in b {
                if rooted_pair_incompatible(
                    [a.point, b.point],
                    [a.normal, b.normal],
                    max_sine_squared,
                )? {
                    continue;
                }
                lower = lower.min(enclosure_distance(&a.point, &b.point)?.0);
                if lower == 0. {
                    break 'products;
                }
            }
        }
        if lower > 0. {
            pair.lower_bound_mm = lower.is_finite().then_some(lower);
            improved += 1;
        }
    }
    Ok(improved)
}

/// A lower bound is adopted only after every product is separated or ruled
/// out by its endpoint normals. A budget refusal keeps the previous bound.
pub(crate) fn adapt_rooted_pairs(
    model: &Model,
    pairs: &mut [Pair],
    max_sine_squared: f64,
    target_mm: f64,
    max_products_per_pair: usize,
    mut excludes_symbolic_region: impl FnMut(usize, Region) -> Result<bool>,
) -> Result<usize> {
    if target_mm <= 0. || !target_mm.is_finite() {
        return Ok(0);
    }
    let orientations: HashMap<_, _> = model.shells[0]
        .faces
        .iter()
        .map(|f| (f.face, f.reversed))
        .collect();
    let mut cache = HashMap::<(usize, [[u64; 2]; 2]), Cell>::new();
    let mut get = |face: usize, uv: Region| -> Result<Cell> {
        let key = (face, uv.map(|r| r.map(f64::to_bits)));
        match cache.entry(key) {
            std::collections::hash_map::Entry::Occupied(entry) => Ok(*entry.get()),
            std::collections::hash_map::Entry::Vacant(entry) => {
                Ok(*entry.insert(cell(&model.faces[face].surface, uv, orientations[&face])?))
            }
        }
    };
    let extent = |cell: Cell| {
        cell.point
            .into_iter()
            .map(|[lo, hi]| hi - lo)
            .fold(0., f64::max)
    };
    let mut trim_cache = HashMap::new();
    let mut domains = HashMap::new();
    let mut outside_trim = |face, uv: Region| -> Result<bool> {
        use crate::face_domain::FaceDomain;
        use nurbs_core::trim_domain::Location;
        let key = (face, uv.map(|r| r.map(f64::to_bits)));
        if let Some(&outside) = trim_cache.get(&key) {
            return Ok(outside);
        }
        let domain = match domains.entry(face) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => {
                let domain = match FaceDomain::new(model, face, 1e-8) {
                    Ok(domain) => Some(domain),
                    Err(error) if error.code == "BREP_UNSUPPORTED_OPERATION" => None,
                    Err(error) => return Err(error),
                };
                entry.insert(domain)
            }
        };
        let outside = if let Some(domain) = domain {
            domain.classify(uv, 64)?.location == Location::Outside
        } else {
            excludes_symbolic_region(face, uv)?
        };
        trim_cache.insert(key, outside);
        Ok(outside)
    };
    let mut improved = 0;
    for pair in pairs
        .iter_mut()
        .filter(|p| p.lower_bound_mm.is_some_and(|lo| lo < target_mm))
    {
        let [a, b] = pair.faces;
        if let Some(necessary_sine) = super::necessary_normal_sine(max_sine_squared)? {
            let surfaces = [&model.faces[a].surface, &model.faces[b].surface];
            let mut proven = false;
            for (plane, other) in [(surfaces[0], surfaces[1]), (surfaces[1], surfaces[0])] {
                if let Some((axis, position)) = axis_plane(plane) {
                    if plane_gap_proven(other, axis, position, target_mm, necessary_sine)? {
                        proven = true;
                        break;
                    }
                }
            }
            if proven {
                pair.lower_bound_mm = Some(target_mm);
                improved += 1;
                continue;
            }
        }
        let root = pair.faces.map(|face| domain(&model.faces[face].surface));
        let mut queue = vec![(root, [0_usize; 2])];
        for _ in 0..max_products_per_pair {
            let Some((uv, depth)) = queue.pop() else {
                break;
            };
            let [first, second] = [get(a, uv[0])?, get(b, uv[1])?];
            if enclosure_distance(&first.point, &second.point)?.0 >= target_mm
                || rooted_pair_incompatible(
                    [first.point, second.point],
                    [first.normal, second.normal],
                    max_sine_squared,
                )?
                || outside_trim(a, uv[0])?
                || outside_trim(b, uv[1])?
            {
                continue;
            }
            let side = usize::from(extent(second) > extent(first));
            let axis = depth[side] % 2;
            let [lo, hi] = uv[side][axis];
            let mid = lo * 0.5 + hi * 0.5;
            if !(lo < mid && mid < hi) {
                queue.push((uv, depth));
                break;
            }
            let mut depths = depth;
            depths[side] += 1;
            for r in [[lo, mid], [mid, hi]] {
                let mut child = uv;
                child[side][axis] = r;
                queue.push((child, depths));
            }
        }
        if queue.is_empty() {
            pair.lower_bound_mm = Some(target_mm);
            improved += 1;
        }
    }
    Ok(improved)
}
