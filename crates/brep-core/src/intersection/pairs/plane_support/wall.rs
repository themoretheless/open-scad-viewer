//! Isolated contacts of a sphere with a planar disk or a ruled circular
//! wall. A seam candidate is the exact perpendicular projection onto its
//! retained generator. The two supporting half spaces prove exterior
//! contact. Interior contact additionally needs a separating sphere.
use super::super::plane_equation::{delta, dot};
use super::spheres::{exact_frame, separated};
use super::*;

#[derive(Clone, Debug)]
pub struct SphereWallPoint {
    pub point: [f64; 3],
    pub sphere_uv: Vec<PatchPointLift>,
    pub wall_uv: Vec<PatchPointLift>,
    pub internal: bool,
    pub cap: bool,
    /// The contact is the singular point of a true cone. Each owner is then a
    /// whole collapsed patch edge.
    pub apex: bool,
    pub max_sample_residual: f64,
}

#[cfg(feature = "codec")]
impl SphereWallPoint {
    pub(in crate::intersection::pairs) fn encode(&self, key: &str) -> value_codec::Value {
        let site = if self.apex {
            "apex"
        } else if self.cap {
            "cap"
        } else {
            "side"
        };
        let contact = if self.apex { "apex" } else { "tangent" };
        let relation = if self.internal {
            "first_inside_second"
        } else {
            "external"
        };
        let mut value = value_codec::json!({"kind":"point","point":self.point,"sphereUv":self.sphere_uv,
            "site":site,"relation":relation,"contact":contact,"multiplicity":2,
            "maxSampleResidual":self.max_sample_residual});
        value[key] = value_codec::json!(self.wall_uv);
        value
    }
}

struct Candidate {
    p: P,
    owners: Vec<PatchPointLift>,
    cap: bool,
}

fn norm2(d: &P) -> Q {
    dot(d, d)
}

/// Strict membership in the retained normalized quarter-disk. The
/// four azimuths have symmetric endpoints and the same shoulder weight.
fn in_disk(uv: &[Q; 2]) -> Option<bool> {
    let [x, y] = uv.each_ref().map(|t| (t + t - Q::one()).abs());
    if x >= Q::one() || y >= Q::one() {
        return Some(false);
    }
    let w = Q::from_float(crate::intersections::sphere_sphere::ARC_WEIGHT)?;
    let b = &w + &w;
    let s = &x + &y - Q::one();
    Some(!s.is_positive() || &s * &s < &b * &b * (Q::one() - x) * (Q::one() - y))
}

fn propose(model: &Model, center: &P, r2: &Q) -> Option<Candidate> {
    let mut found: Option<Candidate> = None;
    for (patch, face) in model.faces.iter().enumerate() {
        let s = &face.surface;
        if s.degree_u == 1 {
            let e = Equation::chart(s)?;
            let p = e.project(center);
            if norm2(&delta(&p, center)) != *r2 {
                continue;
            }
            let coords = e.uv(&p)?;
            if found.is_some() || !in_disk(&coords)? {
                return None;
            }
            found = Some(Candidate {
                p,
                cap: true,
                owners: vec![PatchPointLift {
                    patch,
                    uv: doubles(&coords)?,
                    end_uv: None,
                }],
            });
            continue;
        }
        if s.degree_u != 2 || s.degree_v != 1 {
            return None;
        }
        for i in [0, 2] {
            if s.weights[i][0] != s.weights[i][1] {
                return None;
            }
            let a = point(&s.control_points[i][0])?;
            let dir = delta(&point(&s.control_points[i][1])?, &a);
            let d = norm2(&dir);
            if d.is_zero() {
                return None;
            }
            let t = dot(&delta(center, &a), &dir) / d;
            if !t.is_positive() || t >= Q::one() {
                continue;
            }
            let p: P = std::array::from_fn(|k| &a[k] + &dir[k] * &t);
            if norm2(&delta(&p, center)) != *r2 {
                continue;
            }
            let owner = PatchPointLift {
                patch,
                uv: [(i / 2) as f64, t.to_f64()?],
                end_uv: None,
            };
            if let Some(hit) = &mut found {
                if hit.cap || hit.p != p {
                    return None;
                }
                hit.owners.push(owner);
            } else {
                found = Some(Candidate {
                    p,
                    cap: false,
                    owners: vec![owner],
                })
            }
        }
    }
    found.filter(|hit| hit.cap || hit.owners.len() == 2)
}

/// For a ruled patch test the homogeneous numerator |X-C W|²-r²W².
/// Its bidegree is (4,2). Each coefficient in u must be nonnegative
/// as a quadratic in v, including an exact double minimum at the foot.
fn wall_outside(s: &Surface, center: &P, r2: &Q) -> Option<bool> {
    if s.degree_u == 1 {
        let q = Equation::chart(s)?.project(center);
        return Some(norm2(&delta(&q, center)) >= *r2);
    }
    let mut cp = vec![];
    for i in 0..3 {
        for j in 0..2 {
            let w = Q::from_float(s.weights[i][j])? * Q::from_integer([1, 2, 1][i].into());
            let x = delta(&point(&s.control_points[i][j])?, center);
            cp.push((i, j, x.map(|a| a * &w), w));
        }
    }
    let mut poly = <[[Q; 3]; 5]>::default();
    for (i, j, x, w) in &cp {
        for (k, l, y, v) in &cp {
            poly[i + k][j + l] += dot(x, y) - r2 * w * v;
        }
    }
    // The (1-v)v coefficient already includes both product orders.
    let four = Q::from_integer(4.into());
    Some(poly.iter().all(|[a, b, c]| {
        !a.is_negative() && !c.is_negative() && (!b.is_negative() || b * b <= &four * a * c)
    }))
}

pub(in crate::intersection::pairs) fn support_point(
    sphere: &Model,
    solid: &Model,
    options: Options,
    visited: &mut usize,
) -> Option<SphereWallPoint> {
    let (center, r2) = exact_frame(sphere)?;
    charge(visited, options)?;
    let hit = propose(solid, &center, &r2)?;
    // Scale the inward supporting height by 1/1024. The separator
    // expands the sphere by 1/2048 of its radius towards the interior.
    let divisor = Q::from_integer(1024.into());
    let n = delta(&center, &hit.p).map(|x| x / &divisor);
    let mut side = None;
    let support = Support {
        equation: Equation::at(hit.p.clone(), n.clone())?,
        negative: false,
    };
    let ball = foot(&support, sphere, options, visited)?;
    if ball.exact != hit.p {
        return None;
    }
    for (index, face) in solid.faces.iter().enumerate() {
        charge(visited, options)?;
        let s = &face.surface;
        let owner = hit.owners.iter().find(|p| p.patch == index);
        if s.degree_u == 1 && Equation::chart(s)?.project(&hit.p) == hit.p && owner.is_none() {
            return None;
        }
        for (i, row) in s.control_points.iter().enumerate() {
            for p in row {
                let h = support.equation.eval(p)?;
                if let Some(lift) = owner {
                    let at = if lift.uv[0] == 0. { 0 } else { 2 };
                    if (hit.cap || i == 1 || i == at) && !h.is_zero() {
                        return None;
                    }
                }
                if h.is_zero() {
                    continue;
                }
                if side
                    .replace(h.is_positive())
                    .is_some_and(|last| last != h.is_positive())
                {
                    return None;
                }
            }
        }
    }
    let internal = side?;
    if internal {
        let two = Q::one() + Q::one();
        let larger: P = std::array::from_fn(|i| &center[i] + &n[i] / &two);
        let radius = norm2(&delta(&larger, &hit.p));
        for face in &sphere.faces {
            charge(visited, options)?;
            if !separated(&face.surface, &larger, &radius, &support, true, || {
                charge(visited, options)
            })? {
                return None;
            }
        }
        for face in &solid.faces {
            charge(visited, options)?;
            if !wall_outside(&face.surface, &larger, &radius)? {
                return None;
            }
        }
    }
    let mut residual = ball.residual;
    for lift in &hit.owners {
        let [u, v] = lift.uv;
        let q = point3(&solid.faces[lift.patch].surface.evaluate(u, v).ok()?.point);
        let e = norm(sub(q, ball.point));
        if !e.is_finite() || e > options.distance_tolerance {
            return None;
        }
        residual = residual.max(e);
    }
    Some(SphereWallPoint {
        point: ball.point,
        sphere_uv: ball.sides,
        wall_uv: hit.owners,
        internal,
        cap: hit.cap,
        apex: false,
        max_sample_residual: residual,
    })
}

/// Exterior contact of a sphere with the apex of a true cone. The tangent plane
/// of the sphere at the exact apex must leave every other control point of the
/// solid strictly on the far side, so both boundaries meet only there.
pub(in crate::intersection::pairs) fn apex_support(
    sphere: &Model,
    solid: &Model,
    options: Options,
    visited: &mut usize,
) -> Option<SphereWallPoint> {
    let (center, r2) = exact_frame(sphere)?;
    let mut apex: Option<P> = None;
    let mut owners = vec![];
    for (patch, face) in solid.faces.iter().enumerate() {
        charge(visited, options)?;
        let s = &face.surface;
        if s.degree_u != 2 || s.degree_v != 1 {
            continue;
        }
        let end = [0, 1].into_iter().find(|&j| {
            let ring = |i: usize| &s.control_points[i][j];
            ring(0) == ring(1) && ring(0) == ring(2)
        })?;
        let p = point(&s.control_points[0][end])?;
        if apex.as_ref().is_some_and(|q| *q != p) {
            return None;
        }
        apex = Some(p);
        owners.push(PatchPointLift {
            patch,
            uv: [0., end as f64],
            end_uv: Some([1., end as f64]),
        });
    }
    let apex = apex?;
    let normal = delta(&center, &apex);
    if norm2(&normal) != r2 {
        return None;
    }
    let support = Support {
        equation: Equation::at(apex.clone(), normal)?,
        negative: false,
    };
    let ball = foot(&support, sphere, options, visited)?;
    if ball.exact != apex {
        return None;
    }
    for face in &solid.faces {
        charge(visited, options)?;
        let s = &face.surface;
        for (p, w) in s.control_points.iter().flatten().zip(s.weights.iter().flatten()) {
            let behind = support.equation.eval(p)?.is_negative() || point(p)? == apex;
            if w.is_nan() || *w <= 0. || !behind {
                return None;
            }
        }
    }
    Some(SphereWallPoint {
        point: ball.point,
        sphere_uv: ball.sides,
        wall_uv: owners,
        internal: false,
        cap: false,
        apex: true,
        max_sample_residual: ball.residual,
    })
}
