//! A sloping through-section of a rational extrusion. An affine height law
//! lifts each source profile span to its exact plane/surface intersection.
use super::*;
use num_rational::BigRational as Q;
use num_traits::{ToPrimitive, Zero};

fn q(x: f64) -> Q {
    Q::from_float(x).expect("validated finite control")
}
fn slope(s: &crate::Surface) -> Option<[Q; 2]> {
    if s.degree_u != 1
        || s.degree_v != 1
        || s.control_points.len() != 2
        || s.control_points[0].len() != 2
    {
        return None;
    }
    let a = &s.control_points[0][0];
    let b = &s.control_points[1][0];
    let c = &s.control_points[0][1];
    let diff = |p: &Vec<f64>| std::array::from_fn::<_, 3, _>(|i| q(p[i]) - q(a[i]));
    let [x, y, z] = diff(b);
    let [u, v, w] = diff(c);
    let det = &x * &v - &y * &u;
    if det.is_zero() {
        return None;
    }
    let law = [(&z * &v - &y * &w) / &det, (&x * &w - &z * &u) / det];
    law.iter().any(|v| !v.is_zero()).then_some(law)
}
fn height(law: &[Q; 2], p: &[f64]) -> Q {
    &law[0] * q(p[0]) + &law[1] * q(p[1])
}
/// Cartesian controls must be representable after the affine map; weights
/// and knot clocks remain unchanged.
fn map_heights(model: &mut Model, f: impl Fn(&[f64]) -> Q) -> Option<()> {
    let apply = |p: &mut [f64]| {
        let z = f(p);
        let value = z.to_f64()?;
        if Q::from_float(value).as_ref() != Some(&z) {
            return None;
        }
        p[2] = value;
        Some(())
    };
    for v in &mut model.vertices {
        apply(&mut v.point)?;
    }
    for p in model
        .edges
        .iter_mut()
        .flat_map(|e| &mut e.curve.control_points)
    {
        apply(p)?;
    }
    for p in model
        .faces
        .iter_mut()
        .flat_map(|face| face.surface.control_points.iter_mut().flatten())
    {
        apply(p)?;
    }
    Some(())
}
fn covers(stock: &crate::prism::ProfilePrism, tool: &crate::prism::ProfilePrism) -> bool {
    let [wire] = tool.loops.as_slice() else {
        return false;
    };
    let mut corners = Vec::new();
    for c in wire {
        if c.degree != 1 || c.control_points.len() != 2 {
            return false;
        }
        corners.push(&c.control_points[0]);
    }
    if corners.len() < 3 {
        return false;
    }
    for i in 0..corners.len() {
        let a = corners[i];
        let b = corners[(i + 1) % corners.len()];
        if b != &wire[i].control_points[1] || a == b {
            return false;
        }
        let dx = q(b[0]) - q(a[0]);
        let dy = q(b[1]) - q(a[1]);
        let side = |p: &[f64]| &dx * (q(p[1]) - q(a[1])) - &dy * (q(p[0]) - q(a[0]));
        if corners.iter().any(|p| side(p) < Q::zero())
            || stock
                .loops
                .iter()
                .flatten()
                .flat_map(|c| &c.control_points)
                .any(|p| side(p) <= Q::zero())
        {
            return false;
        }
    }
    true
}
pub(super) fn subtract(a: &Model, b: &Model) -> Result<Option<Model>> {
    let Some(law) = b.faces.iter().find_map(|f| slope(&f.surface)) else {
        return Ok(None);
    };
    let Some(mut stock) = prism::recognize(a)? else {
        return Ok(None);
    };
    let mut flat = b.clone();
    if map_heights(&mut flat, |p| q(p[2]) - height(&law, p)).is_none() {
        return Ok(None);
    }
    let Some(tool) = prism::recognize(&flat)? else {
        return Ok(None);
    };
    if !covers(&stock, &tool) {
        return Ok(None);
    }
    let lo = q(stock.z_min);
    let hi = q(stock.z_max);
    let inside = |upper: bool| {
        stock
            .loops
            .iter()
            .flatten()
            .flat_map(|c| &c.control_points)
            .all(|p| {
                let h = height(&law, p);
                let floor = &h + q(tool.z_min);
                let roof = h + q(tool.z_max);
                if upper {
                    lo < floor && floor < hi && roof > hi
                } else {
                    floor < lo && lo < roof && roof < hi
                }
            })
    };
    let (moving, intercept) = if inside(true) {
        (stock.z_max, tool.z_min)
    } else if inside(false) {
        (stock.z_min, tool.z_max)
    } else {
        return Ok(None);
    };
    partition_profile_knots(&mut stock.loops)?;
    if stock
        .loops
        .iter()
        .flatten()
        .any(|c| c.periodic || c.control_points.len() != c.degree + 1)
    {
        return Ok(None);
    }
    let mut result = prism::extrude_exact_profile(&stock.loops, stock.z_min, stock.z_max)?;
    if map_heights(&mut result, |p| {
        if p[2] == moving {
            q(intercept) + height(&law, p)
        } else {
            q(p[2])
        }
    })
    .is_none()
    {
        return Ok(None);
    }
    result.tolerance_mm = a.tolerance_mm.max(b.tolerance_mm);
    result.inherit_topology_ids(&[a, b]);
    result.validate()?;
    Ok(Some(result))
}
