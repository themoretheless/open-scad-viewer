//! Common material chart for disconnected sheets and distinct finite planes.
//! A translated/sheared carrier is not required to have the same bounds as
//! the other carrier. Intersect the actual wires, including holes.
use super::footprint::exact;
use super::*;
use crate::boolean_robustness::{UvEquivalence, surface_uv_domains};
use crate::same_surface_uv_boolean::{ExactRings, exact_rings, select_regions, transform_regions};
use num_rational::BigRational as Q;
use num_traits::{Signed, ToPrimitive, Zero};
use nurbs_core::surface_injectivity::ExactAffineChart;

fn affine(s: &Surface) -> Result<ExactAffineChart> {
    ExactAffineChart::new(s)
        .ok_or_else(|| unsupported("No common injective carrier or coplanar affine charts"))
}

fn project(a: &ExactAffineChart, b: &ExactAffineChart, rings: &mut ExactRings) -> Result<bool> {
    let [u, v] = b.domain();
    let chart = |i: usize, j: usize| -> Result<[Q; 2]> {
        let xyz = b.lift(&[u[i].clone(), v[j].clone()]);
        if !a.height(&xyz).is_zero() {
            return Err(unsupported("Sheet planes are not exactly coincident"));
        }
        Ok(a.project(&xyz))
    };
    let (o, x, y) = (chart(0, 0)?, chart(1, 0)?, chart(0, 1)?);
    let det = (&x[0] - &o[0]) * (&y[1] - &o[1]) - (&x[1] - &o[1]) * (&y[0] - &o[0]);
    if det.is_zero() {
        return Err(unsupported("Degenerate common UV chart"));
    }
    for ring in rings {
        for p in ring.iter_mut() {
            *p = a.project(&b.lift(p));
        }
        if det.is_negative() {
            ring.reverse();
        }
    }
    Ok(det.is_negative())
}

fn enlarged(s: &Surface, regions: &[UvRegion], tol: f64) -> Result<Surface> {
    let mut domain = surface_uv_domains(s);
    for p in regions
        .iter()
        .flat_map(|r| std::iter::once(&r.outer).chain(&r.holes))
        .flatten()
    {
        for axis in 0..2 {
            domain[axis][0] = domain[axis][0].min(p[axis]);
            domain[axis][1] = domain[axis][1].max(p[axis]);
        }
    }
    if domain == surface_uv_domains(s) {
        return Ok(s.clone());
    }
    let a = affine(s)?;
    let mut poles = Vec::new();
    let eps = exact(tol)? / Q::from_integer(4.into());
    for u in domain[0] {
        let mut row = Vec::new();
        for v in domain[1] {
            let p = a.lift(&[exact(u)?, exact(v)?]);
            let mut point = Vec::new();
            for x in p {
                let f = x
                    .to_f64()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| unsupported("Enlarged sheet pole exceeds binary64 range"))?;
                if (exact(f)? - x).abs() > eps {
                    return Err(unsupported("Enlarged sheet exceeds physical tolerance"));
                }
                point.push(f);
            }
            row.push(point);
        }
        poles.push(row);
    }
    let [knots_u, knots_v] = domain.map(|[a, b]| vec![a, a, b, b]);
    let result = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u,
        knots_v,
        control_points: poles,
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let check = affine(&result)?;
    let mut empty = Vec::new();
    if project(&a, &check, &mut empty)? {
        return Err(unsupported("Enlargement inverts carrier orientation"));
    }
    Ok(result)
}

pub(super) fn combine(
    a: &Model,
    b: &Model,
    operation: UvBooleanOperation,
    equivalence: Option<UvEquivalence>,
) -> Result<Model> {
    let first = exact_rings(&sheet_regions(a)?)?;
    let mut regions = sheet_regions(b)?;
    let (s, t) = (&a.faces[0].surface, &b.faces[0].surface);
    let (second, opposite) = if s == t {
        (exact_rings(&regions)?, false)
    } else if let Some(map) = equivalence {
        transform_regions(&mut regions, map, t, s);
        (exact_rings(&regions)?, map.opposite_normals)
    } else {
        let mut rings = exact_rings(&regions)?;
        let opposite = project(&affine(s)?, &affine(t)?, &mut rings)?;
        (rings, opposite)
    };
    let reversed = a.shells[0].faces[0].reversed;
    if (reversed != b.shells[0].faces[0].reversed) != opposite {
        return Err(unsupported("Sheet Boolean needs a common material side"));
    }
    let limits = SameSurfaceUvLimits::default();
    let (result, _) = select_regions([first, second], operation, limits)?;
    let tol = a.tolerance_mm.max(b.tolerance_mm);
    let carrier = enlarged(s, &result, tol)?;
    let mut model = build_uv_region_sheet(&carrier, &result, reversed, tol, limits)?;
    model.inherit_topology_ids(&[a, b]);
    model.validate()?;
    model.validate_continuous(100_000)?;
    Ok(model)
}
