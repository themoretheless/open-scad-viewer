//! A complete graph census retains branch incidence, singular vertices,
//! exact source multiplicities and bounds on both native UV lifts.
use bridge_codec::{Result, Value, field, json};
use nurbs_core::ss_intersection::{self as ss, QuadraticGraphSSKind as Kind};

fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Empty => "empty",
        Kind::ClosedEllipse => "closedEllipse",
        Kind::IsolatedTangentPoint => "isolatedTangentPoint",
        Kind::IsolatedBoundaryPoint => "isolatedBoundaryPoint",
        Kind::TransverseLine => "transverseLine",
        Kind::TangentDoubleLine => "tangentDoubleLine",
        Kind::CrossingLines => "crossingLines",
        Kind::ParallelLineFactors => "parallelLineFactors",
        Kind::CoincidentPatch => "coincidentPatch",
    }
}
pub(super) fn section(v: &Value) -> Result<Value> {
    let sources = ss::FiberSources::new(&field(v, "first")?, &field(v, "second")?)?;
    let limit = ss::QuadraticGraphSSLimits {
        max_operations: field(v, "maxClassificationWork")?,
    };
    let tolerance = ss::GraphCurveTolerances {
        world: field(v, "toleranceMm")?,
        uv: field(v, "parameterTolerance")?,
    };
    let build = ss::GraphCurveBuildLimits {
        max_operations: field(v, "maxCurveWork")?,
    };
    let original = match ss::qualify_quadratic_graph_ss(&sources, limit) {
        Ok(original) => original,
        Err(original_error) => {
            let conic = ss::qualify_open_graph_conic(
                sources.first(),
                sources.second(),
                tolerance,
                limit,
                build,
            )
            .map_err(|error| {
                if error.code == "NURBS_RESOURCE_LIMIT" {
                    error
                } else {
                    original_error
                }
            })?;
            let vertices=conic.vertices.iter().map(|v|json!({
                "point":v.world, "uv":v.native_uv, "singular":false, "worldErrorMm":v.world_error_upper,
                "uvError":v.uv_error_upper,"liftErrorMm":v.lift_agreement_upper
            })).collect::<Vec<_>>();
            let edges=conic.edges.iter().zip(&conic.endpoints).map(|(e,ends)|json!({
                "vertices":ends, "multiplicity":1, "curve":e.world,"pcurves":e.pcurves,
                "worldErrorMm":e.world_error_upper, "uvError":e.uv_error_upper,"liftErrorMm":e.lift_agreement_upper
            })).collect::<Vec<_>>();
            let branches = conic
                .branches
                .iter()
                .map(|b| json!({"edges":b.edges,"closed":false}))
                .collect::<Vec<_>>();
            return Ok(
                json!({"kind":"openConic","coversBothDomains":true,"vertices":vertices,"edges":edges,
                "branches":branches, "classificationWork":conic.classification_work,"curveWork":conic.curve_work,
                "permitsTopologyChange":false}),
            );
        }
    };
    let curves = original.construct_graph_curves_with_dyadic_proposals(tolerance, build)?;
    let vertices=curves.vertices().iter().map(|v|{
        json!({"point":v.world,"uv":v.native_uv,"singular":original.vertices()[v.original_vertex].singular,
            "worldErrorMm":v.world_error_upper,"uvError":v.uv_error_upper,
            "liftErrorMm":v.lift_agreement_upper})
    }).collect::<Vec<_>>();
    let edges = curves
        .edges()
        .iter()
        .map(|e| {
            let edge = &original.edges()[e.original_edge];
            json!({"vertices":edge.vertices, "multiplicity":edge.multiplicity,
            "curve":e.world, "pcurves":e.pcurves,"worldErrorMm":e.world_error_upper,
            "uvError":e.uv_error_upper,"liftErrorMm":e.lift_agreement_upper})
        })
        .collect::<Vec<_>>();
    let branches = original
        .branches()
        .iter()
        .map(|b| json!({"edges":b.edges,"closed":b.closed}))
        .collect::<Vec<_>>();
    Ok(
        json!({"kind":name(original.kind()),"coversBothDomains":original.covers_entire_surfaces(),
        "vertices":vertices,"edges":edges,"branches":branches,
        "classificationWork":original.operations(),"curveWork":curves.operations(),"permitsTopologyChange":false}),
    )
}

pub(super) fn clearance(v: &Value) -> Result<Value> {
    let minimum: f64 = field(v, "clearanceMm")?;
    let cells = ss::prove_polynomial_graph_clearance(
        &field(v, "lower")?,
        &field(v, "upper")?,
        minimum,
        ss::GraphOrderLimits {
            max_cells: field(v, "maxCells")?,
            max_depth: field(v, "maxDepth")?,
        },
    )?;
    Ok(json!({"minimumMm":minimum,"cells":cells,"coversLowerDomain":true}))
}

fn column(v: &Value) -> Result<brep_core::Model> {
    brep_core::graph_columns::make_column(
        field(v, "roof")?,
        field(v, "floorMm")?,
        field(v, "toleranceMm")?,
    )
}

pub(super) fn solid(v: &Value) -> Result<Value> {
    Ok(json!({"model":column(v)?}))
}

fn operand(v: &mut Value, key: &str) -> Result<brep_core::Model> {
    if v[key].get("roof").is_some() {
        bridge_codec::require_exact_fields(
            &v[key],
            &["roof", "floorMm", "toleranceMm"],
            "graph column",
        )?;
        column(&v[key])
    } else {
        bridge_codec::take_field(v, key)
    }
}

fn combine(
    first: &brep_core::Model,
    second: &brep_core::Model,
    operation: &str,
) -> Result<brep_core::Model> {
    use brep_core::graph_columns::{GraphBooleanOperation as Op, column_boolean, column_xor};
    let op = match operation {
        "union" => Op::Union,
        "intersection" => Op::Intersection,
        "difference" => Op::Difference { minuend: 0 },
        "xor" => return column_xor(first, second),
        _ => {
            return Err(bridge_codec::input(
                "Choose union, intersection, difference or xor",
            ));
        }
    };
    column_boolean(first, second, op)
}
pub(super) fn boolean(mut v: Value) -> Result<Value> {
    let first = operand(&mut v, "first")?;
    let second = operand(&mut v, "second")?;
    let op: String = field(&v, "operation")?;
    Ok(json!({"model":combine(&first,&second,&op)?}))
}

/// Reconstruct the result from its full retained operands. A serialized
/// result or topology identifier alone never authorizes restoration.
pub(super) fn snapshot(mut v: Value) -> Result<Value> {
    use bridge_codec::{input, require_exact_fields, take_field};
    const FORMAT: &str = "brep-graph-boolean/1";
    let (first, second, op, stored): (
        brep_core::Model,
        brep_core::Model,
        String,
        Option<brep_core::Model>,
    ) = match v["action"].as_str() {
        Some("capture") => {
            require_exact_fields(
                &v,
                &["op", "action", "first", "second", "operation"],
                "Graph capture",
            )?;
            (
                operand(&mut v, "first")?,
                operand(&mut v, "second")?,
                field(&v, "operation")?,
                None,
            )
        }
        Some("restore") => {
            require_exact_fields(&v, &["op", "action", "snapshot"], "Graph restore")?;
            let mut doc: Value = take_field(&mut v, "snapshot")?;
            require_exact_fields(
                &doc,
                &["format", "first", "second", "operation", "model"],
                "Graph document",
            )?;
            if doc["format"].as_str() != Some(FORMAT) {
                return Err(input("Unknown graph Boolean document"));
            }
            (
                take_field(&mut doc, "first")?,
                take_field(&mut doc, "second")?,
                field(&doc, "operation")?,
                Some(take_field(&mut doc, "model")?),
            )
        }
        _ => return Err(input("Expected graph capture or restore")),
    };
    let model = combine(&first, &second, &op)?;
    if stored.as_ref().is_some_and(|m| m != &model) {
        return Err(input(
            "Graph Boolean geometry or identities changed on replay",
        ));
    }
    let snapshot =
        json!({"format":FORMAT,"first":first,"second":second,"operation":op,"model":model});
    if snapshot.to_string().len() > 4 * 1024 * 1024 - 1024 {
        return Err(input(
            "Graph Boolean document exceeds replay byte allowance",
        ));
    }
    Ok(json!({"snapshot":snapshot}))
}
