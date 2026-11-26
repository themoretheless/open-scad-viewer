//! Evaluate Boolean operations across interacting material components. Strict void enclosures include inserts inside existing cavities.
use super::*;
use crate::closed_solid::{self as solid, BooleanMaterialOp as Op};

fn independent(a: &crate::Model, b: &crate::Model) -> bool {
    let [[al, ah], [bl, bh]] = [a, b].map(crate::boolean_support::bounds);
    let overlap = [0, 1, 2].map(|k| [al[k].max(bl[k]), ah[k].min(bh[k])]);
    overlap.iter().any(|r| r[0] > r[1])
        || overlap.iter().all(|r| r[0] == r[1])
        || crate::boolean_support::control_hulls_separated([a, b])
        || solid::separated_by_cavity(a, b)
        || solid::separated_by_cavity(b, a)
}

/// On each open knot rectangle the active tensor B-splines are locally
/// linearly independent. The homogeneous plane equation vanishes identically
/// there only if every active control lies in the plane (weights are positive).
fn no_shared_area(surfaces: [&crate::Surface; 2]) -> Result<bool> {
    use nurbs_core::analysis::exact_affine_hull::{classify_surface_affine_hull, SurfaceAffineHull};
    for side in 0..2 {
        let other = surfaces[1-side];
        let SurfaceAffineHull::Plane(anchors) = classify_surface_affine_hull(surfaces[side], 65_536)?.hull
            else { continue; };
        let rows = other.control_points.len();
        let columns = other.control_points[0].len();
        if rows.saturating_mul(columns) > 65_536 { continue; }
        // A summed-area table gives the number of proved off-plane controls
        // in each active support without repeating orientation predicates.
        let stride = columns + 1;
        let mut prefix = vec![0usize; (rows + 1) * stride];
        for (u, row) in other.control_points.iter().enumerate() {
            let mut row_count = 0;
            for (v, point) in row.iter().enumerate() {
                let sign = crate::shared_boundary::orient(
                    &[&anchors[0], &anchors[1], &anchors[2], point], None,
                );
                row_count += usize::from(matches!(sign, Some(cad_predicates::Sign::Positive | cad_predicates::Sign::Negative)));
                prefix[(u + 1) * stride + v + 1] = prefix[u * stride + v + 1] + row_count;
            }
        }
        let all_spans_proven = (other.degree_u..rows)
            .filter(|&u| other.knots_u[u] < other.knots_u[u + 1])
            .all(|u| (other.degree_v..columns)
                .filter(|&v| other.knots_v[v] < other.knots_v[v + 1])
                .all(|v| {
                    let bottom = (u + 1) * stride;
                    let top = (u - other.degree_u) * stride;
                    let right = v + 1;
                    let left = v - other.degree_v;
                    prefix[bottom + right] - prefix[top + right]
                        > prefix[bottom + left] - prefix[top + left]
                }));
        if all_spans_proven { return Ok(true); }
    }
    Ok(nurbs_core::surface_injectivity::distinct_rational_graphs(surfaces[0], surfaces[1]))
}

pub(super) fn boolean(
    operands: [&crate::Model; 2],
    op: Op,
    policies: [solid::AdmissionPolicy; 2],
    directions: &[[f64; 3]],
    limits: ClosedSsBooleanLimits,
    open: solid::BooleanFaceSeedLimits,
    pair_limit: usize,
    tolerance: f64,
) -> Result<(MixedBrep, [f64; 2])> {
    let a = solid::qualify_material_set(operands[0].clone(), policies[0])?;
    let b = solid::qualify_material_set(operands[1].clone(), policies[1])?;
    let left = a.components();
    let right = b.components();
    if left.len() * right.len() > pair_limit {
        return Err(unproved("Material set component pair limit exceeded"));
    }
    // Positive-area contacts between bodies of the same operand may need
    // imprinting after a cut. Only assemble independent results directly.
    for components in [left, right] {
        for (i, first) in components.iter().enumerate() {
            if components[..i]
                .iter()
                .any(|second| !independent(first.model(), second.model()))
            {
                return Err(unproved(
                    "Neighboring material components need joint boundary sewing",
                ));
            }
        }
    }
    let mut pairs = Vec::new();
    let mut joint_union = false;
    let mut joint_xor = false;
    let mut used = [vec![false; left.len()], vec![false; right.len()]];
    for (i, first) in left.iter().enumerate() {
        for (j, second) in right.iter().enumerate() {
            if independent(first.model(), second.model()) {
                continue;
            }
            if used[0][i] || used[1][j] {
                joint_xor |= op == Op::Xor;
                joint_union |= op == Op::Union;
            }
            used[0][i] = true;
            used[1][j] = true;
            pairs.push([i, j]);
        }
    }
    if joint_xor {
        for &[i,j] in &pairs {
            let operands = [&left[i], &right[j]];
            for ids in MixedBrep::contact_candidates(operands, pair_limit)? {
                let surfaces = [0,1].map(|k| &operands[k].model().faces[ids[k]].surface);
                if !no_shared_area(surfaces)? {
                    return Err(unproved("Joint XOR requires classification of a possible shared surface region"));
                }
            }
        }
        // With no two-dimensional shared boundary the regularized directional
        // differences can meet only along curves or points. Their volumes add.
        let mut half = limits;
        half.volume.cells /= 2;
        half.volume.spans /= 2;
        half.volume.absolute_error = (limits.volume.absolute_error / 2.).next_down();
        let forward = boolean(operands, Op::Difference, policies, directions,
            half, open, pair_limit, tolerance)?;
        half.volume.absolute_error = (limits.volume.absolute_error - (forward.1[1]-forward.1[0]).next_up()).next_down();
        let backward = boolean([operands[1], operands[0]], Op::Difference,
            [policies[1],policies[0]], directions, half, open, pair_limit, tolerance)?;
        return patch_shells::combine_boolean_differences(forward, backward, limits.volume);
    }
    let mut retained = Vec::new();
    for (side, components) in [left, right].into_iter().enumerate() {
        if matches!(op, Op::Union | Op::Xor) || (side == 0 && op == Op::Difference) {
            retained.extend(
                components
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| (!used[side][i]).then_some(c)),
            );
        }
    }
    let mut result = (
        MixedBrep::from_active_edge_model(&crate::Model::empty(tolerance)?)?,
        [0.; 2],
    );
    let count = (pairs.len() + retained.len()).max(1);
    let mut local = limits;
    local.volume.cells /= count;
    local.volume.spans /= count;
    // Only final survivors contribute to the difference volume. Each
    // intermediate cut is re-admitted from geometry on the next iteration.
    let contributions = if op == Op::Difference {
        left.len()
    } else if joint_union {
        let active = used.each_ref().map(|side| side.iter().filter(|v| **v).count());
        retained.len() + active[0].min(active[1])
    } else {
        count
    };
    if contributions > 1 {
        local.volume.absolute_error = (local.volume.absolute_error / contributions as f64).next_down();
    }
    if op == Op::Difference {
        // A minus a union of cutters equals successive differences. Feed
        // each actual trimmed result through normal operand admission.
        for (i, component) in left.iter().enumerate() {
            let mut current = component.model().clone();
            let mut cuts = pairs.iter().filter(|pair| pair[0] == i).peekable();
            while let Some(&[_, j]) = cuts.next() {
                let part = MixedBrep::boolean_from_models(
                    [current, right[j].model().clone()], op, policies, directions,
                    local, open, pair_limit, tolerance,
                ).map_err(|error| crate::Error::new(error.code,
                    format!("Difference of component {i} by cutter {j}: {}", error.message)))?;
                if cuts.peek().is_none() || part.0.topology().bodies.is_empty() {
                    result = patch_shells::combine_boolean_differences(result, part, limits.volume)?;
                    break;
                }
                current = part.0.into_rational_model()?;
            }
        }
        pairs.clear();
    }
    if joint_union {
        // Fold each connected component of the interaction graph separately.
        // Every added solid has a candidate contact with the current group.
        let components = [left, right];
        let mut neighbors = [vec![Vec::new(); left.len()], vec![Vec::new(); right.len()]];
        for &[i, j] in &pairs {
            neighbors[0][i].push(j);
            neighbors[1][j].push(i);
        }
        let mut visited = [vec![false; left.len()], vec![false; right.len()]];
        for &[seed, partner] in &pairs {
            if visited[0][seed] { continue; }
            let mut group = MixedBrep::boolean_from_models(
                [left[seed].model().clone(), right[partner].model().clone()], op,
                policies, directions, local, open, pair_limit, tolerance,
            )?;
            visited[0][seed] = true;
            visited[1][partner] = true;
            let mut frontier = std::collections::VecDeque::from([(0, seed), (1, partner)]);
            while let Some((side, member)) = frontier.pop_front() {
                let other = 1 - side;
                for &next in &neighbors[side][member] {
                    if visited[other][next] { continue; }
                    if group.0.topology().bodies.len() != 1 {
                        return Err(unproved("Intermediate union needs multi-shell contact classification"));
                    }
                    group = MixedBrep::boolean_from_models(
                        [group.0.into_rational_model()?, components[other][next].model().clone()],
                        op, [policies[0], policies[other]], directions,
                        local, open, pair_limit, tolerance,
                    )?;
                    visited[other][next] = true;
                    frontier.push_back((other, next));
                }
            }
            result = patch_shells::combine_boolean_differences(result, group, limits.volume)?;
        }
        pairs.clear();
    }
    for [i, j] in pairs {
        let part = MixedBrep::boolean_from_models(
            [left[i].model().clone(), right[j].model().clone()],
            op,
            policies,
            directions,
            local,
            open,
            pair_limit,
            tolerance,
        )?;
        result = patch_shells::combine_boolean_differences(result, part, limits.volume)?;
    }
    for component in retained {
        let report = component.volume_bounds(solid::VolumeLimits {
            axis: local.volume.axis,
            origin: local.volume.origin,
            absolute_error: local.volume.absolute_error,
            cells: local.volume.cells,
            spans: local.volume.spans,
            domain_cells: open.domain_cells,
            algebra: Default::default(),
        })?;
        let bounds = report
            .positive_volume
            .filter(|[lo, hi]| hi - lo <= local.volume.absolute_error)
            .ok_or_else(|| unproved(report.reason))?;
        let part = MixedBrep::from_active_edge_model(component.model())?;
        result = patch_shells::combine_boolean_differences(result, (part, bounds), limits.volume)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_area_guard_distinguishes_coplanar_and_warped_spans() {
        let plane = nurbs_core::patches::bilinear([
            [[0.,0.,0.],[0.,1.,0.]], [[1.,0.,0.],[1.,1.,0.]],
        ]).unwrap();
        let mut warped = plane.clone();
        warped.control_points[1][1][2] = 0.125;
        assert!(!no_shared_area([&plane, &plane]).unwrap());
        assert!(no_shared_area([&warped, &plane]).unwrap());
        assert!(no_shared_area([&plane, &warped]).unwrap());
        assert!(!no_shared_area([&warped, &warped]).unwrap());
        let mut crossing = warped.clone();
        crossing.control_points[0][0][2] = 0.25;
        crossing.control_points[1][1][2] = -0.125;
        assert!(no_shared_area([&warped, &crossing]).unwrap());
        let mut reversed = warped.clone();
        reversed.control_points.reverse();
        reversed.weights.reverse();
        assert!(!no_shared_area([&warped, &reversed]).unwrap());
        let mut quadratic = warped.clone();
        quadratic.degree_v = 2;
        quadratic.knots_v = vec![0., 0., 0., 1., 1., 1.];
        for (i, row) in quadratic.control_points.iter_mut().enumerate() {
            row.insert(1, vec![i as f64, 0.5, i as f64 / 16.]);
        }
        quadratic.weights = vec![vec![1.; 3]; 2];
        // The quadratic here is the degree elevation of the bilinear patch.
        assert!(!no_shared_area([&warped, &quadratic]).unwrap());
        // Multiply homogeneous coordinates by the positive factor 1 + 2v.
        let mut rational = quadratic.clone();
        rational.weights = vec![vec![1., 2., 3.]; 2];
        for (i, row) in rational.control_points.iter_mut().enumerate() {
            row[1][1] = 0.25;
            row[1][2] = i as f64 / 32.;
        }
        assert!(!no_shared_area([&warped, &rational]).unwrap());
        rational.control_points[0][1][2] = 0.125;
        assert!(no_shared_area([&warped, &rational]).unwrap());
        let mut unequal_degree = quadratic.clone();
        unequal_degree.control_points[1][1][2] += 0.25;
        assert!(no_shared_area([&warped, &unequal_degree]).unwrap());
        let mut bowed = quadratic.clone();
        bowed.weights = vec![vec![3.; 3]; 2];
        assert!(!no_shared_area([&quadratic, &bowed]).unwrap());
        bowed.control_points[0][1][2] += 0.125;
        assert!(no_shared_area([&quadratic, &bowed]).unwrap());
        let mut multi = warped.clone();
        multi.knots_u = vec![0., 0., 0.5, 1., 1.];
        multi.control_points.push(vec![vec![2., 0., 0.], vec![2., 1., 0.]]);
        multi.weights.push(vec![1., 2.]);
        multi.validate().unwrap();
        assert!(no_shared_area([&plane, &multi]).unwrap());
        multi.control_points[1][1][2] = 0.;
        multi.control_points[2][1][2] = 0.25;
        assert!(!no_shared_area([&plane, &multi]).unwrap());
    }
}
