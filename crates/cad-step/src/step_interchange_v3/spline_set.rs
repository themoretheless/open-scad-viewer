//! One bounded wireframe or one collection of rectangular spline patches.
//! The exchange carries parameter domains, not sampled display triangles.
use super::*;
mod validation;
mod wire_assembly;
use nurbs_core::{curve_partition_agreement::verify_source_closure, surface::Axis};
pub(super) use validation::{check_seam, check_seams};
use validation::{preflight, validate_representation};

pub(crate) const WIRE: &str = "GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION";
pub(crate) const SURFACE: &str = "GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION";
const MAX_ITEMS: usize = 256;
const MAX_POLES: usize = 60000;

#[derive(Clone, Debug, PartialEq)]
pub enum StepSplineSet {
    Curves(Vec<Curve>),
    Surfaces(Vec<Surface>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepSplineExchange {
    pub geometry: StepSplineSet,
    /// Directed [u1,u2,v1,v2] in the STEP basis, one per patch. Native knots
    /// use the increasing bounds. The STEP trimmed-surface parameters start
    /// at zero on each axis, so add the lower bound to get a native parameter.
    pub basis_windows: Vec<[f64; 4]>,
    pub millimetres_per_unit: f64,
    pub uncertainty_mm: Option<f64>,
    pub protocol: &'static str,
}

// Closed geometry can also be stored clamped, without wrapped controls or
// translated knots. LOGICAL .U. is deliberately not an assertion of periodicity.
pub(super) fn closure(v: &Value, geometric: bool) -> Result<bool> {
    if geometric && matches!(v,Value::Enum(s) if s=="U") {
        return Ok(false);
    }
    boolean(v, "spline closed flag")
}
pub(super) fn clamped(k: &[f64], p: usize) -> bool {
    (1..=25).contains(&p)
        && k.len() >= 2 * (p + 1)
        && k[0] == k[p]
        && k[k.len() - p - 1] == k[k.len() - 1]
}

/// The two rims of a closed patch are one row of poles, apart by the rounding of the writer.
pub(super) fn close_rounded_seams(s: &mut Surface) {
    const ROUNDING_MM: f64 = 1e-9;
    let near = |p: &[f64], q: &[f64]| p.iter().zip(q).fold(0_f64, |sum, (x, y)| sum.hypot(x - y)) <= ROUNDING_MM;
    let alike = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs();
    let (nu, nv) = (s.control_points.len(), s.control_points[0].len());
    if (0..nv).all(|j| near(&s.control_points[0][j], &s.control_points[nu - 1][j]) && alike(s.weights[0][j], s.weights[nu - 1][j])) {
        s.control_points[nu - 1] = s.control_points[0].clone();
        s.weights[nu - 1] = s.weights[0].clone();
    }
    if (0..nu).all(|i| near(&s.control_points[i][0], &s.control_points[i][nv - 1]) && alike(s.weights[i][0], s.weights[i][nv - 1])) {
        for (row, weights) in s.control_points.iter_mut().zip(&mut s.weights) {
            row[nv - 1] = row[0].clone();
            weights[nv - 1] = weights[0];
        }
    }
}

/// Active intervals of an already validated tensor-product basis.
pub(crate) fn limits(s: &Surface) -> ([f64; 2], [f64; 2]) {
    (
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    )
}

impl StepSplineSet {
    pub(crate) fn check(&self) -> Result<()> {
        let size = match self {
            Self::Curves(v) => v.len(),
            Self::Surfaces(v) => v.len(),
        };
        if !(1..=MAX_ITEMS).contains(&size) {
            return Err(refuse("A bounded STEP set needs one to 256 members"));
        }
        let mut n = 0;
        match self {
            Self::Curves(items) => {
                for c in items {
                    c.validate()?;
                    if c.control_points[0].len() != 3 {
                        return Err(refuse("Wireframe curves must have three coordinates"));
                    }
                    n += c.control_points.len();
                }
            }
            Self::Surfaces(items) => {
                for s in items {
                    s.validate()?;
                    if s.control_points[0][0].len() != 3 {
                        return Err(refuse("Patch poles must have three coordinates"));
                    }
                    n += s.control_points.len() * s.control_points[0].len();
                }
            }
        }
        if n > MAX_POLES {
            return Err(refuse("STEP set exceeds 60000 poles"));
        }
        Ok(())
    }
}

/// Import one supported set, retaining the authored basis on full domains.
/// Rectangular bounds are applied by homogeneous knot insertion and optional
/// reversal. No conversion to a control polygon or sampled mesh takes place.
pub fn import_step_splines(text: &str) -> Result<StepSplineExchange> {
    if text.len() > crate::step_part21::MAX_BYTES {
        return Err(refuse("STEP spline set exceeds 16 MiB"));
    }
    // AP242 is the strict route for one bounded set. AP203/AP214 wireframe
    // assemblies carry the same geometric curves behind product occurrences;
    // those go through the separate assembly reader below.
    let roots = |g: &BTreeMap<usize, Entity>| -> Vec<(usize, bool)> {
        g.iter()
            .filter_map(|(&id, e)| match &e.value {
                Value::Call(ty, _) if ty == WIRE => Some((id, true)),
                Value::Call(ty, _) if ty == SURFACE => Some((id, false)),
                _ => None,
            })
            .collect()
    };
    let (g, root_list, protocol) = match validate_exchange_structure(text) {
        Ok(payload) => {
            let g = crate::step_part21::parse_data(payload)?;
            let list = roots(&g);
            (g, list, "AP242")
        }
        Err(strict_error) => {
            let (protocol, payload) = match super::exchange_structure::retained_payload(text, false) {
                Ok(value) => value,
                Err(_) => return Err(strict_error),
            };
            let g = crate::step_part21::parse_data(payload)?;
            let list = roots(&g);
            // A single AP214/AP203 curve set stays on the strict AP242 route;
            // only product wireframe assemblies add curve occurrences.
            if list.len() < 2 || list.iter().any(|(_, wire)| !*wire) {
                return Err(strict_error);
            }
            return wire_assembly::import(g, list.iter().map(|(id, _)| *id).collect(), protocol);
        }
    };
    if root_list.len() > 1 {
        if root_list.iter().any(|(_, wire)| !*wire) {
            return Err(refuse("Mixed wireframe and surface spline representations"));
        }
        return wire_assembly::import(g, root_list.iter().map(|(id, _)| *id).collect(), protocol);
    }
    let (id, _) = root_list
        .into_iter()
        .next()
        .ok_or_else(|| refuse("Missing bounded STEP geometry representation"))?;
    let (kind, args) = call(&g, id)?;
    if args.len() != 3 {
        return Err(refuse("Expected one bounded spline representation"));
    }
    validate_representation(&g, id, args)?;
    let linked = reachable(&g, &[id])?;
    let (scale, tol) = mesh_context(&g, &linked)?;
    let set_tolerance = Some(tol.unwrap_or(0.));
    let wire = kind == WIRE;
    let mut group = None;
    let mut seen = BTreeSet::new();
    for item in list(&args[1], "shape items")? {
        let index = one_ref(item, "shape item")?;
        if !seen.insert(index) {
            return Err(refuse("Duplicate representation item"));
        }
        let (ty, values) = call(&g, index)?;
        if ty == "AXIS2_PLACEMENT_3D" {
            axis2(&g, index, 3, scale)?;
            continue;
        }
        if ty
            != if wire {
                "GEOMETRIC_CURVE_SET"
            } else {
                "GEOMETRIC_SET"
            }
            || values.len() != 2
            || name(values).is_none()
            || group.is_some()
        {
            return Err(refuse(
                "Expected one geometric set without mapped or solid items",
            ));
        }
        group = Some(list(&values[1], "geometric set elements")?);
    }
    let group = group.ok_or_else(|| refuse("Missing geometric set"))?;
    if !(1..=MAX_ITEMS).contains(&group.len()) {
        return Err(refuse("Invalid geometric set size"));
    }
    let mut used = BTreeSet::new();
    let (mut curves, mut surfaces) = (Vec::new(), Vec::new());
    let mut remaining = MAX_POLES;
    let mut basis_windows = Vec::new();
    for item in group {
        let index = one_ref(item, "geometric set member")?;
        if !used.insert(index) {
            return Err(refuse("A STEP set cannot repeat the same instance"));
        }
        if wire {
            preflight(&g, index, true, &mut remaining)?;
            curves.push(read_spline_curve(
                &g,
                index,
                3,
                scale,
                false,
                set_tolerance,
            )?);
        } else {
            let (ty, a) = call(&g, index)?;
            if ty != "RECTANGULAR_TRIMMED_SURFACE" || a.len() != 8 || name(a).is_none() {
                return Err(refuse("Expected rectangular surface bounds"));
            }
            let basis = one_ref(&a[1], "rectangular basis surface")?;
            preflight(&g, basis, false, &mut remaining)?;
            let s = read_spline_surface(&g, basis, scale, set_tolerance, false)?;
            let u = [number(&a[2], "u1")?, number(&a[3], "u2")?];
            let v = [number(&a[4], "v1")?, number(&a[5], "v2")?];
            let (du, dv) = limits(&s);
            let s = window(s, Axis::U, du, u, boolean(&a[6], "U sense")?)?;
            let s = window(s, Axis::V, dv, v, boolean(&a[7], "V sense")?)?;
            basis_windows.push([u[0], u[1], v[0], v[1]]);
            surfaces.push(s);
        }
    }
    let geometry = if wire {
        StepSplineSet::Curves(curves)
    } else {
        StepSplineSet::Surfaces(surfaces)
    };
    geometry.check()?;
    Ok(StepSplineExchange {
        geometry,
        basis_windows,
        millimetres_per_unit: scale,
        uncertainty_mm: tol,
        protocol,
    })
}

// ISO 10303-42 4.5.80 WR1-4. Spline carriers require the direction
// flags to agree with the ordered limits even for a closed seam.
fn window(
    mut s: Surface,
    axis: Axis,
    [lo, hi]: [f64; 2],
    [first, last]: [f64; 2],
    forward: bool,
) -> Result<Surface> {
    if first == last || forward != (last > first) || !(first - last).is_finite() {
        return Err(refuse("Inconsistent rectangular trim orientation"));
    }
    let (a, b) = if forward {
        (first, last)
    } else {
        (last, first)
    };
    if a < lo || b > hi {
        return Err(refuse(
            "Rectangular trim outside the active B-spline domain",
        ));
    }
    if a != lo || b != hi {
        s = s.edit_axis(axis, |curve| curve.trim(a, b))?;
    }
    if forward {
        Ok(s)
    } else {
        s.edit_axis(axis, Curve::reverse)
    }
}

/// Joins the ends of a closed edge exactly. Files round the two ends of a ring, or its
/// knot cycle, separately; a gap within that rounding is not a gap in the shape.
pub fn closed_ring(mut c: Curve) -> Result<Curve> {
    if verify_source_closure(&c)? {
        return Ok(c);
    }
    if c.periodic {
        c.periodic = false;
        c.validate()?;
        let [a, b] = c.domain();
        c = c.trim(a, b)?;
    }
    let first = c.control_points[0].clone();
    let last = c.control_points.len() - 1;
    let rounding = |(a, b): (&f64, &f64)| (a - b).abs() <= 1e-12 * (1. + a.abs());
    if clamped(&c.knots, c.degree) && first.iter().zip(&c.control_points[last]).all(rounding) {
        c.control_points[last] = first;
    }
    Ok(c)
}

#[cfg(test)]
mod ring_tests {
    use super::*;
    fn ring(gap: f64) -> Curve {
        let xy = [[1., 0.], [0., 1.], [-1., 0.], [0., -1.], [1. + gap, 0.]];
        Curve {
            degree: 1,
            knots: vec![0., 0., 1., 2., 3., 4., 4.],
            control_points: xy.iter().map(|p| vec![p[0], p[1], 5.]).collect(),
            weights: vec![1.; 5],
            periodic: false,
        }
    }
    #[test]
    fn only_a_rounding_gap_of_a_ring_is_joined() {
        let joined = closed_ring(ring(1e-14)).unwrap();
        assert_eq!(joined.control_points[0], joined.control_points[4]);
        let open = closed_ring(ring(1e-6)).unwrap();
        assert_eq!(open, ring(1e-6));
        assert_eq!(closed_ring(ring(0.)).unwrap(), ring(0.));
    }
}
