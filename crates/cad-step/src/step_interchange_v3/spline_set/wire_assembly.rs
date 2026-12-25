//! Wireframe product assemblies carry several bounded curve representations.
//! Occurrences are admitted only when their placements are identity, so the
//! authored curve coordinates and the returned millimetre scale stay exact.
use super::*;

fn identity_frame(a: [[f64; 4]; 4], b: [[f64; 4]; 4]) -> bool {
    (0..4).all(|row| (0..4).all(|column| (a[row][column] - b[row][column]).abs() <= 1e-9))
}

fn check_identity_placements(g: &BTreeMap<usize, Entity>, scale: f64) -> Result<()> {
    for entity in g.values() {
        let (kind, args) = match &entity.value {
            Value::Call(kind, args) => (kind.as_str(), args.as_slice()),
            Value::List(parts) => {
                for part in parts {
                    if let Value::Call(kind, _args) = part
                        && matches!(kind.as_str(), "CARTESIAN_TRANSFORMATION_OPERATOR_3D" | "MAPPED_ITEM")
                    {
                        return Err(refuse(
                            "Wireframe assembly placement operator is not an identity item-defined transform",
                        ));
                    }
                }
                continue;
            }
            _ => continue,
        };
        if kind == "CARTESIAN_TRANSFORMATION_OPERATOR_3D" || kind == "MAPPED_ITEM" {
            return Err(refuse(
                "Wireframe assembly placement operator is not an identity item-defined transform",
            ));
        }
        if kind == "ITEM_DEFINED_TRANSFORMATION" {
            if args.len() != 4 {
                return Err(refuse("Malformed ITEM_DEFINED_TRANSFORMATION"));
            }
            let from = one_ref(&args[2], "placement from")?;
            let to = one_ref(&args[3], "placement to")?;
            let a = rigid_frame(g, from, scale)?;
            let b = rigid_frame(g, to, scale)?;
            if !identity_frame(a, b) {
                return Err(refuse(
                    "Wireframe assembly placements must be identity to preserve curve coordinates exactly",
                ));
            }
        }
    }
    Ok(())
}

fn reject_mixed_geometry(g: &BTreeMap<usize, Entity>) -> Result<()> {
    for entity in g.values() {
        let types: Vec<&str> = match &entity.value {
            Value::Call(kind, _) => vec![kind.as_str()],
            Value::List(parts) => parts
                .iter()
                .filter_map(|part| match part {
                    Value::Call(kind, _) => Some(kind.as_str()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        for kind in types {
            if matches!(
                kind,
                "ADVANCED_BREP_SHAPE_REPRESENTATION"
                    | "MANIFOLD_SURFACE_SHAPE_REPRESENTATION"
                    | "GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION"
                    | "SHELL_BASED_SURFACE_MODEL"
                    | "MANIFOLD_SOLID_BREP"
                    | "BREP_WITH_VOIDS"
                    | "FACETED_BREP"
                    | "TESSELLATED_SHAPE_REPRESENTATION"
                    | "TESSELLATED_SOLID"
                    | "TESSELLATED_SHELL"
                    | "ADVANCED_FACE"
                    | "FACE_SURFACE"
            ) {
                return Err(refuse(
                    "Mixed wireframe, sheet and solid STEP representations are not one curve set",
                ));
            }
        }
    }
    Ok(())
}

pub(super) fn import(
    g: BTreeMap<usize, Entity>,
    roots: Vec<usize>,
    protocol: &'static str,
) -> Result<StepSplineExchange> {
    if roots.is_empty() || roots.len() > MAX_ITEMS {
        return Err(refuse("Invalid wireframe representation count"));
    }
    reject_mixed_geometry(&g)?;
    let linked = reachable(&g, &roots)?;
    let (scale, tol) = mesh_context(&g, &linked)?;
    check_identity_placements(&g, scale)?;
    let mut groups = Vec::new();
    for id in &roots {
        let (kind, args) = call(&g, *id)?;
        if kind != WIRE || args.len() != 3 {
            return Err(refuse("Expected one bounded wireframe representation"));
        }
        string_value(&args[0], "representation name")?;
        let context = components(&g, one_ref(&args[2], "wireframe representation context")?)?;
        if !matches!(
            component(&context, "GEOMETRIC_REPRESENTATION_CONTEXT"),
            Some([Value::Integer(3)])
        ) || component(&context, "GLOBAL_UNIT_ASSIGNED_CONTEXT").is_none()
        {
            return Err(refuse(
                "Required a 3D wireframe context with assigned length unit",
            ));
        }
        let mut group = None;
        for item in list(&args[1], "shape items")? {
            let index = one_ref(item, "shape item")?;
            let (ty, _) = call(&g, index)?;
            if ty == "AXIS2_PLACEMENT_3D" {
                axis2(&g, index, 3, scale)?;
                continue;
            }
            let (ty, values) = call(&g, index)?;
            if ty != "GEOMETRIC_CURVE_SET" || values.len() != 2 || name(values).is_none() || group.is_some()
            {
                return Err(refuse(
                    "Expected one geometric curve set without mapped or solid items",
                ));
            }
            group = Some(list(&values[1], "geometric set elements")?);
        }
        groups.push(group.ok_or_else(|| refuse("Missing geometric curve set"))?);
    }
    let mut used = BTreeSet::new();
    let mut curves = Vec::new();
    let mut remaining = MAX_POLES;
    for group in groups {
        if !(1..=MAX_ITEMS).contains(&group.len()) {
            return Err(refuse("Invalid geometric curve set size"));
        }
        for item in group {
            let index = one_ref(item, "geometric set member")?;
            if !used.insert(index) {
                return Err(refuse("A STEP set cannot repeat the same instance"));
            }
            validation::preflight_wire_curve(&g, index, true, &mut remaining)?;
            curves.push(read_spline_curve(&g, index, 3, scale, false, Some(tol.unwrap_or(0.)))?);
        }
    }
    let geometry = StepSplineSet::Curves(curves);
    geometry.check()?;
    Ok(StepSplineExchange {
        geometry,
        basis_windows: Vec::new(),
        millimetres_per_unit: scale,
        uncertainty_mm: tol,
        protocol,
    })
}
