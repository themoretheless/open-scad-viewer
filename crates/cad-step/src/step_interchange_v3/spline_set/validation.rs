use super::*;

pub(super) fn preflight(
    g: &BTreeMap<usize, Entity>,
    id: usize,
    wire: bool,
    remaining: &mut usize,
) -> Result<()> {
    let parts = components(g, id)?;
    let (kind, knots, i) = if wire {
        ("B_SPLINE_CURVE", "B_SPLINE_CURVE_WITH_KNOTS", 1)
    } else {
        ("B_SPLINE_SURFACE", "B_SPLINE_SURFACE_WITH_KNOTS", 2)
    };
    let k = component(&parts, knots)
        .ok_or_else(|| refuse("Expected a B-spline with explicit knots"))?;
    let simple = parts.len() == 1;
    check_composition(&parts, wire)?;
    let base = if simple {
        k
    } else {
        component(&parts, kind).ok_or_else(|| refuse("Missing B-spline component"))?
    };
    let grid = base
        .get(i + usize::from(simple))
        .ok_or_else(|| refuse("Missing B-spline control points"))?;
    let rows = list(grid, "spline control points")?;
    let form_index = i + usize::from(simple) + 1;
    if !matches!(base.get(form_index), Some(Value::Enum(_)))
        || !matches!(base.get(form_index+if wire{2}else{3}),Some(Value::Enum(e)) if matches!(e.as_str(),"T"|"F"|"U"))
        || !matches!(k.last(),Some(Value::Enum(e)) if matches!(e.as_str(),"UNSPECIFIED"|"UNIFORM_KNOTS"|"QUASI_UNIFORM_KNOTS"|"PIECEWISE_BEZIER_KNOTS"))
    {
        return Err(refuse(
            "Malformed B-spline form, self-intersection flag or knot specification",
        ));
    }
    if !(2..=256).contains(&rows.len()) {
        return Err(refuse("Expected 2 to 256 B-spline rows"));
    }
    let count = if wire {
        rows.len()
    } else {
        rows.iter().try_fold(0usize, |n, r| {
            let width = list(r, "surface row")?.len();
            if !(2..=256).contains(&width) {
                return Err(refuse("Expected 2 to 256 B-spline columns"));
            }
            Ok::<_, Error>(n + width)
        })?
    };
    *remaining = remaining
        .checked_sub(count)
        .ok_or_else(|| refuse("Exceeded spline set control budget"))?;
    let axes = if wire { 1 } else { 2 };
    let offset = if simple { if wire { 6 } else { 8 } } else { 0 };
    for a in 0..axes {
        let mult = ints(
            k.get(offset + a)
                .ok_or_else(|| refuse("Missing multiplicities"))?,
            "spline multiplicities",
        )?;
        let knots = values(
            k.get(offset + a + axes)
                .ok_or_else(|| refuse("Missing knots"))?,
            "spline knots",
        )?;
        if mult.contains(&0) || knots.windows(2).any(|w| w[0] >= w[1]) {
            return Err(refuse(
                "Knots must increase strictly with positive multiplicities",
            ));
        }
    }
    Ok(())
}

pub(super) fn preflight_wire_curve(
    g: &BTreeMap<usize, Entity>,
    id: usize,
    wire: bool,
    remaining: &mut usize,
) -> Result<()> {
    let entity = g.get(&id).ok_or_else(|| refuse("Missing wireframe curve entity"))?;
    let (kind, args) = match &entity.value {
        Value::Call(kind, args) => (kind.as_str(), args.as_slice()),
        Value::List(_) => return preflight(g, id, wire, remaining),
        _ => return Err(refuse("Wireframe curve member is not an entity call")),
    };
    match kind {
        "TRIMMED_CURVE" => {
            if args.len() != 6 {
                return Err(refuse("TRIMMED_CURVE argument count mismatch"));
            }
            preflight_wire_curve(g, one_ref(&args[1], "TRIMMED_CURVE basis")?, true, remaining)
        }
        "CIRCLE" | "ELLIPSE" | "LINE" => {
            let expected = match kind {
                "CIRCLE" => 3,
                "ELLIPSE" => 4,
                _ => 3,
            };
            if args.len() != expected {
                return Err(refuse(format!("{kind} argument count mismatch")));
            }
            *remaining = remaining
                .checked_sub(1)
                .ok_or_else(|| refuse("Exceeded spline set control budget"))?;
            Ok(())
        }
        _ => preflight(g, id, true, remaining),
    }
}

fn check_composition(parts: &[(&str, &[Value])], wire: bool) -> Result<()> {
    if parts.len() == 1 {
        string_value(
            parts[0]
                .1
                .first()
                .ok_or_else(|| refuse("Missing spline name"))?,
            "spline name",
        )?;
        return Ok(());
    }
    // Every partial type must occur exactly once. In particular an extra
    // knot component cannot override the grid that was checked for size.
    let required = if wire {
        [
            ("BOUNDED_CURVE", 0),
            ("B_SPLINE_CURVE", 5),
            ("B_SPLINE_CURVE_WITH_KNOTS", 3),
            ("CURVE", 0),
            ("RATIONAL_B_SPLINE_CURVE", 1),
        ]
    } else {
        [
            ("BOUNDED_SURFACE", 0),
            ("B_SPLINE_SURFACE", 7),
            ("B_SPLINE_SURFACE_WITH_KNOTS", 5),
            ("SURFACE", 0),
            ("RATIONAL_B_SPLINE_SURFACE", 1),
        ]
    };
    if parts.len() != 7
        || !matches!(
            component(parts, "REPRESENTATION_ITEM"),
            Some([Value::String(_)])
        )
        || !matches!(component(parts, "GEOMETRIC_REPRESENTATION_ITEM"), Some([]))
        || required
            .into_iter()
            .any(|(ty, k)| component(parts, ty).is_none_or(|args| args.len() != k))
    {
        return Err(refuse(
            "Incomplete or conflicting rational B-spline components",
        ));
    }
    Ok(())
}

pub(super) fn validate_representation(
    g: &BTreeMap<usize, Entity>,
    root: usize,
    args: &[Value],
) -> Result<()> {
    string_value(&args[0], "representation name")?;
    let context = components(g, one_ref(&args[2], "spline representation context")?)?;
    if !matches!(
        component(&context, "GEOMETRIC_REPRESENTATION_CONTEXT"),
        Some([Value::Integer(3)])
    ) || component(&context, "GLOBAL_UNIT_ASSIGNED_CONTEXT").is_none()
    {
        return Err(refuse(
            "Required a 3D spline context with assigned length unit",
        ));
    }
    let mut product = false;
    for &id in g.keys() {
        if id == root {
            continue;
        }
        for (kind, v) in components(g, id)? {
            if kind == "SHAPE_DEFINITION_REPRESENTATION" {
                if product || v.len() != 2 || one_ref(&v[1], "product shape")? != root {
                    return Err(refuse("Expected only one STEP spline product"));
                }
                product = true;
                let (t, _) = call(g, one_ref(&v[0], "product definition")?)?;
                if t != "PRODUCT_DEFINITION_SHAPE" {
                    return Err(refuse("Missing product definition shape"));
                }
            }
            if kind.ends_with("SHAPE_REPRESENTATION")
                || matches!(
                    kind,
                    "REPRESENTATION_RELATIONSHIP"
                        | "SHAPE_REPRESENTATION_RELATIONSHIP"
                        | "REPRESENTATION_MAP"
                        | "MAPPED_ITEM"
                        | "NEXT_ASSEMBLY_USAGE_OCCURRENCE"
                        | "MANIFOLD_SOLID_BREP"
                        | "BREP_WITH_VOIDS"
                        | "SHELL_BASED_SURFACE_MODEL"
                        | "FACETED_BREP"
                        | "TESSELLATED_SOLID"
                        | "TESSELLATED_SHELL"
                        | "ADVANCED_FACE"
                        | "FACE_SURFACE"
                )
            {
                return Err(refuse(
                    "Mixed geometry, linked representations and assemblies need a topology-aware STEP import",
                ));
            }
        }
    }
    Ok(())
}

// A declared closed clamped seam must actually close. The continuous
// difference between two positive, equal-basis, equal-weight splines is
// bounded by the maximum distance of corresponding Euclidean poles.
fn matches_at(a: &[f64], b: &[f64], tol: f64) -> bool {
    a.iter().zip(b).fold(0.0_f64, |d, (x, y)| d.hypot(x - y)) <= tol
}
pub(in crate::step_interchange_v3) fn check_seam(c: &Curve, tol: f64) -> Result<()> {
    let v = &c.control_points;
    if !matches_at(&v[0], &v[v.len() - 1], tol) {
        return Err(refuse(
            "Clamped curve declared closed has separated endpoints",
        ));
    }
    Ok(())
}
pub(in crate::step_interchange_v3) fn check_seams(
    s: &Surface,
    u: bool,
    v: bool,
    tol: f64,
) -> Result<()> {
    let (du, dv) = limits(s);
    for (axis, closed, [a, b]) in [(Axis::U, u, du), (Axis::V, v, dv)] {
        if !closed {
            continue;
        }
        let start = s.iso(axis, a)?;
        let end = s.iso(axis, b)?;
        if start.weights != end.weights
            || !start
                .control_points
                .iter()
                .zip(&end.control_points)
                .all(|(x, y)| matches_at(x, y, tol))
        {
            return Err(refuse(
                "Cannot confirm declared closed clamped surface boundary",
            ));
        }
    }
    Ok(())
}
