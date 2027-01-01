//! STEP angles belong to the local representation context. NURBS knots
//! retain their authored coordinates. Only named analytic charts use this
//! conversion between angle, length and rational quarter-circle parameters.
use super::*;
use crate::step_part21::refs;
use std::borrow::Cow;
use std::f64::consts::FRAC_PI_2;

fn unit(entities: &BTreeMap<usize, Entity>, id: usize, depth: usize) -> Result<f64> {
    if depth > 8 {
        return Err(refuse("STEP angular unit conversion chain is too deep"));
    }
    let parts = components(entities, id)?;
    if let Some([prefix, Value::Enum(name)]) = component(&parts, "SI_UNIT")
        && name == "RADIAN"
    {
        return match prefix {
            Value::Omitted => Ok(1.),
            Value::Enum(v) => match v.as_str() {
                "MILLI" => Ok(1e-3),
                "MICRO" => Ok(1e-6),
                "NANO" => Ok(1e-9),
                _ => Err(refuse("Unsupported SI plane angle prefix")),
            },
            _ => Err(refuse("Invalid SI plane angle prefix")),
        };
    }
    let Some(args) = component(&parts, "CONVERSION_BASED_UNIT") else {
        return Err(refuse("Expected a STEP plane angle unit"));
    };
    let id = one_ref(
        args.last()
            .ok_or_else(|| refuse("Missing angle conversion"))?,
        "Angle conversion",
    )?;
    let (kind, [value, u]) = call(entities, id)? else {
        return Err(refuse("Invalid STEP angle conversion"));
    };
    if !matches!(kind, "PLANE_ANGLE_MEASURE_WITH_UNIT" | "MEASURE_WITH_UNIT") {
        return Err(refuse("Expected an angle measure with unit"));
    }
    let factor = match value {
        Value::Call(name, args) if name == "PLANE_ANGLE_MEASURE" && args.len() == 1 => {
            number(&args[0], "STEP plane angle factor")?
        }
        _ => number(value, "STEP angle conversion factor")?,
    };
    let scale = factor * unit(entities, one_ref(u, "Angle basis unit")?, depth + 1)?;
    if !scale.is_finite() || scale <= 0. {
        return Err(refuse("Invalid STEP plane angle scale"));
    }
    Ok(scale)
}

pub(super) fn angle(entities: &BTreeMap<usize, Entity>, linked: &BTreeSet<usize>) -> Result<f64> {
    let mut ids = Vec::new();
    for &id in linked {
        // Unit contexts may be simple entities or partial complex components.
        let mut visit = |part: &Value| {
            if let Value::Call(name, args) = part
                && name == "GLOBAL_UNIT_ASSIGNED_CONTEXT"
            {
                for a in args {
                    refs(a, &mut ids)
                }
            }
        };
        match &entities[&id].value {
            Value::List(parts) => parts.iter().for_each(visit),
            v => visit(v),
        }
    }
    let mut value = None;
    for id in ids {
        let parts = components(entities, id)?;
        if component(&parts, "PLANE_ANGLE_UNIT").is_none()
            && !matches!(component(&parts,"SI_UNIT"),Some([_,Value::Enum(s)]) if s=="RADIAN")
        {
            continue;
        }
        let a = unit(entities, id, 0)?;
        if value.replace(a).is_some_and(|v| v != a) {
            return Err(refuse("Conflicting STEP plane angle units"));
        }
    }
    Ok(value.unwrap_or(1.))
}

/// Normalise dimensional parameters before the shared analytic reader.
/// Keep the original document and ids intact for provenance and V10 replay.
pub(super) fn normalize<'a>(
    entities: &'a BTreeMap<usize, Entity>,
    roots: &[usize],
    angle: f64,
) -> Result<Cow<'a, BTreeMap<usize, Entity>>> {
    let mut adjusted = Cow::Borrowed(entities);
    if angle == 1. {
        return Ok(adjusted);
    }
    let convert = |value: &mut Value| -> Result<()> {
        let x = number(value, "STEP angular parameter")? * angle;
        if !x.is_finite() {
            return Err(refuse("Nonfinite angular conversion"));
        }
        *value = Value::Number(x);
        Ok(())
    };
    let linked = reachable(entities, roots)?;
    for &id in &linked {
        let Value::Call(ty, args) = &entities[&id].value else {
            continue;
        };
        let conic = ty == "TRIMMED_CURVE"
            && args.len() == 6
            && matches!(
                call(entities, one_ref(&args[1], "TRIMMED_CURVE basis")?)?.0,
                "CIRCLE" | "ELLIPSE"
            );
        if !conic && !(ty == "CONICAL_SURFACE" && args.len() == 4) {
            continue;
        }
        // A product can contain thousands of instances. Copy only this
        // root's reachable subgraph, once, if a conversion is necessary.
        if matches!(&adjusted, Cow::Borrowed(_)) {
            adjusted = Cow::Owned(linked.iter().map(|&j| (j, entities[&j].clone())).collect());
        }
        let target = adjusted
            .to_mut()
            .get_mut(&id)
            .ok_or_else(|| refuse("Missing STEP carrier"))?;
        let Value::Call(_, a) = &mut target.value else {
            return Err(refuse("Invalid STEP carrier"));
        };
        if !conic {
            convert(&mut a[3])?;
            continue;
        }
        for selector in &mut a[2..=3] {
            if let Value::List(items) = selector {
                for v in items {
                    match v {
                        Value::Number(_) | Value::Integer(_) => convert(v)?,
                        Value::Call(n, values) if n == "PARAMETER_VALUE" && values.len() == 1 => {
                            convert(&mut values[0])?
                        }
                        _ => (),
                    }
                }
            }
        }
    }
    Ok(adjusted)
}

pub(super) fn parameter_item(entities: &BTreeMap<usize, Entity>, rep: usize) -> Result<usize> {
    let ("DEFINITIONAL_REPRESENTATION", [_, Value::List(items), context]) = call(entities, rep)?
    else {
        return Err(refuse(
            "AP242 PCURVE reference_to_curve must be a DEFINITIONAL_REPRESENTATION",
        ));
    };
    let [item] = items.as_slice() else {
        return Err(refuse(
            "PCURVE definitional representation must contain one curve",
        ));
    };
    let parts = components(entities, one_ref(context, "STEP parameter context")?)?;
    let Some(args) = component(&parts, "GEOMETRIC_REPRESENTATION_CONTEXT") else {
        return Err(refuse("STEP PCURVE needs a 2D geometric context"));
    };
    if !matches!(args,[v] | [_,_,v] if usize_value(v,"STEP parameter dimension")?==2) {
        return Err(refuse("STEP PCURVE requires a two-dimensional chart"));
    }
    one_ref(item, "STEP parameter curve")
}

// If theta is measured from the start of the quadrant, the Bézier
// parameter is sin(theta/2) / (sin(theta/2)+sin((pi/2-theta)/2)).
pub(super) fn rational_angle(theta: f64) -> Result<f64> {
    if !theta.is_finite() || theta.abs() > 8. * std::f64::consts::TAU {
        return Err(refuse("STEP angular chart exceeds its bounded range"));
    }
    let origin = (theta / FRAC_PI_2).floor() * FRAC_PI_2;
    let t = theta - origin;
    if t == 0. || t == FRAC_PI_2 / 2. {
        return Ok(theta);
    }
    let a = (t / 2.).sin();
    let b = ((FRAC_PI_2 - t) / 2.).sin();
    Ok(origin + FRAC_PI_2 * (a / (a + b)))
}

/// Straight isoparametric paths stay straight as sets, including paths
/// crossing quadrant seams. Oblique angle traces need a nonlinear pullback
/// and must never be interpreted as affine rational-chart coordinates.
pub(super) fn chart(
    entities: &BTreeMap<usize, Entity>,
    surface: usize,
    mut c: Curve,
    length: f64,
    angle: f64,
) -> Result<Curve> {
    let parts = components(entities, surface)?;
    let plane = component(&parts, "PLANE").is_some();
    let double = component(&parts, "SPHERICAL_SURFACE").is_some()
        || component(&parts, "TOROIDAL_SURFACE").is_some();
    let angular = double
        || component(&parts, "CYLINDRICAL_SURFACE").is_some()
        || component(&parts, "CONICAL_SURFACE").is_some();
    if !plane && !angular {
        return Ok(c);
    }
    c.validate()?;
    if c.control_points.iter().any(|p| p.len() != 2) {
        return Err(refuse("Expected 2D parameter curve"));
    }
    if angular
        && (c.degree != 1
            || c.control_points
                .windows(2)
                .any(|w| w[0][0] != w[1][0] && w[0][1] != w[1][1]))
    {
        return Err(refuse(
            "Non-isoparametric STEP angular trim requires a nonlinear chart map",
        ));
    }
    for p in &mut c.control_points {
        p[0] = if angular {
            rational_angle(p[0] * angle)?
        } else {
            p[0] * length
        };
        p[1] = if double {
            rational_angle(p[1] * angle)?
        } else {
            p[1] * length
        };
    }
    c.validate()?;
    Ok(c)
}

/// A cone defined on an arbitrary, very long reference interval may have
/// a spurious interior apex far outside the face. Use the actual bounded
/// axial extent of the trim hull, and `tip` when the face runs on to it. Coordinates remain in the same chart.
pub(super) fn finite_generator<'a>(
    entities: &BTreeMap<usize, Entity>,
    basis: usize,
    scale: f64,
    surface: &mut Surface,
    curves: impl Iterator<Item = &'a Curve>,
    tip: Option<f64>,
) -> Result<()> {
    let parts = components(entities, basis)?;
    // Imported PLANE is unbounded. A fixed million-unit construction
    // window overwhelms the volume conditioning and modelling tolerances
    // of small parts. Positive rational weights bound each *whole* trim
    // by its control hull. Keep the original physical UV coordinates.
    if let [("PLANE", [_, placement])] = parts.as_slice() {
        let (origin, x, y) = axis2(entities, one_ref(placement, "Plane placement")?, 3, scale)?;
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for c in curves {
            for p in &c.control_points {
                let [u, v] = p.as_slice() else {
                    return Err(refuse("A STEP plane requires two trim coordinates"));
                };
                for (j, &a) in [u, v].into_iter().enumerate() {
                    lo[j] = lo[j].min(a);
                    hi[j] = hi[j].max(a);
                }
            }
        }
        if !(lo[0] < hi[0] && lo[1] < hi[1]) {
            return Err(refuse("Empty STEP plane trim extent"));
        }
        surface.knots_u = vec![lo[0], lo[0], hi[0], hi[0]];
        surface.knots_v = vec![lo[1], lo[1], hi[1], hi[1]];
        surface.control_points = [lo[0], hi[0]]
            .into_iter()
            .map(|u| {
                [lo[1], hi[1]]
                    .into_iter()
                    .map(|v| (0..3).map(|k| origin[k] + u * x[k] + v * y[k]).collect())
                    .collect()
            })
            .collect();
        surface.validate()?;
        return Ok(());
    }
    let [(ty @ ("CYLINDRICAL_SURFACE" | "CONICAL_SURFACE" | "SURFACE_OF_LINEAR_EXTRUSION"), args)] = parts.as_slice() else {
        return Ok(());
    };
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for c in curves {
        for p in &c.control_points {
            let y = *p
                .get(1)
                .ok_or_else(|| refuse("Expected two-dimensional axial trim"))?;
            lo = lo.min(y);
            hi = hi.max(y);
        }
    }
    if let Some(tip) = tip {
        lo = lo.min(tip);
        hi = hi.max(tip);
    }
    if !(lo.is_finite() && hi.is_finite() && lo < hi) {
        return Err(refuse("Empty STEP axial trim extent"));
    }
    *surface = if *ty == "SURFACE_OF_LINEAR_EXTRUSION" {
        swept::Swept::read(entities, ty, args, scale)?.surface([lo, hi])?
    } else {
        analytic_surface_limits(entities, ty, args, scale, [lo, hi])?
    };
    Ok(())
}
