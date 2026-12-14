//! Convex solid half-spaces in the original sheet chart. The mask is clipped
//! before the regularized UV arrangement, so the sheet may be concave, have
//! holes or split into multiple components. Non-affine *images* are fine when
//! each active half-space has an affine preimage or a proved tensor partition.
use super::*;
use crate::boolean_robustness::surface_uv_domains;
use num_rational::BigRational as Q;
use num_traits::{ToPrimitive, Zero};
use nurbs_core::surface_injectivity::certify_affine_parameterization;

type Point = [Q; 2];
type Polygon = Vec<Point>;

struct Allowance {
    cells: usize,
    exact: u64,
    clips: usize,
    tolerance: f64,
}

fn limit() -> Error {
    Error::new(
        "BREP_RESOURCE_LIMIT",
        "Sheet footprint exceeds the clipping budget",
    )
}

pub(super) fn exact(value: f64) -> Result<Q> {
    Q::from_float(value).ok_or_else(|| unsupported("Sheet clipping needs finite coordinates"))
}

fn scalar(value: &Q) -> Result<f64> {
    value
        .to_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| unsupported("Unrepresentable sheet clipping coordinate"))
}

fn clip(poly: &[Point], [origin, u, v]: [Q; 3]) -> Vec<Point> {
    let distance = |p: &Point| &origin + &u * &p[0] + &v * &p[1];
    let mut out = Vec::new();
    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        let da = distance(a);
        let db = distance(b);
        if da <= Q::zero() {
            out.push(a.clone());
        }
        if (da < Q::zero() && db > Q::zero()) || (da > Q::zero() && db < Q::zero()) {
            let t = &da / (&da - &db);
            out.push(std::array::from_fn(|k| &a[k] + (&b[k] - &a[k]) * &t));
        }
    }
    out
}

/// Attempt the scalar field independently of whether the full carrier is
/// affine. A rounded control difference cannot establish a polynomial identity.
fn affine_field(s: &Surface, values: &[Vec<Q>]) -> Result<bool> {
    let mut field = s.clone();
    for (p, value) in field
        .control_points
        .iter_mut()
        .flatten()
        .zip(values.iter().flatten())
    {
        let Some(h) = value.to_f64().filter(|v| v.is_finite()) else {
            return Ok(false);
        };
        if exact(h)? != *value {
            return Ok(false);
        }
        *p = vec![h, 0., 0.];
    }
    Ok(certify_affine_parameterization(&field).is_some())
}

fn clip_many(polys: &[Polygon], planes: &[[Q; 3]], budget: &mut Allowance) -> Result<Vec<Polygon>> {
    let mut result = Vec::new();
    for poly in polys {
        let mut p = poly.clone();
        for plane in planes {
            budget.clips = budget.clips.checked_sub(p.len()).ok_or_else(limit)?;
            p = clip(&p, plane.clone());
            if p.len() < 3 {
                break;
            }
        }
        if p.len() >= 3 {
            // A tangent half-space has no regularized sheet area.
            let twice_area = p
                .iter()
                .zip(p.iter().cycle().skip(1))
                .map(|(a, b)| &a[0] * &b[1] - &b[0] * &a[1])
                .sum::<Q>();
            if twice_area > Q::zero() {
                result.push(p);
            }
        }
    }
    Ok(result)
}

fn partition(
    polys: &[Polygon],
    s: &Surface,
    plane: Plane,
    budget: &mut Allowance,
) -> Result<Vec<Polygon>> {
    use nurbs_core::curve_plane::tensor;
    let domains = surface_uv_domains(s);
    let normalized = |axis: usize, t: f64| -> Result<Q> {
        let [lo, hi] = domains[axis].map(exact);
        let lo = lo?;
        Ok((exact(t)? - &lo) / (hi? - lo))
    };
    if budget.cells == 0 {
        return Err(limit());
    }
    let parameter_tolerance = SameSurfaceUvLimits::default().tolerance_uv * 0.001;
    let bounds = tensor::Limits {
        max_cells: budget.cells,
        max_exact_work: budget.exact,
        parameter_tolerance,
        distance_tolerance: budget.tolerance,
    };
    let result = tensor::partition(s, plane.normal, plane.offset, bounds)?.ok_or_else(|| {
        unsupported("No affine or factored preimage proved for this clipping plane")
    })?;
    budget.cells -= result.cells;
    budget.exact -= result.exact_work;
    let [u, v] = result.axes;
    if u.bands.len().saturating_mul(v.bands.len()) > 2048 {
        return Err(limit());
    }
    let mut selected = Vec::new();
    let one = Q::from_integer(1.into());
    for a in &u.bands {
        for b in &v.bands {
            if a.sign * b.sign * result.pivot_sign > 0 {
                continue;
            }
            let mut edges = Vec::new();
            for (k, band) in [a, b].into_iter().enumerate() {
                let [lo, hi] = band.range;
                if hi - lo <= SameSurfaceUvLimits::default().tolerance_uv {
                    return Err(unsupported(
                        "A retained strip is narrower than the UV arrangement tolerance",
                    ));
                }
                for (t, side) in [(lo, 0), (hi, 1)] {
                    if t == domains[k][side] {
                        continue;
                    }
                    let mut edge = [Q::zero(), Q::zero(), Q::zero()];
                    edge[1 + k] = if side == 0 { -&one } else { one.clone() };
                    edge[0] = -&edge[1 + k] * normalized(k, t)?;
                    edges.push(edge);
                }
            }
            selected.extend(clip_many(polys, &edges, budget)?);
            if selected.len() > 512 {
                return Err(limit());
            }
        }
    }
    Ok(selected)
}

fn apply(
    polys: Vec<Polygon>,
    surface: &Surface,
    affine: bool,
    plane: Plane,
    budget: &mut Allowance,
) -> Result<Vec<Polygon>> {
    let [x, y, z] = plane.normal.map(exact);
    let (x, y, z, d) = (x?, y?, z?, exact(plane.offset)?);
    let values = surface
        .control_points
        .iter()
        .map(|row| {
            row.iter()
                .map(|p| Ok(&x * exact(p[0])? + &y * exact(p[1])? + &z * exact(p[2])? - &d))
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    if values.iter().flatten().all(|q| q <= &Q::zero()) {
        return Ok(polys);
    }
    if values.iter().flatten().all(|q| q > &Q::zero()) {
        return Ok(vec![]);
    }
    if !affine && !affine_field(surface, &values)? {
        return partition(&polys, surface, plane, budget);
    }
    let h = &values[0][0];
    clip_many(
        &polys,
        &[[
            h.clone(),
            &values[values.len() - 1][0] - h,
            &values[0][values[0].len() - 1] - h,
        ]],
        budget,
    )
}

pub(super) fn footprint(
    surface: &Surface,
    planes: &[Plane],
    tolerance: f64,
) -> Result<Vec<UvRegion>> {
    let carrier = certify_affine_parameterization(surface);
    let chart = carrier.as_ref().unwrap_or(surface);
    if planes.len() > 64 || chart.control_points.len() * chart.control_points[0].len() > 4096 {
        return Err(limit());
    }
    let mut budget = Allowance {
        cells: 100_000,
        exact: 1_000_000,
        clips: 2_000_000,
        tolerance,
    };
    let zero = Q::zero();
    let one = Q::from_integer(1.into());
    let mut polys = vec![vec![
        [zero.clone(), zero.clone()],
        [one.clone(), zero.clone()],
        [one.clone(), one.clone()],
        [zero, one],
    ]];
    for &plane in planes {
        polys = apply(polys, chart, carrier.is_some(), plane, &mut budget)?;
        if polys.is_empty() {
            return Ok(Vec::new());
        }
    }
    let domain = surface_uv_domains(surface);
    let coordinate = |p: &Point, k: usize| {
        let [a, b] = domain[k].map(exact);
        let a = a?;
        scalar(&(&a + (b? - &a) * &p[k]))
    };
    polys
        .into_iter()
        .map(|polygon| {
            let outer = polygon
                .iter()
                .map(|p| Ok([coordinate(p, 0)?, coordinate(p, 1)?]))
                .collect::<Result<Vec<_>>>()?;
            Ok(UvRegion {
                outer,
                holes: Vec::new(),
            })
        })
        .collect()
}
