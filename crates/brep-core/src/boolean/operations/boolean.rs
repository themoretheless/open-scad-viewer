use super::*;

/// A solid representation supported by the standard Boolean operation.
pub trait BooleanOperand: Sized {
    #[doc(hidden)]
    fn apply_boolean(&self, other: &Self, operation: &str) -> Result<Self>;
}

/// Apply a regularized Boolean while preserving the operands' solid type.
pub fn boolean<T: BooleanOperand>(a: &T, b: &T, operation: &str) -> Result<T> {
    a.apply_boolean(b, operation)
}

impl BooleanOperand for Model {
    fn apply_boolean(&self, other: &Self, operation: &str) -> Result<Self> {
        boolean_nurbs(self, other, operation)
    }
}

impl BooleanOperand for crate::ExactModel {
    fn apply_boolean(&self, other: &Self, operation: &str) -> Result<Self> {
        let options = crate::ExactBooleanOptions {
            tolerance_mm: self.tolerance_mm().max(other.tolerance_mm()),
            ..Default::default()
        };
        crate::algebraic_model::boolean_exact(self, other, operation, &options)
    }
}

/// Bounded regularized CSG over retained boundary geometry. Empty results have
/// no placeholder topology. Unsupported curved intersections remain explicit.
fn boolean_nurbs(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    let result = boolean_keeping_coplanar_faces(a, b, operation)?;
    // Approximate coplanar cleanup: merge adjacent faces on one plane and drop
    // their shared edges and collinear vertices. Optional, like the seam pass.
    Ok(
        match super::coincident_faces::merge_coplanar_faces(&result) {
            Ok((model, _)) => model,
            Err(_) => result,
        },
    )
}
/// [`boolean`] without the final coplanar face merge: adjacent coplanar
/// fragments produced by the Boolean are kept as separate faces.
pub(crate) fn boolean_keeping_coplanar_faces(
    a: &Model,
    b: &Model,
    operation: &str,
) -> Result<Model> {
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
    let has_curved_geometry = a
        .edges
        .iter()
        .chain(&b.edges)
        .any(|edge| edge.curve.degree > 1)
        || a.faces
            .iter()
            .chain(&b.faces)
            .any(|face| face.surface.degree_u > 1 || face.surface.degree_v > 1);
    // Curved operands are fail-closed: a rejected analytic certificate must
    // never fall through to prism recognition, polygonal CSG, or Manifold.
    if has_curved_geometry {
        return match curved_boolean_exact(a, b, operation) {
            Ok(model) => Ok(model),
            Err(error) if proof_refusal(error.code) => {
                if operation == "difference"
                    && let Some(model) = crate::ss_face_membership::try_closed_difference(a, b)
                {
                    return Ok(model);
                }
                let mut work = cad_predicates::MAX_WORK;
                let first = reduce_refined_carriers(a, &mut work)?;
                let second = reduce_refined_carriers(b, &mut work)?;
                if first.is_some() || second.is_some() {
                    match curved_boolean_exact(
                        first.as_ref().unwrap_or(a),
                        second.as_ref().unwrap_or(b),
                        operation,
                    ) {
                        Ok(mut model) => {
                            model.refresh_change_set(&[a, b]);
                            model.validate()?;
                            return Ok(model);
                        }
                        Err(e) if proof_refusal(e.code) => {}
                        Err(e) => return Err(e),
                    }
                }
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
                if let Some(model) =
                    crate::minkowski3d::curved::try_retained_nurbs_boolean(a, b, operation)?
                {
                    return Ok(model);
                }
                if let Some(model) =
                    crate::boolean::separated_prisms::try_separated_prism_boolean(a, b, operation)
                        .or_else(|e| {
                        if proof_refusal(e.code) {
                            Ok(None)
                        } else {
                            Err(e)
                        }
                    })?
                {
                    return Ok(model);
                }
                Err(Error::new(
                    "BREP_NURBS_BOOLEAN_UNPROVED",
                    format!(
                        "Complete NURBS intersection coverage and retained-material classification are unproved: {}",
                        error.message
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
    let tolerance = a.tolerance_mm.max(b.tolerance_mm);
    let mut result = if operation == "xor" {
        // Keep lower-dimensional contacts between distinct material components
        // from welding their boundary edges into one non-manifold edge.
        let mut model = Model::empty(tolerance)?;
        let mut face_count = 0;
        for component in super::orthogonal_boundary::face_connected_components(occupied) {
            let polygons = super::orthogonal_boundary::polygons(&coordinates, &component)?;
            face_count += polygons.len();
            super::planar_model::check_result_face_count(face_count)?;
            crate::body_edit::append(&mut model, &model_from_polygons(polygons, tolerance)?);
        }
        model
    } else {
        model_from_polygons(
            super::orthogonal_boundary::polygons(&coordinates, &occupied)?,
            tolerance,
        )?
    };
    result.inherit_topology_ids(&[a, b]);
    result.validate()?;
    Ok(result)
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
/// Removing a redundant tensor knot proves both homogeneous row laws on the
/// original UV domain. Trims and their orientation therefore stay valid.
fn reduce_refined_carriers(source: &Model, work: &mut u64) -> Result<Option<Model>> {
    use nurbs_core::{editing::exact_surface_knot_removal, surface::Axis};
    let mut reduced: Option<Model> = None;
    for (index, face) in source.faces.iter().enumerate() {
        for axis in [Axis::U, Axis::V] {
            if *work == 0 {
                return Ok(reduced);
            }
            let s = reduced
                .as_ref()
                .map_or(&face.surface, |m| &m.faces[index].surface);
            let (knots, degree, periodic) = match axis {
                Axis::U => (&s.knots_u, s.degree_u, s.periodic_u),
                Axis::V => (&s.knots_v, s.degree_v, s.periodic_v),
            };
            let last = knots.len() - degree - 1;
            if periodic
                || last <= degree + 1
                || knots[0] != knots[degree]
                || knots[last] != knots[knots.len() - 1]
            {
                continue;
            }
            let step = exact_surface_knot_removal::simplify(s, axis, *work)?;
            *work -= step.work_used;
            if step.removed > 0 {
                let mut surface = step.surface;
                // Tensor insertion may choose a different common weight gauge.
                // Division by a normal power of two is exact for normal results.
                let gauge = surface.weights[0][0];
                if gauge.is_normal() && gauge.to_bits().trailing_zeros() >= 52
                    && surface.weights.iter().flatten().all(|w| (w / gauge).is_normal()) {
                    for weight in surface.weights.iter_mut().flatten() {
                        *weight /= gauge;
                    }
                }
                reduced.get_or_insert_with(|| source.clone()).faces[index].surface = surface;
            }
        }
    }
    Ok(reduced)
}

fn curved_boolean_exact(a: &Model, b: &Model, operation: &str) -> Result<Model> {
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
