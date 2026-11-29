//! Transport adapter. All intersection, loop and finite-face work is native.
use crate::*;
use value_codec::Serialize;

fn closed_discovery_limits() -> nurbs_core::ss_intersection::ClosedSSBuildLimits {
    let mut limits = nurbs_core::ss_intersection::ClosedSSBuildLimits::default();
    limits.max_charts = 192;
    limits.max_repairs = 128;
    limits.seed_steps = 32;
    limits.proposal_rectangles = 250_000;
    limits.coverage.max_cells = 65_536;
    limits.coverage.max_rectangles = 100_000;
    limits.coverage.max_depth = 32;
    limits.components.max_bridges = 191;
    limits
}

fn closed_solid_policy(tolerance_uv: f64) -> brep_core::closed_solid::AdmissionPolicy {
    use brep_core::{boundary_embedding, closed_solid, face_contacts, volume_validity};
    closed_solid::AdmissionPolicy {
        tolerance_uv,
        max_linear_cells: 100_000,
        geometry: volume_validity::Limits {
            boundary: boundary_embedding::Limits {
                exact_work: 1_000_000,
                trim_pairs: 1000,
                trim_cells: 10_000,
                trim_domain_cells: 100_000,
                spans: 8192,
                contacts: face_contacts::Limits {
                    pairs: 1000,
                    cells: 100_000,
                    domain_cells: 1_000_000,
                    cells_per_pair: 1024,
                    domain_cells_per_pair: 10_000,
                },
            },
            nesting_pairs: 100,
            nesting_cells: 10_000,
            nesting_domain_cells: 100_000,
            orientation_cells: 10_000,
            orientation_domain_cells: 100_000,
            orientation_spans: 8192,
        },
    }
}

/// Sew original patch boundaries and return only independently readmitted solids.
pub(super) fn sew_exact_patches(v: Value) -> Result<Value> {
    use brep_core::{closed_solid::ShellRepairPolicy, ss_face_membership};

    let keys = ["op", "patches", "maxPairs", "toleranceUv"];
    if !v.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    }) {
        return Err(input("Exact patch sewing request fields do not match schema"));
    }
    let max_pairs: usize = field(&v, "maxPairs")?;
    let tolerance_uv: f64 = field(&v, "toleranceUv")?;
    if !(1..=1_000_000).contains(&max_pairs) || !tolerance_uv.is_finite() || tolerance_uv <= 0. {
        return Err(input("Exact patch sewing requires a bounded pair budget and positive UV tolerance"));
    }
    let patches: Vec<brep_core::Model> = field(&v, "patches")?;
    let policy = closed_solid_policy(tolerance_uv);
    let solid = ss_face_membership::assemble_exact_patch_solid(
        &patches,
        max_pairs,
        ShellRepairPolicy {
            establish_forest: policy,
            establish_orientation: policy,
            readmit: policy,
        },
    )?;
    Ok(solid.model().to_value())
}

#[derive(Clone, Copy, PartialEq)]
enum MixedMaterial { Intersection, GraphDifference, SlabDifference, Union, Xor }

/// Execute the solid-level Boolean and retain its replayable CAD source.
pub(super) fn assemble_boolean(v: Value, network: bool) -> Result<Value> {
    use brep_core::{closed_solid, mixed_root_model};
    use closed_solid::BooleanMaterialOp;

    let mixed_trim = v["op"] == "brep_boolean_from_models" && v["representation"] == "mixedTrim";
    let keys = ["op", "operation", "a", "b", "toleranceMm", "toleranceUv", "volumeErrorMm3"];
    if !v.as_object().is_some_and(|object| {
        keys.iter().all(|key| object.contains_key(*key))
            && object.len() == keys.len() + usize::from(object.contains_key("volumeAxis")) + usize::from(mixed_trim)
    }) {
        return Err(input("Closed SS Boolean request fields do not match schema"));
    }
    let operation = match v["operation"].as_str() {
        Some("union") => BooleanMaterialOp::Union,
        Some("intersection") => BooleanMaterialOp::Intersection,
        Some("difference") => BooleanMaterialOp::Difference,
        Some("xor") => BooleanMaterialOp::Xor,
        _ => return Err(input("Unknown closed SS Boolean operation")),
    };
    let tolerance_mm: f64 = field(&v, "toleranceMm")?;
    let tolerance_uv: f64 = field(&v, "toleranceUv")?;
    let volume_error: f64 = field(&v, "volumeErrorMm3")?;
    let volume_axis = v.get("volumeAxis").map(|value| {
        match value.as_u64() {
            Some(axis @ 0..=2) => Ok(axis as usize),
            _ => Err(input("Closed SS Boolean volumeAxis must be 0, 1, or 2")),
        }
    }).transpose()?;
    if [tolerance_mm, tolerance_uv, volume_error].iter().any(|x| !x.is_finite() || *x <= 0.) {
        return Err(input("Closed SS Boolean tolerances must be finite and positive"));
    }
    let policy = closed_solid_policy(tolerance_uv);
    let operands = [field(&v, "a")?, field(&v, "b")?];
    if mixed_trim {
        let difference = v["operation"] == "difference";
        if volume_axis.is_some() {
            return Err(input("mixedTrim requires automatic volume axis"));
        }
        let try_order = |source: usize| {
            let request = json!({"source": &operands[source], "target": &operands[1-source]});
            mixed_partition_result(&request, true, tolerance_mm, tolerance_uv, Some((volume_error, if v["operation"]=="union" { MixedMaterial::Union } else if v["operation"]=="xor" {MixedMaterial::Xor} else if !difference { MixedMaterial::Intersection } else if source==0 {MixedMaterial::GraphDifference} else {MixedMaterial::SlabDifference})))
        };
        let (source, mut result) = match try_order(0) {
            Ok(result) => (0, result),
            Err(first) => match try_order(1) {
                Ok(result) => (1, result),
                Err(_) => return Err(first),
            },
        };
        result["operandOrder"] = json!([source,1-source]);
        result["source"] = v;
        return Ok(result);
    }
    let mut limits = mixed_root_model::ClosedSsBooleanLimits::default();
    limits.volume.absolute_error = volume_error;
    if let Some(axis) = volume_axis {
        limits.volume.axis = axis;
    }
    if network {
        limits.cells_per_support = 1024;
    } else {
        limits.max_pair_attempts = 4;
    }
    limits.census.discovery = closed_discovery_limits();
    limits.census.cycle.max_steps = 256;
    limits.census.cycle.max_candidates = 8192;
    limits.census.cycle.max_start_attempts = 64;
    limits.census.coverage.max_cells = 65_536;
    limits.census.coverage.max_rectangles = 1_000_000;
    limits.census.coverage.max_depth = 48;
    for cut in &mut limits.census.cuts.cuts {
        cut.tolerance_uv = tolerance_uv;
    }
    let directions = [[0., 0., 1.], [1., 0.317, 0.173], [0.239, 1., 0.419]];
    if v["op"].as_str() == Some("brep_boolean_from_models") {
        limits.volume.cells = 65_536;
        limits.volume.spans = 131_072;
        let (body, bounds) = mixed_root_model::MixedBrep::boolean_from_models(
            operands, operation, [policy; 2], &directions, limits, Default::default(), 4096, tolerance_mm,
        )?;
        return Ok(json!({"model": body.into_rational_model()?, "volumeBoundsMm3": bounds}));
    }
    let (censuses, body, volume_bounds) = brep_core::operations::closed_ss_boolean(
        operands, operation, policy, &directions, tolerance_mm, limits, network,
    )?;
    let topology = body.topology();
    let mut report = json!({
        "source": v,
        "branches": censuses.iter().map(|census| census.components().len()).sum::<usize>(),
        "bodies": topology.bodies.len(),
        "faces": topology.faces.len(),
        "edges": topology.edges.len(),
        "boundaryEdges": topology.boundary_edges().len(),
        "volumeBoundsMm3": volume_bounds
    });
    if network {
        report["facePairs"] = json!(censuses.iter().map(|census| json!({
            "faces": census.face_indices(),
            "coverageDomain": census.coverage().domain(),
            "branches": census.components().len()
        })).collect::<Vec<_>>());
        report["topology"] = json!({
            "vertices": topology.vertices.len(),
            "edges": topology.edges.iter().map(|edge| json!({
                "vertices": edge.vertices,
                "degenerate": edge.degenerate,
                "root": matches!(&edge.curve, mixed_root_model::MixedEdge::Root(_))
            })).collect::<Vec<_>>(),
            "loops": topology.loops.iter().map(|wire| wire.coedges.iter().map(|coedge| json!({
                "edge": coedge.edge, "reversed": coedge.reversed
            })).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "faces": topology.faces.iter().map(|face| json!({
                "outer": face.outer, "holes": face.holes
            })).collect::<Vec<_>>(),
            "shells": topology.shells.iter().map(|shell| {
                shell.faces.iter().map(|face| json!({
                    "face": face.face, "reversed": face.reversed
                })).collect::<Vec<_>>()
            }).collect::<Vec<_>>(),
            "bodies": topology.bodies.iter().map(|body| json!({
                "outerShell": body.outer_shell, "innerShells": body.inner_shells
            })).collect::<Vec<_>>()
        });
    } else {
        report["coverageDomain"] = json!(censuses[0].coverage().domain());
    }
    Ok(report)
}

pub(super) fn partition(v: Value) -> Result<Value> {
    let object = v.as_object().ok_or_else(|| {
        nurbs_core::Error::new("BREP_CLOSED_SS_INPUT", "Expected closed SS request")
    })?;
    let keys = [
        "op",
        "a",
        "b",
        "faceA",
        "faceB",
        "toleranceMm",
        "toleranceUv",
    ];
    if object.len() != keys.len() || keys.iter().any(|k| !object.contains_key(*k)) {
        return Err(nurbs_core::Error::new(
            "BREP_CLOSED_SS_INPUT",
            "Closed SS request fields do not match schema",
        ));
    }
    let a: brep_core::Model = field(&v, "a")?;
    let b: brep_core::Model = field(&v, "b")?;
    let fa: usize = field(&v, "faceA")?;
    let fb: usize = field(&v, "faceB")?;
    let tolerance_world: f64 = field(&v, "toleranceMm")?;
    let tolerance_uv: f64 = field(&v, "toleranceUv")?;
    let mut limits = brep_core::face_cut::ClosedSsLimits::default();
    limits.trace.tolerance_world = tolerance_world;
    limits.trace.tolerance_uv = tolerance_uv;
    let result = brep_core::face_cut::partition_closed_ss(&a, fa, &b, fb, limits)?;
    Ok(
        json!({"a":result.first.model.to_value(),"b":result.second.model.to_value(),
        "facesA":result.first.faces,"facesB":result.second.faces,
        "coverageDomain":result.coverage_domain,"originalSourceClosedCoverage":result.covers_entire_surfaces,"materialClassified":false,
        "segments":result.trace.segments().len(),"cells":result.trace.cells(),
        "worldErrorUpper":result.trace.world_error_upper(),"uvErrorUpper":result.trace.uv_error_upper()}),
    )
}
pub(super) fn network(v: Value) -> Result<Value> {
    let object = v.as_object().ok_or_else(|| {
        nurbs_core::Error::new("BREP_CLOSED_SS_INPUT", "Expected closed SS network request")
    })?;
    let required = [
        "op",
        "a",
        "b",
        "faceA",
        "faceB",
        "toleranceMm",
        "toleranceUv",
    ];
    if required.iter().any(|k| !object.contains_key(*k))
        || object.keys().any(|k| {
            !required.contains(&k.as_str()) && k != "maxRepairs" && k != "maxStartAttempts"
        })
    {
        return Err(nurbs_core::Error::new(
            "BREP_CLOSED_SS_INPUT",
            "Closed SS network request fields do not match schema",
        ));
    }
    let a: brep_core::Model = field(&v, "a")?;
    let b: brep_core::Model = field(&v, "b")?;
    let mut limits = brep_core::face_cut::ClosedSsLimits::default();
    limits.trace.tolerance_world = field(&v, "toleranceMm")?;
    limits.trace.tolerance_uv = field(&v, "toleranceUv")?;
    if object.contains_key("maxRepairs") {
        limits.branches.max_repairs = field(&v, "maxRepairs")?;
    }
    if let Some(value) = object.get("maxStartAttempts") {
        let attempts = value
            .as_u64()
            .filter(|attempts| (1..=128).contains(attempts))
            .ok_or_else(|| {
                nurbs_core::Error::new("BREP_CLOSED_SS_INPUT", "Invalid maxStartAttempts")
            })?;
        limits.cycle.max_start_attempts = attempts as usize;
    }
    let result = brep_core::face_cut::partition_all_closed_ss(
        &a,
        field(&v, "faceA")?,
        &b,
        field(&v, "faceB")?,
        limits,
    )?;
    let world = result
        .traces
        .iter()
        .map(|t| t.world_error_upper())
        .fold(0_f64, f64::max);
    let uv: [f64; 2] = std::array::from_fn(|k| {
        result
            .traces
            .iter()
            .map(|t| t.uv_error_upper()[k])
            .fold(0_f64, f64::max)
    });
    Ok(
        json!({"a":result.models[0].to_value(),"b":result.models[1].to_value(),"facesA":result.faces[0],"facesB":result.faces[1],
        "coverageDomain":result.coverage_domain,"originalSourceClosedCoverage":result.covers_entire_surfaces,"materialClassified":false,"branches":result.traces.len(),
        "segments":result.traces.iter().map(|t|t.segments().len()).sum::<usize>(),"placementAttempts":result.placement_attempts,
        "worldErrorUpper":world,"uvErrorUpper":uv}),
    )
}

/// Intersect two admitted source bodies and return the replayable native result.
pub(super) fn intersect_periodic_stock_band(v: Value) -> Result<Value> {
    use brep_core::{closed_solid, root_model::QualifiedRootShellPositiveFlux, source_box};

    let keys = ["op", "side", "stock", "toleranceUv"];
    if !v.as_object().is_some_and(|object| {
        object.len() == keys.len() + usize::from(object.contains_key("mixedVolumeErrorMm3"))
            && keys.iter().all(|key| object.contains_key(*key))
    }) {
        return Err(input("Periodic stock intersection request fields do not match schema"));
    }
    let tolerance_uv: f64 = field(&v, "toleranceUv")?;
    if !tolerance_uv.is_finite() || tolerance_uv <= 0. {
        return Err(input("Periodic stock intersection needs a positive finite UV tolerance"));
    }
    let mixed_error = v.get("mixedVolumeErrorMm3").map(|value| {
        value.as_f64().filter(|error| error.is_finite() && *error > 0.)
            .ok_or_else(|| input("Mixed volume needs a positive finite accuracy"))
    }).transpose()?;
    let model: brep_core::Model = field(&v, "side")?;
    let stock: brep_core::Model = field(&v, "stock")?;
    let policy = closed_solid_policy(tolerance_uv);
    let side = closed_solid::qualify(model, policy)?.into_solid()
        .ok_or_else(|| input("Periodic stock intersection needs a qualified side solid"))?;
    let budget = source_box::Limits {
        operations: 100000,
        body: brep_core::source_body_restore::Limits {
            shell: brep_core::source_shell_restore::Limits {
                exact_work: 1000000,
                driver_cells: 10000,
                regions: brep_core::source_region_restore::Limits {
                    region: brep_core::trimmed_face_recipe::Limits {
                        pairs: policy.geometry.boundary.trim_pairs,
                        region_cells: policy.geometry.boundary.trim_cells,
                        domain_cells: policy.geometry.boundary.trim_domain_cells,
                        agreement_cells: 10000,
                    },
                    search_cells: 10000,
                    point_checks: 10000,
                    mapping_cells: 10000,
                    driver_cells: 10000,
                    membership_cells: 10000,
                    controls: 10000,
                    winding_cells: 10000,
                    steps: 16,
                },
            },
            embedding: brep_core::source_shell_geometry::Limits {
                tolerance_uv, corners: 1000, spans: policy.geometry.boundary.spans,
                linear_cells: policy.max_linear_cells, pairs: policy.geometry.boundary.contacts,
                exact_work: policy.geometry.boundary.exact_work, driver_cells: 10000,
            },
            volume: brep_core::source_volume::Limits {
                axis: 2, origin: 0., absolute_error: 1e-6, tolerance_uv,
                cells: 10000, spans: 10000, domain_cells: 100000,
            },
        },
    };
    let stock = source_box::qualify(&stock, &budget)?;
    let body = QualifiedRootShellPositiveFlux::intersect_periodic_stock_band(
        &side, &stock, Default::default(), periodic_band_limits(2, 0.),
    )?;
    let mixed = mixed_error.map(|absolute_error| {
        let [lo, hi] = stock.bounds()[2];
        body.to_mixed_body_with_volume(brep_core::mixed_root_model::RootBoundaryVolumeLimits {
            origin: lo.midpoint(hi), absolute_error,
            arc_subdivisions: 32, cells: 32768, spans: 131072,
            ..Default::default()
        })
    }).transpose()?;
    match mixed {
        Some((model, bounds)) => {
            let mut report = periodic_band_topology_report(v, &body, &model);
            report["mixedVolumeBoundsMm3"] = json!(bounds);
            Ok(report)
        }
        None => periodic_band_report(v, &body),
    }
}

fn periodic_band_limits(axis: usize, origin: f64) -> brep_core::root_model::RootPeriodicBandLimits {
    use brep_core::root_model::{RootPeriodicBandLimits, RootShellFluxLimits};
    RootPeriodicBandLimits {
        max_chart_attempts: 64,
        max_orientation_probes: 128,
        max_chart_spans: 8192,
        max_contact_cells: 4096,
        flux: RootShellFluxLimits {
            axis, origin, max_cells: 2048, max_spans: 8192, max_depth: 16,
            winding: Default::default(),
        },
    }
}

/// Return a replayable original-source definition and its qualification summary.
/// The exact root topology can be reconstructed by executing the same request.
pub(super) fn qualify_periodic_band(v: Value) -> Result<Value> {
    use brep_core::root_model::QualifiedRootShellPositiveFlux;
    use nurbs_core::ss_intersection as ss;

    let keys = ["op", "side", "planes", "toleranceMm"];
    if !v.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    }) {
        return Err(input("Periodic band request fields do not match schema"));
    }
    let side: nurbs_core::surface::Surface = field(&v, "side")?;
    let [a, b]: [nurbs_core::surface::Surface; 2] = field(&v, "planes")?;
    let tolerance: f64 = field(&v, "toleranceMm")?;
    if !(tolerance.is_finite() && tolerance > 0.) {
        return Err(input(
            "Periodic band toleranceMm must be finite and positive",
        ));
    }
    let a_source = ss::FiberSources::new(&side, &a)?;
    let b_source = ss::FiberSources::new(&side, &b)?;
    let first = ss::qualify_periodic_plane_ss(&a_source, Default::default())?;
    let second = ss::qualify_periodic_plane_ss(&b_source, Default::default())?;
    let axis = first
        .support_proof()
        .axial_coordinate
        .ok_or_else(|| input("Periodic band needs a proved axial coordinate"))?;
    let body = QualifiedRootShellPositiveFlux::qualify_periodic_band(
        [&first, &second],
        tolerance,
        periodic_band_limits(axis, a.control_points[0][0][axis].midpoint(b.control_points[0][0][axis])),
    )?;
    periodic_band_report(v, &body)
}

fn periodic_band_report(v: Value, body: &brep_core::root_model::QualifiedRootShellPositiveFlux) -> Result<Value> {
    let model = body.to_mixed_body()?;
    Ok(periodic_band_topology_report(v, body, &model))
}

fn periodic_band_topology_report(
    v: Value,
    body: &brep_core::root_model::QualifiedRootShellPositiveFlux,
    model: &brep_core::mixed_root_model::MixedBrep,
) -> Value {
    let topology = model.topology();
    json!({
        "source": v,
        "bodies": topology.bodies.len(),
        "faces": topology.faces.len(),
        "edges": topology.edges.len(),
        "boundaryEdges": topology.boundary_edges().len(),
        "volumeBoundsMm3": body.report().signed_bounds,
    })
}

/// Return exact original UV coordinates for a certified whole-support contact.
pub(super) fn qualify_isolated_contact(v: Value) -> Result<Value> {
    use nurbs_core::{ss_intersection as ss, surface::Surface};

    let keys = ["op", "a", "b"];
    if !v.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    }) {
        return Err(input(
            "Isolated SS contact request fields do not match schema",
        ));
    }
    let a: Surface = field(&v, "a")?;
    let b: Surface = field(&v, "b")?;
    let source = ss::FiberSources::new(&a, &b)?;
    if let Some(contact) = ss::discover_isolated_graph_contact(&source)? {
        let [au, av, bu, bv] = contact.native_parameters().map(|q| q.to_string());
        let spec = contact.exact_specification();
        return Ok(json!({
            "proof": "definite-powers",
            "uvA": [au, av],
            "uvB": [bu, bv],
            "centerA": spec.center.each_ref().map(ToString::to_string),
            "powers": spec.powers,
            "diagonalCoefficients": spec.coefficients.each_ref().map(ToString::to_string),
            "mixedCoefficient": contact.mixed_coefficient().to_string(),
            "coversEntireSurfaces": contact.covers_entire_surfaces(),
        }));
    }
    if let Some(contact) = ss::discover_convex_graph_contact(&source, 256)? {
        let [au, av, bu, bv] = contact.native_parameters().map(|q| q.to_string());
        return Ok(json!({
            "proof": "definite-hessian",
            "uvA": [au, av],
            "uvB": [bu, bv],
            "centerA": contact.center().each_ref().map(ToString::to_string),
            "coversEntireSurfaces": true,
        }));
    }
    Err(Error::new(
        "BREP_SS_ISOLATED_CONTACT_UNPROVED",
        "The source pair has no proved complete isolated graph contact",
    ))
}

// JavaScript encodes exactly representable small integer-valued coordinates
// as integers on replay, even when the original Rust value was a float.
fn same_trim_payload(a: &Value, b: &Value) -> bool {
    match (a,b) {
        (Value::Number(x),Value::Number(y)) if x!=y => {
            let safe = |n: &value_codec::Number| match n {
                value_codec::Number::Unsigned(i) => *i < (1_u64<<53),
                value_codec::Number::Signed(i) => i.unsigned_abs() < (1_u64<<53),
                value_codec::Number::Float(f) => f.is_finite() && f.fract()==0. && f.abs() < (1_u64<<53) as f64,
            };
            safe(x) && safe(y) && x.as_f64()==y.as_f64()
        }
        (Value::Array(x),Value::Array(y)) => x.len()==y.len() && x.iter().zip(y).all(|(a,b)|same_trim_payload(a,b)),
        (Value::Object(x),Value::Object(y)) => x.len()==y.len() && x.iter().all(|(k,v)| y.get(k).is_some_and(|other|same_trim_payload(v,other))),
        _ => a==b,
    }
}

/// Recreate the shell from its carriers and compare every saved boundary use.
pub(super) fn read_mixed_trim(v: Value) -> Result<Value> {
    require_exact_fields(&v, &["op", "model"], "read mixed trim")?;
    requalify_mixed_trim(&v["model"])
}

fn requalify_mixed_trim(saved: &Value) -> Result<Value> {
    let source = &saved["source"];
    if source["op"] != "brep_boolean_from_models" || source["representation"] != "mixedTrim" {
        return Err(input("Expected mixed trim Boolean source"));
    }
    let rebuilt = assemble_boolean(source.clone(), true)?;
    if !same_trim_payload(&rebuilt, saved) {
        return Err(input("Saved mixed shell differs from its source geometry"));
    }
    Ok(rebuilt)
}

// Preserve the original box parameterization when an aligned stock cut yields
// another box. Generic planar CSG can introduce extra seams on its caps.
fn clip_canonical_box(
    target: &brep_core::Model, min: [f64;3], max: [f64;3], difference: bool,
) -> Result<Option<brep_core::Model>> {
    let mut low = [f64::INFINITY;3];
    let mut high = [f64::NEG_INFINITY;3];
    for vertex in &target.vertices {
        for k in 0..3 {
            low[k] = low[k].min(vertex.point[k]);
            high[k] = high[k].max(vertex.point[k]);
        }
    }
    let original = brep_core::cuboid(low, high)?;
    if !same_trim_payload(&original.to_value(), &target.to_value()) { return Ok(None); }
    let overlap_low: [f64;3] = std::array::from_fn(|k| low[k].max(min[k]));
    let overlap_high: [f64;3] = std::array::from_fn(|k| high[k].min(max[k]));
    if (0..3).any(|k| overlap_low[k] >= overlap_high[k]) {
        return Ok(Some(if difference { original } else { brep_core::Model::empty(target.tolerance_mm)? }));
    }
    if !difference { return Ok(Some(brep_core::cuboid(overlap_low, overlap_high)?)); }
    let axes: Vec<_> = (0..3).filter(|&k| overlap_low[k] != low[k] || overlap_high[k] != high[k]).collect();
    match axes.as_slice() {
        [] => return Ok(Some(brep_core::Model::empty(target.tolerance_mm)?)),
        &[k] if overlap_low[k] == low[k] => low[k] = overlap_high[k],
        &[k] if overlap_high[k] == high[k] => high[k] = overlap_low[k],
        _ => return Ok(None),
    }
    Ok(Some(brep_core::cuboid(low, high)?))
}

/// Readmit the serialized boundary from its original carriers before it can
/// act as a solid operand. The caller cannot authorize geometry by editing
/// stored clocks, cap orientation, or incidence indices.
pub(super) fn algebraic_trim_boolean_box(v: Value) -> Result<Value> {
    use brep_core::closed_solid as solid;
    require_exact_fields(&v,&["op","model","min","max","operation","volumeErrorMm3"],"algebraic trim stock Boolean")?;
    let difference=match v["operation"].as_str() {
        Some("intersection")=>false,
        Some("difference")=>true,
        _=>return Err(input("Expected intersection or difference")),
    };
    let error:f64=field(&v,"volumeErrorMm3")?;
    if !error.is_finite() || error<=0. {return Err(input("Volume error must be positive and finite"));}
    let model=&v["model"];
    if model["source"]["representation"] == "mixedTrim" {
        // (A ∩ B) ∩ C = A ∩ (B ∩ C), and (A ∩ B) ∖ C = A ∩ (B ∖ C).
        // Recompute the actual boundary after operating on the target solid.
        let admitted = requalify_mixed_trim(model)?;
        let order: [usize; 2] = field(&admitted, "operandOrder")?;
        if admitted["source"]["operation"] != "intersection" && !(admitted["source"]["operation"] == "difference" && order[0] == 1) {
            return Err(input("Stock clipping of this mixed Boolean needs additional graph boundary cuts"));
        }
        let target_key = ["a", "b"][order[1]];
        let mut source = admitted["source"].clone();
        let target: brep_core::Model = field(&source, target_key)?;
        let min = field(&v, "min")?;
        let max = field(&v, "max")?;
        let tool = brep_core::cuboid(min, max)?;
        let operation = if difference { "difference" } else { "intersection" };
        let clipped = match clip_canonical_box(&target, min, max, difference)? {
            Some(clipped) => clipped,
            None => brep_core::operations::boolean(&target, &tool, operation)?,
        };
        if clipped.faces.is_empty() {
            return Ok(json!({"bodies":[]}));
        }
        source[target_key] = clipped.to_value();
        source["volumeErrorMm3"] = json!(error);
        let result = assemble_boolean(source, true)?;
        return Ok(json!({"bodies":[{"volumeBoundsMm3":result["volumeBoundsMm3"], "model":result}]}));
    }
    let faces=model["topology"]["faces"].as_array().ok_or_else(||input("Missing algebraic faces"))?;
    let original=solid::qualify(field(model,"source")?,closed_solid_policy(1e-8))?.into_solid().ok_or_else(||input("Unqualified algebraic trim source"))?;
    let cut=if model.get("upperLevel").is_some() {
        let [a,b,..]=faces.as_slice() else {return Err(input("Missing parallel caps"));};
        original.ruled_plane_slab_boundary([&field(a,"surface")?,&field(b,"surface")?],1e-8,100_000)?
    } else {
        let cap=faces.last().ok_or_else(||input("Missing algebraic cap"))?;
        original.ruled_plane_cut_boundary(&field(cap,"surface")?,field(model,"above")?,1e-8,100_000)?
    }
        .ok_or_else(||input("Cannot reproduce the algebraic trim boundary"))?;
    if !same_trim_payload(&cut.to_value(),model) {return Err(input("Algebraic trim differs from its reverified source boundary"));}
    let bodies=cut.boolean_box(field(&v,"min")?,field(&v,"max")?,difference,1e-8,100_000)?
        .ok_or_else(||Error::new("BREP_NURBS_BOOLEAN_UNPROVED","Stock box needs additional boundary cuts"))?;
    let mut result=Vec::new();
    for body in bodies {
        let volume=body.volume_bounds(solid::VolumeLimits {axis:0,origin:0.,absolute_error:error,cells:100_000,
            spans:200_000,domain_cells:200_000,algebra:Default::default()})?;
        let bounds=volume.positive_volume.ok_or_else(||input(volume.reason))?;
        result.push(json!({"model":body.to_value(),"volumeBoundsMm3":bounds}));
    }
    Ok(json!({"bodies":result}))
}

pub(super) fn ruled_plane_regions(v: Value) -> Result<Value> {
    use brep_core::closed_solid as solid;
    let mut fields = vec!["op","source","plane","above"];
    for name in ["volumeErrorMm3","materializeNurbs"] {
        if v.get(name).is_some() {fields.push(name);}
    }
    require_exact_fields(&v, &fields, "closed plane regions")?;
    let materialize = if v.get("materializeNurbs").is_some() {field(&v, "materializeNurbs")?} else {false};
    let volume_error = if v.get("volumeErrorMm3").is_some() {
        let error: f64 = field(&v, "volumeErrorMm3")?;
        if !error.is_finite() || error <= 0. {
            return Err(input("Expected positive finite volumeErrorMm3"));
        }
        Some(error)
    } else {
        None
    };
    let body = solid::qualify_with_legacy_prism_caps(field(&v, "source")?, closed_solid_policy(1e-8))?
        .into_solid().ok_or_else(|| input("Unqualified source for closed plane regions"))?;
    let plane = field(&v, "plane")?;
    let above = field(&v, "above")?;
    let (topology, cycles) = body.ruled_plane_closed_regions(&plane, above, 1e-8, 100_000)?
        .ok_or_else(|| Error::new("BREP_NURBS_BOOLEAN_UNPROVED", "Could not certify closed plane regions"))?;
    let (arcs, cycle_starts) = section_traces(cycles);
    let mut result = json!({"source":body.model(), "plane":plane, "above":above, "topology":topology,
        "arcs":arcs, "cycleStarts":cycle_starts});
    let corner = &plane.control_points[0][0];
    let axis = (0..3).find(|&k| plane.control_points.iter().flatten().all(|p| p[k] == corner[k]))
        .ok_or_else(|| input("Expected a coordinate plane"))?;
    if let Some(absolute_error) = volume_error {
        let report = body.half_space_volume_bounds(solid::VolumeLimits {
            axis, origin: corner[axis], absolute_error, cells: 100_000, spans: 200_000,
            domain_cells: 200_000, algebra: Default::default(),
        }, above)?;
        let bounds = report.positive_volume.ok_or_else(|| Error::new("BREP_VOLUME_UNPROVED", report.reason))?;
        result["totalVolumeBoundsMm3"] = json!(bounds);
    }
    if materialize {
        let model = brep_core::prism::materialize_axial_cut(body.model(), axis, corner[axis], above)?
            .ok_or_else(|| Error::new("BREP_NURBS_BOOLEAN_UNPROVED", "Cut has no proved NURBS materialization"))?;
        let checked = solid::qualify(model, closed_solid_policy(1e-8))?.into_solid()
            .ok_or_else(|| Error::new("BREP_NURBS_BOOLEAN_UNPROVED", "Materialized NURBS region failed readmission"))?;
        result["nurbsModel"] = checked.model().to_value();
    }
    Ok(result)
}

fn section_traces(
    cycles: Vec<brep_core::closed_solid::PlaneSectionCycle>,
) -> (Vec<brep_core::closed_solid::PlaneSectionArc>, Vec<usize>) {
    let mut arcs = Vec::new();
    let mut cycle_starts = Vec::new();
    for cycle in cycles {
        cycle_starts.push(arcs.len());
        arcs.extend(cycle.arcs);
    }
    (arcs, cycle_starts)
}

/// Recompute the operand from its source before restricting its material on
/// the opposite side. Every port, pcurve, shell and body must reproduce.
pub(super) fn clip_ruled_plane_region(v: Value) -> Result<Value> {
    use brep_core::closed_solid as solid;
    let transverse = v.get("plane").is_some();
    if transverse {
        let mut fields = vec!["op", "region", "plane", "above", "volumeErrorMm3"];
        if v.get("volumeSplitLevel").is_some() {
            fields.push("volumeSplitLevel");
        }
        require_exact_fields(&v, &fields, "transverse region clip")?;
    } else {
        require_exact_fields(
            &v,
            &["op", "region", "level", "volumeErrorMm3"],
            "parallel region clip",
        )?;
    }
    let region = &v["region"];
    let error: f64 = field(&v, "volumeErrorMm3")?;
    if !error.is_finite() || error <= 0. {
        return Err(input("Expected positive finite volume tolerance"));
    }
    let body =
        solid::qualify_with_legacy_prism_caps(field(region, "source")?, closed_solid_policy(1e-8))?
            .into_solid()
            .ok_or_else(|| input("Unqualified region source"))?;
    let plane = field(region, "plane")?;
    let above = field(region, "above")?;
    let (saved, cycles) = body
        .ruled_plane_closed_regions(&plane, above, 1e-8, 100_000)?
        .ok_or_else(|| input("Cannot reproduce the saved region"))?;
    let (arcs, starts) = section_traces(cycles);
    if !same_trim_payload(&saved.to_value(), &region["topology"])
        || !same_trim_payload(&arcs.to_value(), &region["arcs"])
        || !same_trim_payload(&starts.to_value(), &region["cycleStarts"])
    {
        return Err(input("Saved region differs from its source boundary"));
    }
    let corner = &plane.control_points[0][0];
    let axis = (0..3)
        .find(|&k| {
            plane
                .control_points
                .iter()
                .flatten()
                .all(|p| p[k] == corner[k])
        })
        .ok_or_else(|| input("Expected a coordinate plane"))?;
    if transverse {
        let second = field(&v, "plane")?;
        let side: bool = field(&v, "above")?;
        let planes = [&plane, &second];
        let mut common_segments=Vec::new();
        let mut clipped_traces = Vec::new();
        let (topology,cycles,split)=if let Some(regions)=body.ruled_transverse_plane_regions(planes,[above,side],1e-8,100_000)? {
            regions
        } else {
            let (topology,net)=body.crossed_plane_boundary(planes,[above,side],1e-8,100_000)?
                .ok_or_else(||Error::new("BREP_NURBS_BOOLEAN_UNPROVED","Could not certify transverse region boundaries"))?;
            let traces = net.retained_traces([above, side]).ok_or_else(|| input("Cannot reproduce clipped traces"))?;
            let edges: Vec<_> = topology.edges.iter().enumerate()
                .filter(|(_, e)| matches!(e.curve, solid::PlaneCutEdge::Section(_)))
                .collect();
            if edges.len() != traces.len() {
                return Err(input("Clipped trace count differs from sewn edges"));
            }
            for ((edge_id, edge), trace) in edges.into_iter().zip(traces) {
                let points = net.trace_endpoints(&trace).ok_or_else(|| input("Cannot recover clipped endpoint charts"))?;
                let mut endpoints = Vec::with_capacity(2);
                for point in points {
                    let cap_uv = nurbs_core::intersection::rectangular_plane_uv_bounds(
                        planes[trace.plane], point.world,
                    )?.ok_or_else(|| input("Clipped endpoint lies outside its cap chart"))?;
                    endpoints.push(json!({"worldBounds":point.world,"faceUvBounds":point.uv,"capUvBounds":cap_uv}));
                }
                clipped_traces.push(json!({"edge":edge_id,"vertices":edge.vertices,
                    "plane":trace.plane,"cycle":trace.cycle,"arc":trace.arc,
                    "sourceFace":net.cycles[trace.plane][trace.cycle].arcs[trace.arc].face,
                    "endpoints":endpoints}));
            }
            for pair in net.segments {
                common_segments.push(pair.map(|port|json!({"sourceFace":port.endpoint.face,"faceUvBounds":port.endpoint.uv,
                    "worldBounds":port.endpoint.world,"incidence":port.incidence})));
            }
            let [mut first,second]=net.cycles;
            let split=first.len();first.extend(second);
            (topology,first,split)
        };
        let k = (0..3)
            .find(|&k| {
                second
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[k] == second.control_points[0][0][k])
            })
            .ok_or_else(|| input("Expected a coordinate plane"))?;
        let limits = solid::VolumeLimits {
                axis,
                origin: corner[axis],
                absolute_error: error,
                cells: 100_000,
                spans: 200_000,
                domain_cells: 200_000,
                algebra: Default::default(),
            };
        let report = body.partitioned_half_space_volume_bounds(
            limits, above,
            k,
            second.control_points[0][0][k],
            side,
        )?;
        let bounds = report
            .positive_volume
            .ok_or_else(|| Error::new("BREP_VOLUME_UNPROVED", report.reason))?;
        let (arcs, cycle_starts) = section_traces(cycles);
        let mut result = json!({"source":body.model(),"planes":planes,"above":[above,side],"secondCycleStart":split,"commonLineSegments":common_segments,
            "arcs":arcs,"cycleStarts":cycle_starts,"topology":topology,"totalVolumeBoundsMm3":bounds});
        if !clipped_traces.is_empty() {
            result["clippedTraces"] = json!(clipped_traces);
        }
        if v.get("volumeSplitLevel").is_some() {
            let split: f64 = field(&v, "volumeSplitLevel")?;
            let cut = second.control_points[0][0][k];
            if !split.is_finite() || (side && split <= cut) || (!side && split >= cut) {
                return Err(input("Volume split must lie strictly inside the retained half-space"));
            }
            let strips = if side {
                [[cut, split], [split, f64::INFINITY]]
            } else {
                [[f64::NEG_INFINITY, split], [split, cut]]
            };
            let mut volumes = Vec::new();
            for strip in strips {
                let report = body.half_space_strip_volume_bounds(limits, above, k, strip)?;
                volumes.push(report.positive_volume.ok_or_else(|| Error::new("BREP_VOLUME_UNPROVED", report.reason))?);
            }
            result["volumeSplit"] = json!({"axis":k,"level":split,"volumeBoundsMm3":volumes});
        }
        return Ok(result);
    }
    let level: f64 = field(&v, "level")?;
    if !level.is_finite() {
        return Err(input("Expected finite cut level"));
    }
    let levels = if above {
        [corner[axis], level]
    } else {
        [level, corner[axis]]
    };
    if levels[0] >= levels[1] {
        return Err(input("Second cut must lie inside the retained half-space"));
    }
    let mut next = plane.clone();
    for p in next.control_points.iter_mut().flatten() {
        p[axis] = level;
    }
    let planes = if above {
        [&plane, &next]
    } else {
        [&next, &plane]
    };
    let (topology, cycles, upper_cycle_start) = body
        .ruled_plane_slab_regions(planes, 1e-8, 100_000)?
        .ok_or_else(|| {
            Error::new(
                "BREP_NURBS_BOOLEAN_UNPROVED",
                "Could not certify parallel region boundaries",
            )
        })?;
    let report = body.slab_volume_bounds(
        solid::VolumeLimits {
            axis: (axis + 1) % 3,
            origin: 0.,
            absolute_error: error,
            cells: 100_000,
            spans: 200_000,
            domain_cells: 200_000,
            algebra: Default::default(),
        },
        axis,
        levels,
    )?;
    let bounds = report
        .positive_volume
        .ok_or_else(|| Error::new("BREP_VOLUME_UNPROVED", report.reason))?;
    let (arcs, cycle_starts) = section_traces(cycles);
    Ok(
        json!({"source":body.model(),"planes":planes,"upperCycleStart":upper_cycle_start,
        "arcs":arcs,"cycleStarts":cycle_starts,"topology":topology,"totalVolumeBoundsMm3":bounds}),
    )
}

/// Construct and measure the bounded annular component from a primary mixed face and its second cap.
pub(super) fn annular_component(v: Value) -> Result<Value> {
    use brep_core::{closed_solid, face_cut, root_model};
    use nurbs_core::ss_intersection as ss;
    let mut fields = vec!["op", "source", "target", "axis", "stations"];
    let explicit = if v.get("sourceFace").is_some() {
        fields.push("sourceFace");
        let face: usize = field(&v, "sourceFace")?;
        if v.get("primaryFace").is_some() {
            fields.push("primaryFace");
            Some((face, field(&v, "primaryFace")?, None))
        } else {
            fields.push("targetFaces");
            let [primary, second]: [usize; 2] = field(&v, "targetFaces")?;
            Some((face, primary, Some(second)))
        }
    } else {
        None
    };
    require_exact_fields(&v, &fields, "annular SS component")?;
    let source: brep_core::Model = field(&v, "source")?;
    let axis: usize = field(&v, "axis")?;
    let stations: [f64; 3] = field(&v, "stations")?;
    let qualify = |model| -> Result<_> {
        closed_solid::qualify(model, closed_solid_policy(1e-8))?.into_solid()
            .ok_or_else(|| input("Annulus operand lacks a closed material proof"))
    };
    let target = qualify(field(&v, "target")?)?;
    let qualified_source;
    let (source, face, primary, requested_second, owner) = if let Some((face, primary, second)) = explicit {
        let a = source.faces.get(face).ok_or_else(|| input("Missing annulus source face"))?;
        let m = target.model();
        if primary >= m.faces.len() || second.is_some_and(|i| i == primary || i >= m.faces.len()) {
            return Err(input("Expected two distinct original cap faces"));
        }
        let pair = ss::FiberSources::new(&a.surface, &m.faces[primary].surface)?;
        let ss::QualifiedSurfaceIntersection::SeparatedOpenAndClosed(owner) =
            ss::construct_qualified_ss_branches(&pair, Default::default())?
        else { return Err(input("Primary pair lacks a mixed branch arrangement")); };
        (&source, face, primary, second, owner)
    } else {
        qualified_source = qualify(source)?;
        let ([face, primary], owner) =
            brep_core::mixed_root_model::QualifiedInteriorSsCensus::discover_mixed_pair_between(
                [&qualified_source, &target], Default::default(), 64,
            )?;
        (qualified_source.model(), face, primary, None, owner)
    };
    let daughters =
        face_cut::mixed_face_contours(source, face, &owner, 0, 64)?.into_faces_automatic()?;
    let second = match requested_second {
        Some(id) => id,
        None => {
            let additional = daughters.additional_target_faces(&target, primary, 100_000)?;
            let [id] = additional.as_slice() else {
                return Err(input("Annular component needs exactly one additional candidate face"));
            };
            *id
        }
    };
    let ids = [primary, second];
    let mut cycles = Vec::new();
    for id in ids {
        cycles.push(daughters.discover_section_cycle(
            &target,
            ids[0],
            id,
            axis,
            stations,
            &[[0., 0., 1.], [0.2, 0.1, 1.]],
            Default::default(),
        )?);
    }
    let regions = face_cut::MixedCycleRegions::assemble(&cycles, Default::default())?;
    let (outer, inner) = match regions.parents() {
        [None, Some(0)] => (0, 1),
        [Some(1), None] => (1, 0),
        _ => return Err(input("Cap cycles do not bound one annulus")),
    };
    let shell = std::sync::Arc::new(regions.capped_annulus_from_target(outer, inner, &target)?);
    shell.reverify()?;
    let flux = shell.signed_trim_flux(root_model::RootShellFluxLimits {
        axis: 2,
        origin: 0.,
        max_cells: 512,
        max_spans: 1000000,
        max_depth: 12,
        winding: Default::default(),
    })?;
    let t = shell.topology();
    let loops:Vec<_>=t.loops.iter().map(|w|w.coedges.iter().map(|c|value_codec::json!({"edge":c.edge,"reversed":c.reversed,"support":c.pcurve.support})).collect::<Vec<_>>()).collect();
    let faces: Vec<_> = t
        .faces
        .iter()
        .map(|f| value_codec::json!({"outer":f.outer,"holes":f.holes}))
        .collect();
    let edges: Vec<_> = t.edges.iter().map(|e| e.vertices).collect();
    let uses: Vec<_> = t.shells[0]
        .faces
        .iter()
        .map(|u| value_codec::json!({"face":u.face,"reversed":u.reversed}))
        .collect();
    Ok(
        value_codec::json!({"capFaces":[ids[outer],ids[inner]],"edges":edges,"loops":loops,"faces":faces,"shellFaces":uses,"closed":t.shells[0].closed,"signedFluxBounds":flux.signed_bounds}),
    )
}

/// Partition the adjacent coplanar walls reached by an open SS branch.
pub(super) fn shared_singular_face_cycles(v:Value)->Result<Value>{
    let explicit=v.get("targetFace").is_some() || v.get("opposingFaces").is_some();
    let mut keys=vec!["op","target","opposing","toleranceUv"];
    if explicit {keys.extend(["targetFace","opposingFaces"]);}
    if v.get("sewIntersection").is_some(){keys.push("sewIntersection");}
    if v.get("volumeErrorMm3").is_some(){keys.push("volumeErrorMm3");}
    if v.get("opposingSheets").is_some(){keys.push("opposingSheets");}
    require_exact_fields(&v,&keys,"shared singular face cycles")?;
    let target:brep_core::Model=field(&v,"target")?;
    let opposing:brep_core::Model=field(&v,"opposing")?;
    target.validate()?;
    opposing.validate()?;
    let (face_id,ids):(usize,Vec<usize>)=if explicit {
        (field(&v,"targetFace")?,field(&v,"opposingFaces")?)
    } else {brep_core::face_domain::discover_shared_singular_faces(&target,&opposing)?};
    let cycles=brep_core::face_domain::shared_singular_face_cycles(&target,face_id,&opposing,&ids,field(&v,"toleranceUv")?)?;
    let witnesses=cycles.left_sector_points(Default::default())?;
    let witnesses:Vec<_>=witnesses.into_iter().map(|p|p.map(|q|q.to_string())).collect();
    let tol=field(&v,"toleranceUv")?;
    let policy=closed_solid_policy(tol);
    let target=brep_core::closed_solid::qualify(target,policy)?.into_solid().ok_or_else(||input("Unqualified target material"))?;
    let opposing=brep_core::closed_solid::qualify(opposing,policy)?.into_solid().ok_or_else(||input("Unqualified opposing material"))?;
    use brep_core::closed_solid::{BooleanFaceDisposition,BooleanMaterialOp,BooleanSourceSide};
    let decisions=opposing.projected_plane_sector_dispositions(&target,face_id,&cycles,[0,1],
        BooleanMaterialOp::Intersection,BooleanSourceSide::First,&[[0.,0.,1.],[1.,0.317,0.173],[0.239,1.,0.419]],Default::default())?;
    let selected:Vec<_>=decisions.iter().map(|d|*d==BooleanFaceDisposition::Keep).collect();
    let wires=cycles.selected_pcurve_wires(&selected)?;
    let sheet=brep_core::face_domain::projected_graph_sector_sheet(target.model(),face_id,&cycles,&selected,1_000_000)?;
    let mut result=json!({"targetFace":face_id,"opposingFaces":ids,"sheet":sheet,"intersectionSectors":selected,"projectedIntersectionLoops":wires,"projectedSectorWitnesses":witnesses,
        "cycles":cycles.cycles(),"successor":cycles.successor(),"rotations":cycles.rotations(),"source":v});
    let sew=v.get("sewIntersection").is_some() && field::<bool>(&v,"sewIntersection")?;
    if !sew && v.get("volumeErrorMm3").is_some(){return Err(input("Volume requires a sewn intersection"));}
    if sew || (v.get("opposingSheets").is_some() && field::<bool>(&v,"opposingSheets")?) {
        let sheets=ids.iter().map(|&id|brep_core::face_domain::opposing_singular_sheet(&opposing,id,&target,face_id,tol))
            .collect::<Result<Vec<_>>>()?;
        result["opposingSheets"]=json!(sheets);
        if sew {
            let sewn=brep_core::face_domain::sew_shared_graph_intersection(&target,&opposing,face_id,&ids,sheet,sheets,tol)?;
            if v.get("volumeErrorMm3").is_some(){
                let error:f64=field(&v,"volumeErrorMm3")?;
                if !error.is_finite() || error<=0. {return Err(input("Volume error must be finite and positive"));}
                let mixed=brep_core::mixed_root_model::MixedBrep::from_active_edge_model(&sewn)?;
                let mut flux=Vec::new();
                for i in 0..sewn.shells.len() {
                    let report=mixed.signed_trim_shell_flux(i,tol,brep_core::mixed_root_model::RootBoundaryVolumeLimits{
                        absolute_error:error/(1.+sewn.shells.len() as f64),cells:131072,spans:262144,..Default::default()
                    })?;
                    flux.push(json!({"bounds":report.signed_bounds,"accurate":report.accuracy_proven,"reason":report.reason}));
                }
                result["signedShellFlux"]=json!(flux);
            }
            result["sewnModel"]=json!(sewn);
        }
    }
    Ok(result)
}

pub(super) fn wall_partition(v: Value) -> Result<Value> {
    let mut fields = vec!["op","source","target","toleranceMm"];
    if v.get("oppositeCap").is_some() { fields.push("oppositeCap"); }
    require_exact_fields(&v,&fields,"mixed wall partition")?;
    let opposite = if v.get("oppositeCap").is_some() { field(&v,"oppositeCap")? } else { false };
    let tolerance: f64 = field(&v, "toleranceMm")?;
    mixed_partition_result(&v, opposite, tolerance, 1e-8, None)
}

fn mixed_partition_result(v: &Value, opposite: bool, tolerance: f64, tolerance_uv: f64, volume_error: Option<(f64, MixedMaterial)>) -> Result<Value> {
    use brep_core::{closed_solid, face_cut, mixed_root_model::QualifiedInteriorSsCensus};
    let qualify = |key| -> Result<_> {
        closed_solid::qualify(field(v, key)?, closed_solid_policy(tolerance_uv))?
            .into_solid()
            .ok_or_else(|| input("Wall partition requires closed operands"))
    };
    let solids = [qualify("source")?, qualify("target")?];
    let (faces, owner) = QualifiedInteriorSsCensus::discover_mixed_pair_between(
        [&solids[0], &solids[1]],
        Default::default(),
        64,
    )?;
    let partition = |side: usize| {
        face_cut::mixed_face_contours(solids[side].model(), faces[side], &owner, side, 64)?
            .into_faces_automatic()
    };
    let [a, b] = [partition(0)?, partition(1)?];
    let shell = |side: usize| -> Result<usize> {
        let model = solids[side].model();
        let mut uses = model
            .shells
            .iter()
            .enumerate()
            .filter(|(_, s)| s.faces.iter().any(|f| f.face == faces[side]));
        let (id, _) = uses
            .next()
            .ok_or_else(|| input("Missing wall parent shell"))?;
        if uses.next().is_some() {
            return Err(input("Ambiguous wall parent shell"));
        }
        Ok(id)
    };
    let shells = [shell(0)?,shell(1)?];
    let mut result = json!({"supportFaces":faces});
    let parts = if opposite {
        let rays=[[0.,0.,1.],[1.,0.317,0.173],[0.239,1.,0.419]];
        let assembly=a.join_intersection_walls_to_cap(&b,&solids[0],shells,tolerance,4096,4096,&rays,Default::default())?;
        let trimmed=assembly.trim_opposite_cap(&solids[0],&solids[1],closed_discovery_limits(),100_000)?;
        if let Some((error, material)) = volume_error {
            use face_cut::{MixedShellCurve as C, MixedShellVertex as V};
            let shell = if material==MixedMaterial::Union {
                assembly.sew_union_shell(&b,&trimmed,&solids[1],&rays,Default::default())?
            } else if material==MixedMaterial::Xor {
                assembly.sew_xor_shells(&b,&trimmed,&solids[1],&rays,Default::default())?
            } else if material == MixedMaterial::GraphDifference {
                assembly.sew_source_difference_shell(&b,&trimmed,&solids[1],&rays,Default::default())?
            } else if material == MixedMaterial::SlabDifference {
                assembly.sew_target_difference_shell(&b,&trimmed,&solids[1],&rays,Default::default())?
            } else {
                assembly.sew_intersection_shell(&b,&trimmed,&solids[1],&rays,Default::default())?
            };
            let vertex = |v| match v {
                V::Source(id) => json!({"sourceVertex":id}),
                V::Target(id) => json!({"targetVertex":id}),
                V::Station {wall, opposite} => json!({"wall":wall,"opposite":opposite}),
                V::Oval {opposite,index} => json!({"ovalVertex":index,"opposite":opposite}),
            };
            let faces: Vec<_> = shell.faces.iter().map(|f| {
                let loops: Vec<_> = f.loops.iter().map(|walk| walk.iter().map(|e| {
                    let curve = match e.curve {
                        C::Original {operand,edge} => json!({"operand":operand,"edge":edge}),
                        C::Arc {opposite} => json!({"arc":true,"opposite":opposite}),
                        C::Oval {opposite,index} => json!({"ovalEdge":index,"opposite":opposite}),
                    };
                    json!({"curve":curve,"ends":e.nodes.map(vertex)})
                }).collect::<Vec<_>>()).collect();
                json!({"operand":f.operand,"supportFace":f.face,"loops":loops})
            }).collect();
            result["shell"] = json!({"faces":faces,"edges":shell.edge_count,"vertices":shell.vertex_count});
            if let Some(outer)=shell.union_outer_component {
                let cavities=(0..shell.components.len()).filter(|&i|i!=outer).collect::<Vec<_>>();
                result["shell"]["bodies"]=json!([{"outer":outer,"cavities":cavities}]);
            }
            let volume = if matches!(material,MixedMaterial::Union|MixedMaterial::Xor) {
                result["shell"]["components"] = json!(shell.components);
                assembly.combined_volume_bounds(error,1_000_000,material==MixedMaterial::Xor)?
            } else if material == MixedMaterial::GraphDifference {
                result["shell"]["components"] = json!(shell.components);
                assembly.source_difference_volume_bounds(error,262144)?
            } else if material == MixedMaterial::SlabDifference {
                result["shell"]["components"] = json!(shell.components);
                assembly.target_difference_volume_bounds(error,65_536)?
            } else { assembly.intersection_volume_bounds(error,65_536)? };
            result["volumeBoundsMm3"] = json!(volume);
        }
        let mut oval=Vec::new();
        for e in trimmed.oval.edges() {
            let bounds=e.enclose(Default::default())?;
            oval.push(json!({"uv":bounds.uv,"world":bounds.world,"forward":e.forward()}));
        }
        let outside = volume_error.is_some_and(|(_, material)| matches!(material, MixedMaterial::SlabDifference|MixedMaterial::Union));
        result["oppositeCap"]=json!({"face":assembly.opposite_ports[0].face,
            "retainedRim":trimmed.retained_path ^ usize::from(outside),"holeInRim":trimmed.hole_in_path,
            "retainDisk":trimmed.retain_disk != outside,"reverseHole":trimmed.reverse_hole,"arcEnds":trimmed.wall_ends,"oval":oval});
        assembly.walls
    } else {
        a.neighbouring_wall_partitions(&b,shells,tolerance,4096,4096)?
    };
    let node = |n: face_cut::WallNode| match n {
        face_cut::WallNode::Vertex(id) => json!({"vertex":id}),
        face_cut::WallNode::Crossing(id) => json!({"crossing":id}),
    };
    let walls = parts.map(|p| {
        let crossings: Vec<_> = p.stations.crossings.iter().map(|x|json!({"edges":x.edges,"parameters":x.parameters})).collect();
        let loops = p.loops.map(|walk| walk.into_iter().map(|e|
            json!({"operand":e.operand,"edge":e.edge,"reversed":e.reversed,"nodes":e.nodes.map(node)})
        ).collect::<Vec<_>>());
        json!({"face":p.target_face,"branchStation":p.branch_station,"insideSourceFace":p.inside_source_face,
            "crossings":crossings,"loops":loops})
    });
    result["walls"]=json!(walls);
    Ok(result)
}

#[path = "section_boolean.rs"]
mod section_transport;
pub(super) use section_transport::section_boolean;

/// Rebuild an authored cycle from its original span charts, then cut and measure
/// the bounded face. Chart proposals are verified by the native SS solver.
pub(super) fn split_crossed_hole(v: Value) -> Result<Value> {
    use brep_core::{closed_solid, mixed_root_model as mixed};
    use nurbs_core::ss_intersection as ss;
    use std::sync::Arc;

    let model: brep_core::Model = field(&v, "model")?;
    let face_id: usize = field(&v, "face")?;
    let opposing = field(&v, "opposingSurface")?;
    let tolerance: f64 = field(&v, "toleranceUv")?;
    let seed = field(&v, "seedUv")?;
    let mut volume = mixed::RootBoundaryVolumeLimits::default();
    volume.axis = field(&v, "volumeAxis")?;
    volume.origin = field(&v, "volumeOrigin")?;
    volume.absolute_error = field(&v, "volumeError")?;
    volume.arc_subdivisions = 32;
    volume.winding_queries = 4096;
    if tolerance <= 0. || !tolerance.is_finite() || volume.axis > 2 || !volume.origin.is_finite()
        || !volume.absolute_error.is_finite() || volume.absolute_error <= 0. {
        return Err(input("Invalid trim measurement policy"));
    }
    let charts = v["charts"].as_array().ok_or_else(|| input("Expected ordered SS charts"))?;
    if !(1..=192).contains(&charts.len()) { return Err(input("Invalid SS chart count")); }
    let solid = closed_solid::qualify(model, closed_solid_policy(tolerance))?.into_solid()
        .ok_or_else(|| input("Crossed-hole trim requires a qualified closed solid"))?;
    let face = solid.model().faces.get(face_id).ok_or_else(|| input("Missing trim face"))?;
    let source = ss::FiberSources::new(&face.surface, &opposing)?;
    let mut curves = Vec::new();
    let mut points = Vec::new();
    for chart in charts {
        let axis = match field::<usize>(chart, "axis")? {
            0 => ss::FiberAxis::FirstU, 1 => ss::FiberAxis::FirstV,
            2 => ss::FiberAxis::SecondU, 3 => ss::FiberAxis::SecondV,
            _ => return Err(input("Invalid chart axis")),
        };
        let ideal = ss::qualify_original_ss_ideal(&source, field(chart, "spans")?, Default::default())?;
        let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default())?;
        let system = ss::qualify_ss_deflated_system(&basis, Default::default())?;
        let graph = ss::qualify_deflated_ss_fiber(&system, field(chart, "domain")?, axis, Default::default())?
            .into_fiber().ok_or_else(|| input("Could not certify the proposed SS chart"))?;
        let curve = Arc::new(ss::OriginalSsRootCurve::from_deflated(graph));
        points.push(Arc::new(ss::OriginalSsRootPoint::new(curve.clone(), field(chart, "start")?)?));
        curves.push(curve);
    }
    let mut edges = Vec::new();
    for (i, curve) in curves.iter().enumerate() {
        let bind = |j: usize| ss::bind_original_ss_port(points[j].clone(), curve.clone(), [0;4], Default::default());
        edges.push(ss::OriginalSsRootEdge::new(bind(i)?, bind((i+1) % curves.len())?)?);
    }
    let wire = ss::OriginalSsRootWire::new(edges)?;
    let cut = mixed::split_contour_crossing_iso_hole(&solid, face_id, &wire, 0, seed, Default::default())?;
    let mut measured = Vec::new();
    for &id in cut.inside_faces() {
        let flux = cut.model.signed_trim_face_flux(id, tolerance, volume)?;
        if !flux.accuracy_proven { return Err(input("Trim face flux accuracy is unresolved")); }
        measured.push(json!({"face":id, "signedFluxBounds":flux.signed_bounds}));
    }
    let topology = cut.model.topology();
    Ok(json!({"insideFaces":measured, "faceCount":topology.faces.len(),
        "boundaryEdges":topology.boundary_edges().len(), "eulerCharacteristic":topology.euler_characteristic()}))
}
