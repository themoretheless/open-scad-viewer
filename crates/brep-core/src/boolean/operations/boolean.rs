use super::*;

/// Discover and assemble a Boolean whose exact edges require implicit
/// surface-intersection carriers. The result retains the original SS
/// censuses and a certified volume interval alongside the mixed BRep.
pub fn closed_ss_boolean(
    operands: [Model; 2],
    operation: crate::closed_solid::BooleanMaterialOp,
    policy: crate::closed_solid::AdmissionPolicy,
    directions: &[[f64; 3]],
    tolerance_mm: f64,
    limits: crate::mixed_root_model::ClosedSsBooleanLimits,
    network: bool,
) -> Result<(
    Vec<std::sync::Arc<crate::mixed_root_model::QualifiedInteriorSsCensus>>,
    crate::mixed_root_model::MixedBrep,
    [f64; 2],
)> {
    use crate::mixed_root_model::QualifiedInteriorSsCensus;
    let admit = |model| {
        crate::closed_solid::qualify(model, policy)?.into_solid().ok_or_else(|| {
            Error::new("BREP_CLOSED_SOLID_UNPROVED", "Closed SS Boolean operand is not a qualified solid")
        })
    };
    let [a, b] = operands;
    let a = admit(a)?;
    let b = admit(b)?;
    if network {
        QualifiedInteriorSsCensus::assemble_closed_ss_network_boolean_between(
            [&a, &b], operation, directions, tolerance_mm, limits,
        )
    } else {
        let (census, body, volume) = QualifiedInteriorSsCensus::assemble_closed_ss_boolean_between(
            [&a, &b], operation, directions, tolerance_mm, limits,
        )?;
        Ok((vec![census], body, volume))
    }
}

/// Bounded regularized CSG over retained boundary geometry. Empty results have
/// no placeholder topology. Unsupported curved intersections remain explicit.
pub fn boolean(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    let result = boolean_keeping_coplanar_faces(a, b, operation)?;
    // Approximate coplanar cleanup: merge adjacent faces on one plane and drop
    // their shared edges and collinear vertices. Optional, like the seam pass.
    Ok(match super::coincident_faces::merge_coplanar_faces(&result) {
        Ok((model, _)) => model,
        Err(_) => result,
    })
}
/// [`boolean`] without the final coplanar face merge: adjacent coplanar
/// fragments produced by the Boolean are kept as separate faces.
pub(crate) fn boolean_keeping_coplanar_faces(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    for operand in [a, b] {
        if crate::boolean_robustness::classify_boolean_operand(operand)?
            == crate::boolean_robustness::BooleanOperandKind::Sheet
        {
            return Err(Error::new(
                "BREP_SHEET_BOOLEAN_REQUIRES_SEMANTICS",
                "Open sheet operands require boolean_with_sheet_semantics; solid CSG is not implied",
            ));
        }
    }
    let result = boolean_impl(a, b, operation, true)?;
    // Reuse the source-exact merge proof as a post-pass. It also compacts all
    // edges/vertices orphaned by canceled seams. A merely unavailable optional
    // simplification leaves the already-certified Boolean result unchanged.
    let result = match super::seam_boolean::normalize(&result, 0) {
        Ok((model, _)) => model,
        Err(error) if super::seam_boolean::refusal(error.code) => result,
        Err(error) => return Err(error),
    };
    cad_predicates::declare_brep_tolerance_contract(
        cad_predicates::OperationBoundary::Boolean,
        &[a.tolerance_mm, b.tolerance_mm],
        result.tolerance_mm,
    )
    .map_err(|error| {
        Error::new(
            "BREP_TOLERANCE_CONTRACT_REFUSED",
            format!("Boolean input/output tolerance hand-off failed: {error}"),
        )
    })?;
    Ok(result)
}
pub(super) fn boolean_impl(
    a: &Model,
    b: &Model,
    operation: &str,
    retry_seams: bool,
) -> Result<Model> {
    a.validate()?;
    b.validate()?;
    if !matches!(operation, "union" | "difference" | "intersection" | "xor") {
        return Err(Error::new(
            "BREP_INVALID_OPERATION",
            "Boolean operation must be union, difference, intersection, or xor",
        ));
    }
    if let Some(result) = crate::boolean_support::simplify(a, b, operation)? {
        return Ok(result);
    }
    let groups = crate::boolean_support::independent_boolean_groups(a, b)?;
    if !groups.is_empty() {
        let separate = (|| {
            let mut result = Model::empty(a.tolerance_mm.max(b.tolerance_mm))?;
            for [left, right] in groups {
                let part = boolean_impl(&left, &right, operation, retry_seams)?;
                if !part.is_empty() {
                    result = crate::boolean_support::concatenate_bodies(&result, &part)?;
                }
            }
            result.inherit_topology_ids(&[a, b]);
            result.validate()?;
            Ok::<_, Error>(result)
        })();
        match separate {
            Ok(result) => return Ok(result),
            Err(error) if proof_refusal(error.code) => {}
            Err(error) => return Err(error),
        }
    }
    let has_curved_geometry = [a, b].into_iter().any(needs_surface_boolean);
    // Curved operands are fail-closed: a rejected analytic certificate must
    // never fall through to prism recognition, polygonal CSG, or Manifold.
    if has_curved_geometry {
        return match curved_boolean_exact(a, b, operation) {
            Ok(model) => Ok(model),
            Err(error) if proof_refusal(error.code) => {
                if retry_seams {
                    if let Some(model) =
                        super::seam_boolean::try_seam_normalized_boolean(a, b, operation)?
                    {
                        return Ok(model);
                    }
                }
                if let Some(model) =
                    crate::minkowski3d::curved::try_graph_box_boolean(a, b, operation)?
                {
                    return Ok(model);
                }
                if operation == "intersection" {
                    if let Some(model) =
                        crate::minkowski3d::curved::try_graph_box_boolean(b, a, operation)?
                    {
                        return Ok(model);
                    }
                }
                if let Some(model) =
                    crate::minkowski3d::curved::try_nonintersecting_nurbs_boolean(a, b, operation)?
                {
                    return Ok(model);
                }
                if let Some(model) =
                    crate::minkowski3d::curved::try_nurbs_boundary_only_boolean(a, b, operation)?
                {
                    return Ok(model);
                }
                if let Some(model) =
                    crate::minkowski3d::curved::try_graph_order_boolean(a, b, operation)?
                {
                    return Ok(model);
                }
                let retained_refusal = match
                    crate::minkowski3d::curved::author_retained_nurbs_boolean(
                        a, b, operation, Default::default(),
                    )
                {
                    Ok(result) => return Ok(result.into_model()),
                    Err(refusal)
                        if refusal.code == "MINKOWSKI_3D_REFUSED"
                            || refusal.code.ends_with("_UNPROVEN")
                            || refusal.code.ends_with("_REFUSED") =>
                    {
                        refusal
                    }
                    Err(failure) => return Err(failure),
                };
                if let Some(model) =
                    crate::boolean::separated_prisms::try_separated_prism_boolean(a, b, operation)
                        .or_else(|e| if proof_refusal(e.code) { Ok(None) } else { Err(e) })?
                {
                    return Ok(model);
                }
                let mixed_refusal = if [a, b].iter().flat_map(|model| &model.faces).all(|face| {
                    let surface = &face.surface;
                    surface.degree_u == 1 && surface.degree_v == 1
                        && !surface.periodic_u && !surface.periodic_v
                }) {
                    use crate::closed_solid::BooleanMaterialOp;
                    let op = match operation {
                        "union" => BooleanMaterialOp::Union,
                        "intersection" => BooleanMaterialOp::Intersection,
                        "difference" => BooleanMaterialOp::Difference,
                        "xor" => BooleanMaterialOp::Xor,
                        _ => unreachable!(),
                    };
                    match crate::minkowski3d::curved::author_mixed_boolean_model(
                        [a, b], Default::default(), op,
                    ) {
                        Ok(model) => return Ok(model),
                        Err(refusal) if proof_refusal(refusal.code) => format!("; mixed path: {}", refusal.message),
                        Err(failure) => return Err(failure),
                    }
                } else {
                    String::new()
                };
                Err(Error::new(
                    "BREP_NURBS_BOOLEAN_UNPROVED",
                    format!(
                        "Complete NURBS intersection coverage and retained-material classification are unproved: {}; analytic path: {}{}",
                        retained_refusal.message, error.message, mixed_refusal
                    ),
                ))
            }
            Err(error) => Err(error),
        };
    }
    // Convex planar CSG is built directly from clipped boundary polygons,
    // independent of face orientation in world axes.
    if operation != "xor"
        && a.bodies.len() == 1
        && b.bodies.len() == 1
        && a.bodies[0].inner_shells.is_empty()
        && b.bodies[0].inner_shells.is_empty()
        && (orthogonal(a).is_err() || orthogonal(b).is_err())
        && convex_planes(a).is_ok()
        && convex_planes(b).is_ok()
    {
        return convex_boolean(a, b, operation).map_err(|e| {
            if e.code == OPERATION_FAILED {
                unsupported("Boolean result is empty or dimensionally collapsed")
            } else {
                e
            }
        });
    }
    if orthogonal(a).is_err() || orthogonal(b).is_err() {
        return planar_boolean(a, b, operation);
    }
    orthogonal(a)?;
    orthogonal(b)?;
    let mut coordinates: [Vec<f64>; 3] = std::array::from_fn(|_| vec![]);
    for vertex in a.vertices.iter().chain(&b.vertices) {
        for axis in 0..3 {
            coordinates[axis].push(vertex.point[axis]);
        }
    }
    for values in &mut coordinates {
        values.sort_by(f64::total_cmp);
        values.dedup_by(|x, y| (*x - *y).abs() <= a.tolerance_mm.max(b.tolerance_mm) * 4.);
        if values.len() > 32 {
            return Err(Error::new(
                "BREP_RESOURCE_LIMIT",
                "Boolean coordinate grid exceeds 31 cells per axis",
            ));
        }
    }
    let shape = [
        coordinates[0].len() - 1,
        coordinates[1].len() - 1,
        coordinates[2].len() - 1,
    ];
    let mut occupied = BTreeSet::<[usize; 3]>::new();
    for x in 0..shape[0] {
        for y in 0..shape[1] {
            for z in 0..shape[2] {
                let p = [
                    (coordinates[0][x] + coordinates[0][x + 1]) / 2.,
                    (coordinates[1][y] + coordinates[1][y + 1]) / 2.,
                    (coordinates[2][z] + coordinates[2][z + 1]) / 2.,
                ];
                let inside_a = contains(a, p)?;
                let inside_b = contains(b, p)?;
                let keep = match operation {
                    "union" => inside_a || inside_b,
                    "difference" => inside_a && !inside_b,
                    "xor" => inside_a != inside_b,
                    _ => inside_a && inside_b,
                };
                if keep {
                    occupied.insert([x, y, z]);
                }
            }
        }
    }
    if occupied.is_empty() {
        return Model::empty(a.tolerance_mm.max(b.tolerance_mm));
    }
    let polygons = super::orthogonal_boundary::polygons(&coordinates, &occupied)?;
    let mut result = model_from_polygons(polygons, a.tolerance_mm.max(b.tolerance_mm))?;
    result.inherit_topology_ids(&[a, b]);
    result.validate()?;
    Ok(result)
}

/// Degree alone cannot distinguish a straight edge from a polyline, or a
/// planar tensor face from a folded degree-one knot grid.
fn needs_surface_boolean(model: &Model) -> bool {
    use cad_predicates::Sign;
    let orient = crate::shared_boundary::orient;
    let collinear = |points: &[&[f64]]| {
        [[0, 1], [0, 2], [1, 2]].into_iter()
            .all(|axes| orient(points, Some(axes)) == Some(Sign::Zero))
    };
    if model.edges.iter().any(|edge| {
        let curve = &edge.curve;
        if curve.degree > 1 {
            return true;
        }
        if curve.control_points.len() <= 2 {
            return false;
        }
        let first = &curve.control_points[0];
        let last = curve.control_points.last().unwrap();
        let Some(axis) = (0..3).find(|&axis| first[axis] != last[axis]) else {
            return curve.control_points.iter().any(|point| point != first);
        };
        let increasing = first[axis] < last[axis];
        curve.control_points.iter().any(|point| !collinear(&[first, last, point]))
            || curve.control_points.windows(2).any(|pair| {
                if increasing { pair[0][axis] > pair[1][axis] }
                else { pair[0][axis] < pair[1][axis] }
            })
    }) {
        return true;
    }
    model.faces.iter().any(|face| {
        let s = &face.surface;
        if s.degree_u > 1 || s.degree_v > 1 {
            return true;
        }
        if s.control_points.len() == 2 && s.control_points[0].len() == 2 {
            return false;
        }
        let poles = || s.control_points.iter().flatten();
        let first = &s.control_points[0][0];
        let Some(second) = poles().find(|point| *point != first) else {
            return false;
        };
        let Some(third) = poles().find(|point| !collinear(&[first, second, point])) else {
            return false;
        };
        poles().any(|point| orient(&[first, second, third, point], None) != Some(Sign::Zero))
    })
}

#[cfg(test)]
mod routing_tests {
    use super::*;

    #[test]
    fn degree_one_multispan_dispatch_checks_original_poles() {
        use nurbs_core::{surface::Axis, surface_edit::insert};
        let mut operand = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        operand.edges[0].curve = operand.edges[0].curve.insert(0.5, 1).unwrap();
        operand.faces[0].surface = insert(&operand.faces[0].surface, Axis::U, 0.5, 1).unwrap();
        assert!(!needs_surface_boolean(&operand));
        operand.rebuild_topology_ids();
        let cutter = crate::cuboid([0.5; 3], [1.5; 3]).unwrap();
        let intersection = boolean(&operand, &cutter, "intersection").unwrap();
        assert_eq!(intersection.bodies.len(), 1);
        assert!(crate::analysis::mass_properties(&intersection, 1e-6, 10_000)
            .is_ok_and(|mass| (mass.signed_volume_mm3 - 0.125).abs() < 1e-6));

        let edge = &mut operand.edges[0].curve;
        let axis = (0..3).find(|&i| edge.control_points[0][i] != edge.control_points[2][i]).unwrap();
        let midpoint = edge.control_points[1][axis];
        edge.control_points[1][axis] = 2. * edge.control_points[2][axis] - edge.control_points[0][axis];
        assert!(needs_surface_boolean(&operand));
        operand.edges[0].curve.control_points[1][axis] = midpoint;
        operand.edges[0].curve.control_points[1][2] += 0.125;
        assert!(needs_surface_boolean(&operand));
        operand.edges[0].curve.control_points[1][2] -= 0.125;
        operand.faces[0].surface.control_points[1][0][2] += 0.125;
        assert!(needs_surface_boolean(&operand));
    }
}

// Unsupported sufficient proofs can be followed by another complete proof.
// Invalid data and resource-limit codes keep their original failure semantics.
pub(super) fn proof_refusal(code: &str) -> bool {
    code == "BREP_UNSUPPORTED_OPERATION"
        || code == "BREP_UNSUPPORTED_PLANAR_TRIM"
        || code.ends_with("_REFUSED")
        || code.ends_with("_UNPROVED")
        || code.ends_with("_UNRESOLVED")
}
fn curved_boolean_exact(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    if matches!(operation, "intersection" | "union" | "difference" | "xor") && let Some(model) = super::ruled_intersection::boolean(a,b,operation)? {
        return Ok(model);
    }
    if operation == "intersection" {
        for (finite, other) in [(a,b), (b,a)] {
            if let Some(model) = super::ruled_cap::intersect(finite, other)? { return Ok(model); }
        }
    }
    if let Some(model) = crate::minkowski3d::curved::try_common_quadratic_boolean(a, b, operation)?
    {
        return Ok(model);
    }
    if crate::nurbs_ss_g6::is_general_nurbs_boolean_candidate(a, b) {
        return crate::nurbs_ss_g6::author_general_nurbs_boolean(a, b, operation)
            .map(|(model, _certificate)| model);
    }
    if crate::nurbs_ss_g6::is_nurbs_boolean_v5_candidate(a, b) {
        return crate::nurbs_ss_g6::nurbs_boolean_rational_graph_patch_v5(a, b, operation)
            .map(|(model, _certificate)| model);
    }
    if crate::nurbs_ss_g6::is_nurbs_boolean_v3_candidate(a, b) {
        if crate::nurbs_ss_g6::canonical_graph_is_first(a)
            && let Ok((model, _certificate)) =
                crate::nurbs_ss_g6::nurbs_boolean_graph_containment_v4(a, b, operation)
        {
            return Ok(model);
        }
        if let Ok((model, _certificate)) =
            crate::nurbs_ss_g6::nurbs_boolean_graph_patch_unequal_v4(a, b, operation)
        {
            return Ok(model);
        }
        return crate::nurbs_ss_g6::nurbs_boolean_graph_patch_v3(a, b, operation)
            .map(|(model, _certificate)| model);
    }
    if crate::nurbs_ss_g6::is_nurbs_boolean_candidate(a, b) {
        return crate::nurbs_ss_g6::nurbs_boolean_imprint_solids(a, b, operation)
            .map(|(model, _certificate)| model);
    }
    match crate::profile_imprint::boolean(a, b, operation) {
        Ok(Some(result)) => {
            crate::solid_audit::audit_solid(&result)?;
            return Ok(result);
        }
        Ok(None) => {}
        // A profile family that cannot read an operand (free-form
        // trims, fitted flanks) is not a verdict on the pair: the
        // analytic matrix still gets to prove the pair.
        Err(e) if e.code == "BREP_UNSUPPORTED_PLANAR_TRIM" => {}
        Err(e) => return Err(e),
    }
    match crate::analytic_boolean::analytic_boolean(a, b, operation) {
        Ok((result, cert)) => {
            if !cert.permits_topology_change() || !cert.no_prism_authorship {
                return Err(Error::new(
                    "BREP_ANALYTIC_BOOLEAN_REFUSED",
                    "Curved Boolean certificate does not permit topology change",
                ));
            }
            return Ok(result);
        }
        Err(error) => Err(error),
    }
}
