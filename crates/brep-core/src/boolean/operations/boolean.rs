use super::*;

fn validate_boolean_tolerance(
    a: &Model,
    b: &Model,
    result: &Model,
) -> std::result::Result<(), cad_predicates::InputError> {
    cad_predicates::declare_brep_tolerance_contract(
        cad_predicates::OperationBoundary::Boolean,
        &[a.tolerance_mm, b.tolerance_mm],
        result.tolerance_mm,
    )
    .map(|_| ())
}

/// Bounded regularized CSG over retained boundary geometry. Empty results have
/// no placeholder topology. Unsupported curved intersections remain explicit.
pub fn boolean(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    let result = boolean_keeping_coplanar_faces(a, b, operation)?;
    Ok(tidy(result, [a, b]))
}

/// [`boolean`] that follows whole faces only. Between flat faces this is much faster than
/// cutting them into convex pieces, and the proofs for free surfaces, which may take
/// minutes where one solid almost touches the other, are left out.
pub(crate) fn boolean_by_faces(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    Ok(tidy(general_boolean(a, b, operation)?, [a, b]))
}

/// Joins the faces that go on in each other.
fn tidy(result: Model, [a, b]: [&Model; 2]) -> Model {
    // Approximate coplanar cleanup: merge adjacent faces on one plane and drop
    // their shared edges and collinear vertices. Optional, like the seam pass.
    let result = match super::coincident_faces::merge_coplanar_faces(&result) {
        Ok((model, _)) => model,
        // The same for planes between curved edges.
        Err(_) => (crate::boolean::plane_seams::joined(&result, [a, b]))
            .ok()
            .flatten()
            .unwrap_or(result),
    };
    // Faces of one cylinder or cone go on in the same way.
    let result = (crate::boolean::round_seams::joined(&result, [a, b]))
        .ok()
        .flatten()
        .filter(|joined| layered(joined) || !layered(&result))
        .unwrap_or(result);
    result.with_sources(&[a, b])
}

/// Whether a solid is a stack of extruded layers along some axis, which the exact
/// constructions take. A face joined around a step would hide that.
fn layered(model: &Model) -> bool {
    model.faces.len() <= 128
        && matches!(crate::prism_frame::localize(model, model), Ok(Some(_)))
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
    // Pieces of planes, quadrics and tori are joined by their figures, without that proof:
    // it takes minutes between fitted curves.
    let result = if figures(&result) {
        result
    } else {
        match super::seam_boolean::normalize(&result, 0) {
            Ok((model, _)) => model,
            Err(error) if super::seam_boolean::refusal(error.code) => result,
            Err(error) => return Err(error),
        }
    };
    validate_boolean_tolerance(a, b, &result).map_err(|error| {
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
    if let Some(result) = crate::boolean::box_torus::boolean(a, b, operation)? {
        return Ok(result);
    }
    if operation != "xor"
        && (crate::boolean::torus_clearance::polyhedron_clears_torus(a, b)?
            || crate::boolean::torus_clearance::polyhedron_clears_torus(b, a)?)
    {
        return crate::imprint_pipeline::regularized_empty_algebra(
            a,
            b,
            operation,
            crate::imprint_pipeline::SpatialRelation::Disjoint,
        );
    }
    // Bilinear caps can exchange order too, even with straight edges.
    if let Some(result) = crate::ruled::try_ruled(a, b, operation) {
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
        if crate::intersection::pairs::separated_radially(a, b)? {
            return crate::imprint_pipeline::regularized_empty_algebra(
                a, b, operation, crate::imprint_pipeline::SpatialRelation::Disjoint,
            );
        }
        if a.bodies.len() > 1 || b.bodies.len() > 1 {
            match super::components::combine(a, b, operation, retry_seams) {
                Ok(Some(result)) => return Ok(result),
                Ok(None) => {}
                // One of the pairs is beyond the exact ways: whole faces go then.
                Err(error) if retry_seams && passes(error.code) => {
                    return general_boolean(a, b, operation).map_err(|_| error);
                }
                Err(error) => return Err(error),
            }
        }
        return curved_boolean_with_proofs(a, b, operation, retry_seams);
    }
    flat_boolean(a, b, operation).or_else(|error| {
        // Solids that touch along an edge are separate bodies there; polygons cannot tell
        // which of the four faces belong together.
        let pinched = error.message.contains("on-manifold edge");
        // Straight edges may bound a twisted wall.
        let twisted = error.message.contains("requires planar faces");
        if retry_seams && (pinched || twisted || error.code == "BREP_RESOURCE_LIMIT") {
            general_boolean(a, b, operation).map_err(|_| error)
        } else {
            Err(error)
        }
    })
}

/// The Boolean of solids with flat faces and straight edges.
fn flat_boolean(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    super::thin::boolean(a, b, operation, flat_boolean_as_given)
}

fn flat_boolean_as_given(a: &Model, b: &Model, operation: &str) -> Result<Model> {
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

// Unsupported sufficient proofs can be followed by another complete proof.
// Invalid data and resource-limit codes keep their original failure semantics.
pub(super) fn proof_refusal(code: &str) -> bool {
    code == "BREP_UNSUPPORTED_OPERATION"
        || code == "BREP_UNSUPPORTED_PLANAR_TRIM"
        || code == "BREP_AMBIGUOUS_PLANAR_TRIM"
        || code.ends_with("_REFUSED")
        || code.ends_with("_UNPROVED")
        || code.ends_with("_UNRESOLVED")
}

/// Whether every face lies on a plane, sphere, cylinder, cone or torus.
fn figures(model: &Model) -> bool {
    use nurbs_core::analysis::analytic_recognition::recognize_analytic_surface;
    model.faces.iter().all(|face| {
        let net = &face.surface.control_points;
        net.len() * net[0].len() <= 256
            && matches!(
                recognize_analytic_surface(&face.surface, model.tolerance_mm),
                Ok(Some(_))
            )
    })
}

/// Refusals of one construction that say nothing about the pair: besides missing proofs
/// too many cells, or a result with two entities that are the same to look at.
fn passes(code: &str) -> bool {
    proof_refusal(code) || matches!(code, "BREP_RESOURCE_LIMIT" | "BREP_INVALID_TOPOLOGY")
}

fn curved_boolean_with_proofs(
    a: &Model,
    b: &Model,
    operation: &str,
    retry_seams: bool,
) -> Result<Model> {
    // A flat graph roof can also look like an extruded planar profile.
    // Prove the two complete columns first to retain their original clocks,
    // gauge, floor and tolerance instead of rebuilding a default-tolerance prism.
    if let Some(result) = crate::graph_columns::try_columns(a, b, operation) {
        return Ok(result);
    }
    match curved_boolean_exact(a, b, operation) {
        Ok(model) => Ok(model),
        Err(error) if proof_refusal(error.code) => {
            if operation == "difference"
                && let Ok(Some(result)) = crate::ss_face_membership::two_loop_difference(a, b)
            {
                return Ok(result);
            }
            use crate::body_analysis::through_wall_cylinder::{Region, try_boolean, try_xor};
            let cylindrical =
                match operation {
                    "difference" => try_boolean(a, b, Region::Outside)
                        .or_else(|| try_boolean(b, a, Region::Bore)),
                    "xor" => try_xor(a, b).or_else(|| try_xor(b, a)),
                    "union" => try_boolean(a, b, Region::Filled)
                        .or_else(|| try_boolean(b, a, Region::Filled)),
                    "intersection" => try_boolean(a, b, Region::Inside)
                        .or_else(|| try_boolean(b, a, Region::Inside)),
                    _ => None,
                };
            if let Some(result) = cylindrical {
                return Ok(result);
            }
            if retry_seams
                && let Some(model) =
                    super::seam_boolean::try_seam_normalized_boolean(a, b, operation)?
            {
                return Ok(model);
            }
            // Whole solids need no other proof, and the next ones may take minutes. The
            // attempt with other seams leaves all this to the pair as it is.
            use crate::boolean::trimmed_boolean::{Boundaries, boundaries};
            let known = if retry_seams {
                boundaries(a, b, operation)
            } else {
                Ok(None)
            };
            let meet = match known {
                Ok(Some(Boundaries::Apart(whole))) => return Ok(*whole),
                Ok(Some(Boundaries::Meet)) => true,
                Err(e) if nurbs_core::numerics::progress::is_cancelled(&e) => return Err(e),
                Ok(None) | Err(_) => false,
            };
            // Between planes, quadrics and tori whole faces are the shorter way; the proofs
            // for free surfaces may take minutes there.
            let mut general = (retry_seams && figures(a) && figures(b))
                .then(|| general_boolean(a, b, operation));
            if let Some(Ok(_)) = general
                && let Some(done) = general.take()
            {
                return done;
            }
            if let Some(model) = crate::minkowski3d::curved::try_graph_box_boolean(a, b, operation)?
            {
                return Ok(model);
            }
            if operation == "intersection"
                && let Some(model) =
                    crate::minkowski3d::curved::try_graph_box_boolean(b, a, operation)?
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
            if retry_seams && general.is_none() {
                general = Some(general_boolean(a, b, operation));
            }
            let fallback = match general {
                Some(Ok(model)) => return Ok(model),
                Some(Err(e)) => format!("; tolerant fallback: {}", e.message),
                None => String::new(),
            };
            // This proof takes much longer than following the edges, and it is of no use
            // for boundaries with a point in common.
            if retry_seams
                && !meet
                && let Some(model) =
                    crate::minkowski3d::curved::try_nonintersecting_nurbs_boolean(a, b, operation)?
            {
                return Ok(model);
            }
            Err(Error::new(
                "BREP_NURBS_BOOLEAN_UNPROVED",
                format!(
                    "Complete NURBS intersection coverage and retained-material classification are unproved: {}{fallback}",
                    error.message
                ),
            ))
        }
        // Whole faces go where there are too many cells of one construction, or where
        // its result has two entities that are the same to look at.
        Err(error) if retry_seams && passes(error.code) => {
            general_boolean(a, b, operation).map_err(|_| error)
        }
        Err(error) => Err(error),
    }
}

fn retained_boolean(
    a: &Model,
    b: &Model,
    operation: &str,
    analytic_error: Error,
) -> Result<Model> {
    // Hard errors stay terminal.
    if !matches!(
        analytic_error.code,
        "BREP_UNSUPPORTED_OPERATION"
            | "BREP_ANALYTIC_BOOLEAN_REFUSED"
            | "BREP_SOLID_AUDIT_REFUSED"
    ) {
        return Err(analytic_error);
    }
    // Reuse the certified pair network. This path is identical for library
    // and bridge consumers.
    if let Ok(Some(result)) = crate::intersection::pairs::retained::try_boolean(a, b, operation)
        && validate_boolean_tolerance(a, b, &result).is_ok()
    {
        return Ok(result);
    }
    Err(analytic_error)
}

/// The last way, when no exact construction knows the pair: new edges are
/// followed on the surfaces themselves, within the tolerance hand-off.
fn general_boolean(a: &Model, b: &Model, operation: &str) -> Result<Model> {
    // Whole faces are taken as if bodies of one solid shared no room.
    crate::solid_audit::audit_bodies_apart(a)?;
    crate::solid_audit::audit_bodies_apart(b)?;
    let limit = cad_predicates::BREP_RESULT_TOLERANCE_ALLOWANCE * a.tolerance_mm.max(b.tolerance_mm);
    let limit = limit.min(crate::tolerant_boolean::CEILING);
    let whole = |a: &Model, b: &Model, operation: &str| {
        crate::boolean::trimmed_boolean::boolean(a, b, operation, limit).map_err(|e| {
            if !e.message.contains("exhausted its iteration budget") {
                return e;
            }
            let told = "The solids meet in too many places, or touch along a line; move or resize one of them slightly";
            Error::new(e.code, told)
        })
    };
    // Bodies of one solid may touch each other where they meet the other solid.
    let part = |a: &Model, b: &Model, operation: &str| {
        whole(a, b, operation).or_else(|e| {
            let apart = super::components::one_by_one(a, b, operation, &whole);
            apart.ok().flatten().ok_or(e)
        })
    };
    let result = if operation == "xor" {
        // Two bodies side by side: their common edges stay apart.
        let sides = [part(a, b, "difference")?, part(b, a, "difference")?];
        if let Some(empty) = sides.iter().position(|m| m.bodies.is_empty()) {
            sides[1 - empty].clone()
        } else {
            crate::boolean_support::concatenate_bodies(&sides[0], &sides[1])?
        }
    } else {
        part(a, b, operation)?
    };
    // Do not publish a numerical result that the public tolerance hand-off
    // will reject after dispatch; retain the exact refusal.
    validate_boolean_tolerance(a, b, &result)
        .map_err(|e| Error::new("BREP_TOLERANCE_CONTRACT_REFUSED", e.to_string()))?;
    Ok(result)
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
        // The same holds for parts that it cannot sew.
        Err(e) if matches!(e.code, "BREP_UNSUPPORTED_PLANAR_TRIM" | "BREP_INVALID_PLANAR_TRIM") => {}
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
            Ok(result)
        }
        Err(analytic_error) => retained_boolean(a, b, operation, analytic_error),
    }
}
