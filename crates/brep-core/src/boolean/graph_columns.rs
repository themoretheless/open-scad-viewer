//! Regularized material between rectangular XY graphs. Recheck each complete
//! input shell before using interval algebra on a common vertical fibre.
pub use crate::graph_body::GraphBooleanOperation;
use crate::graph_body::{
    self, GraphBooleanOperation as Op, Limits, QualifiedGraphBody as Body, error, require,
};
use crate::{Model, Result, ss_face_membership as membership};
use nurbs_core::{ss_intersection as ss, surface::Surface};

fn column(roof: Surface, floor: f64, tolerance: f64) -> Result<Model> {
    let support = ss::qualify_graph_support(&roof, Default::default())?;
    support.prove_above_floor(floor, 4096)?;
    let [_, dx, _, dy] = support.xy_frame();
    graph_body::column_at_coordinate(
        roof,
        2,
        floor,
        dx.is_sign_negative() != dy.is_sign_negative(),
        tolerance,
    )
}

/// Construct and qualify an oriented graph column. The supplied parameter
/// bounds and all poles of the upper carrier are retained.
pub fn make_column(roof: Surface, floor: f64, tolerance: f64) -> Result<Model> {
    let result = column(roof, floor, tolerance)?;
    graph_body::qualify(&result, 0, 1, &Limits::default())?;
    Ok(result)
}

/// This only identifies candidates. Qualification below proves the topology,
/// footprint, support graph, wall material, orientation and volume.
fn faces(model: &Model) -> Option<(usize, usize)> {
    if model.faces.len() != 6 || model.vertices.len() != 8 || model.bodies.len() != 1 {
        return None;
    }
    let z = model
        .vertices
        .iter()
        .map(|v| v.point[2])
        .min_by(f64::total_cmp)?;
    let mut lower = None;
    let mut upper = None;
    for (i, f) in model.faces.iter().enumerate() {
        let poles = f.surface.control_points.iter().flatten();
        if poles.clone().all(|p| p[2] == z) {
            if lower.replace(i).is_some() {
                return None;
            }
        } else if poles.clone().all(|p| p[2] > z) && upper.replace(i).is_some() {
            return None;
        }
    }
    Some((upper?, lower?))
}

fn qualify<'a>(model: &'a Model, limits: &'a Limits) -> Result<Body<'a>> {
    let (top, base) =
        faces(model).ok_or_else(|| error("Need a full graph column with one horizontal floor"))?;
    graph_body::qualify(model, top, base, limits)
}

/// A strict interior column keeps all six original patches on each shell.
/// Bounding boxes cannot prove a vertical gap under a nonplanar roof.
fn contains(outer: &Body<'_>, inner: &Body<'_>, clearance: f64) -> bool {
    let a = outer.footprint();
    let b = inner.footprint();
    if (inner.floor_height() - outer.floor_height()).next_down() <= clearance
        || (0..2).any(|k| {
            (b[k][0] - a[k][0]).next_down() <= clearance
                || (a[k][1] - b[k][1]).next_down() <= clearance
        })
    {
        return false;
    }
    ss::prove_polynomial_graph_clearance(
        inner.equivalences()[inner.roof()].polynomial(),
        outer.equivalences()[outer.roof()].polynomial(),
        clearance,
        Default::default(),
    )
    .is_ok()
}

/// Replay the two whole source-column certificates on isolated outward shells.
/// In particular a saved cavity is never trusted just because it came from CSG.
pub(crate) fn strict_containment(outer: &Model, inner: &Model, clearance: f64) -> bool {
    if faces(outer).is_none() || faces(inner).is_none() {
        return false;
    }
    let limits = Limits::default();
    let (Ok(a), Ok(b)) = (qualify(outer, &limits), qualify(inner, &limits)) else {
        return false;
    };
    contains(&a, &b, clearance)
}

fn overlay(bodies: [&Body<'_>; 2], op: Op) -> Result<Model> {
    let tol = bodies[0].source().tolerance_mm;
    for i in 0..2 {
        let outer = bodies[i];
        let inner = bodies[1 - i];
        if contains(outer, inner, tol) {
            return match op {
                Op::Intersection => Ok(inner.source().clone()),
                Op::Union => Ok(outer.source().clone()),
                Op::Difference { minuend } if minuend == i => {
                    crate::imprint_pipeline::cavity(outer.source(), inner.source(), tol)
                }
                Op::Difference { .. } => Model::empty(tol),
            };
        }
    }
    graph_body::partition::overlay_columns(bodies, op)
}

fn crossing(bodies: [&Body<'_>; 2], op: Op) -> Result<Model> {
    let [a, b] = bodies;
    let sources = ss::FiberSources::new(a.roof_support().source(), b.roof_support().source())?;
    let original = ss::qualify_quadratic_graph_ss(&sources, Default::default())?;
    let curves = original.construct_graph_curves_with_dyadic_proposals(
        ss::GraphCurveTolerances {
            world: a.source().tolerance_mm.min(1e-7),
            uv: 1e-9,
        },
        Default::default(),
    )?;
    let membership = membership::qualify(
        &curves,
        [(a.source(), a.roof()), (b.source(), b.roof())],
        1e-8,
        Default::default(),
    )?;
    let closed = membership::partition_closed_branches(&membership, Default::default())?;
    let sides = membership::qualify_closed_graph_sides(&closed, Default::default())?;
    let material = membership::qualify_closed_graph_material(&sides, bodies, Default::default())?;
    let assembled = membership::assemble_closed_graph_boolean(&material, op, Default::default())?;
    Ok(assembled.model().clone())
}

fn common_floor(bodies: [&Body<'_>; 2], op: Op) -> Result<Model> {
    let ordered =
        match graph_body::nested::nested_graph_column_boolean(bodies, op, Default::default()) {
            Ok(result) => return Ok(result.into_model()),
            Err(e) => e,
        };
    let open = match graph_body::partition::assemble(bodies, op) {
        Ok(result) => return Ok(result),
        Err(e) => e,
    };
    crossing(bodies, op).map_err(|closed| {
        nurbs_core::Error::new(
            "BREP_GRAPH_BOOLEAN_UNPROVED",
            format!(
                "Graph order: {}. Open arrangement: {}. Closed intersection: {}",
                ordered.message, open.message, closed.message,
            ),
        )
    })
}

fn base_piece(body: &Body<'_>, height: f64) -> Result<Model> {
    let mut roof = body.roof_support().source().clone();
    for p in roof.control_points.iter_mut().flatten() {
        p[2] = height;
    }
    column(roof, body.floor_height(), body.source().tolerance_mm)
}

/// On a fibre with heights H₀,H₁ and bases L₀,L₁, the upper Boolean only
/// depends on the two roofs when min(H₀,H₁) > max(L₀,L₁). Changing a floor
/// then preserves the selected roofs. A lower minuend adds one disjoint slab.
fn different_floors(bodies: [&Body<'_>; 2], op: Op, limits: &Limits) -> Result<Model> {
    let [a, b] = bodies;
    let tol = a.source().tolerance_mm;
    let low = usize::from(a.floor_height() > b.floor_height());
    let lo = bodies[low].floor_height();
    let hi = bodies[1 - low].floor_height();
    let lower_roof = bodies[low].roof_support();
    if lower_roof
        .source()
        .control_points
        .iter()
        .flatten()
        .all(|p| p[2] < hi)
    {
        return match op {
            Op::Union => crate::boolean_support::separated_union(a.source(), b.source()),
            Op::Intersection => Model::empty(tol),
            Op::Difference { minuend } => Ok(bodies[minuend].source().clone()),
        };
    }
    lower_roof.prove_above_floor(hi, 4096)?;
    let floor = if op == Op::Union { lo } else { hi };
    let replace = usize::from(a.floor_height() == floor);
    let changed = column(bodies[replace].roof_support().source().clone(), floor, tol)?;
    let new_body = graph_body::qualify(&changed, 0, 1, limits)?;
    let operands = if replace == 0 {
        [&new_body, b]
    } else {
        [a, &new_body]
    };
    let top = common_floor(operands, op)?;
    if let Op::Difference { minuend } = op
        && minuend == low
    {
        let base = base_piece(bodies[low], hi)?;
        if top.is_empty() {
            return Ok(base);
        }
        return crate::boolean_support::separated_union(&base, &top);
    }
    Ok(top)
}

/// Full graph CSG. A crossing branch may authorize a cut only after source
/// membership and material partitioning have both been replayed.
pub fn column_boolean(a: &Model, b: &Model, op: Op) -> Result<Model> {
    a.validate()?;
    b.validate()?;
    if let Op::Difference { minuend } = op {
        require(minuend < 2, "Select graph minuend zero or one")?;
    }
    require(
        a.tolerance_mm == b.tolerance_mm,
        "Graph CSG requires equal model tolerances",
    )?;
    let limits = Limits::default();
    let first = qualify(a, &limits)?;
    let second = qualify(b, &limits)?;
    let bodies = [&first, &second];
    let mut model = if first.footprint() != second.footprint() {
        overlay(bodies, op)?
    } else if first.floor_height() == second.floor_height() {
        common_floor(bodies, op)?
    } else {
        // If a floor crosses the opposite roof, a single replacement
        // floor cannot describe the material. Partition the actual fibres.
        different_floors(bodies, op, &limits)
            .or_else(|_| graph_body::partition::overlay_columns(bodies, op))?
    };
    if !model.is_empty() {
        if &model != a && &model != b {
            model.inherit_topology_ids(&[a, b]);
        }
        model.validate_continuous(100_000)?;
    }
    model.validate()?;
    Ok(model)
}

/// The open material of the two differences is disjoint. Keep coincident
/// cut rims separate so that each boundary remains a manifold shell.
pub fn column_xor(a: &Model, b: &Model) -> Result<Model> {
    let left = column_boolean(a, b, Op::Difference { minuend: 0 })?;
    let right = column_boolean(a, b, Op::Difference { minuend: 1 })?;
    if left.is_empty() {
        return Ok(right);
    }
    if right.is_empty() {
        return Ok(left);
    }
    let result = crate::boolean_support::concatenate_bodies(&left, &right)?;
    result.validate_continuous(200_000)?;
    Ok(result)
}

pub(crate) fn try_columns(a: &Model, b: &Model, operation: &str) -> Option<Model> {
    if a.tolerance_mm != b.tolerance_mm {
        return None;
    }
    // Exclude six-face curved primitives cheaply before source-volume
    // qualification. The two XY rectangles need not coincide.
    for operand in [a, b] {
        let (top, _) = faces(operand)?;
        ss::qualify_graph_support(&operand.faces[top].surface, Default::default()).ok()?;
    }
    if operation == "xor" {
        return column_xor(a, b).ok();
    }

    let op = match operation {
        "union" => Op::Union,
        "intersection" => Op::Intersection,
        "difference" => Op::Difference { minuend: 0 },
        _ => return None,
    };
    column_boolean(a, b, op).ok()
}
