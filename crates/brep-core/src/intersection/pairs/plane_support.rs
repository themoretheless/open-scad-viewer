//! Exact support tests for a finite rectangular plane against retained
//! biquadratic faces. Recognition and the ideal radius choose candidates.
//! Only the stored Euclidean poles and weights decide equality, order,
//! coincidence of the patch lifts, and membership in both trims.
use super::plane_equation::{Equation, P, point};
use super::{Options, norm, point3, sub};
use crate::Model;
use num_rational::BigRational as Q;
use num_traits::{One, Signed, ToPrimitive, Zero};
use nurbs_core::surface::Surface;

mod net;
mod probe;
pub(crate) use probe::{WallProbe, wall_contact};
mod spheres;
mod wall;
use net::{Net, Zeros};
pub(crate) use spheres::sphere_pair;
pub use wall::SphereWallPoint;
pub(super) use wall::{apex_support, support_point};

/// Preimage of one contact point. A collapsed side describes every point
/// of the segment from `uv` to `end_uv`. Regular patches have no end.
#[derive(Clone, Debug)]
pub struct PatchPointLift {
    pub patch: usize,
    pub uv: [f64; 2],
    pub end_uv: Option<[f64; 2]>,
}
#[cfg(feature = "codec")]
impl value_codec::Serialize for PatchPointLift {
    fn to_value(&self) -> value_codec::Value {
        value_codec::json!({"patch":self.patch,"uv":self.uv,"endUv":self.end_uv})
    }
}

pub(super) struct Point {
    pub point: [f64; 3],
    pub plane_uv: [f64; 2],
    pub sides: Vec<PatchPointLift>,
    pub residual: f64,
}

pub(super) struct Support {
    equation: Equation,
    negative: bool,
}
impl Support {
    pub(super) fn new(plane: &Model, interior: [f64; 3]) -> Option<Self> {
        let equation = Equation::new(plane)?;
        Self::oriented(equation, interior)
    }
    fn oriented(equation: Equation, interior: [f64; 3]) -> Option<Self> {
        let sign = equation.eval(&interior)?;
        if sign.is_zero() {
            return None;
        }
        Some(Self {
            equation,
            negative: sign.is_negative(),
        })
    }
    fn net(&self, s: &Surface) -> Option<Net> {
        if s.degree_u != 2
            || s.degree_v != 2
            || s.knots_u != [0., 0., 0., 1., 1., 1.]
            || s.knots_v != s.knots_u
        {
            return None;
        }
        let mut g = Net::default();
        for (i, row) in g.iter_mut().enumerate() {
            for (j, a) in row.iter_mut().enumerate() {
                let w = Q::from_float(s.weights[i][j])?;
                if !w.is_positive() {
                    return None;
                }
                let val = self.equation.eval(&s.control_points[i][j])? * w;
                *a = if self.negative { -val } else { val };
            }
        }
        Some(g)
    }
}

fn basis(t: &Q) -> [Q; 3] {
    let s = Q::one() - t;
    [&s * &s, (&s + &s) * t, t * t]
}
fn exact_point(s: &Surface, uv: &[Q; 2]) -> Option<P> {
    let mut p = P::default();
    let mut w = Q::zero();
    for (i, u) in basis(&uv[0]).iter().enumerate() {
        for (j, v) in basis(&uv[1]).iter().enumerate() {
            let a = u * v * Q::from_float(s.weights[i][j])?;
            if a.is_zero() {
                continue;
            }
            w += &a;
            for (k, x) in point(&s.control_points[i][j])?.iter().enumerate() {
                p[k] += &a * x;
            }
        }
    }
    if w.is_zero() {
        return None;
    }
    Some(p.map(|x| x / &w))
}
fn doubles(p: &[Q; 2]) -> Option<[f64; 2]> {
    Some([p[0].to_f64()?, p[1].to_f64()?])
}

/// The stereographic domain is bounded by an authored rational quarter
/// arc with unit shoulder. Eliminating its parameter gives
/// (u+v-1)^2 w0 w2 = 4 (1-u)(1-v) w1^2 on the side u+v >= 1.
/// Testing the ideal unit disk instead can accept the wrong side of a trim.
fn inside(model: &Model, id: usize, [u, v]: &[Q; 2]) -> Option<bool> {
    let sides = &model.loops[model.faces[id].outer].coedges;
    if sides.len() == 4 {
        return Some(true);
    }
    if sides.len() != 3 {
        return None;
    }
    let sum = u + v - Q::one();
    if !sum.is_positive() {
        return Some(true);
    }
    let arc = sides
        .iter()
        .map(|e| &e.pcurve)
        .find(|c| crate::intersections::sphere_sphere::unit_quarter_arc(c))?;
    let w = |i: usize| Q::from_float(arc.weights[i]);
    let b = w(1)? + w(1)?;
    Some(&sum * &sum * w(0)? * w(2)? <= &b * &b * (Q::one() - u) * (Q::one() - v))
}
fn collapsed(s: &Surface, a: &[Q; 2], b: &[Q; 2]) -> bool {
    let row = usize::from(a[0] == b[0]);
    let end = usize::from(a[1 - row].is_one()) * 2;
    let cp = |i: usize| {
        if row == 1 {
            &s.control_points[end][i]
        } else {
            &s.control_points[i][end]
        }
    };
    cp(0) == cp(1) && cp(0) == cp(2)
}

/// Some(None) proves a true support point outside the finite plane.
/// None keeps the ambiguity, including a near miss with no exact zero.
pub(super) fn isolated(
    planar: &Model,
    model: &Model,
    center: [f64; 3],
    options: Options,
    visited: &mut usize,
) -> Option<Option<Point>> {
    let support = Support::new(planar, center)?;
    let hit = foot(&support, model, options, visited)?;
    let plane_uv = support.equation.uv(&hit.exact)?;
    if plane_uv.iter().any(|q| q.is_negative() || q > &Q::one()) {
        return Some(None);
    }
    let plane_uv = doubles(&plane_uv)?;
    let point = hit.point;
    let plane = point3(
        &planar.faces[0]
            .surface
            .evaluate(plane_uv[0], plane_uv[1])
            .ok()?
            .point,
    );
    let residual = norm(sub(plane, point));
    if !residual.is_finite() || residual > options.distance_tolerance {
        return None;
    }
    Some(Some(Point {
        point,
        plane_uv,
        sides: hit.sides,
        residual: residual.max(hit.residual),
    }))
}

fn charge(visited: &mut usize, options: Options) -> Option<()> {
    if *visited >= options.max_boxes {
        return None;
    }
    *visited += 1;
    Some(())
}

struct Foot {
    exact: P,
    point: [f64; 3],
    sides: Vec<PatchPointLift>,
    residual: f64,
}

fn foot(support: &Support, model: &Model, options: Options, visited: &mut usize) -> Option<Foot> {
    let mut common = None;
    let mut sides = vec![];
    let mut debit = || charge(visited, options);
    for (patch, face) in model.faces.iter().enumerate() {
        let s = &face.surface;
        let g = support.net(s)?;
        let (uv, end_uv) = match net::classify_chart(&g, &mut debit)? {
            Zeros::Empty => continue,
            Zeros::Corner(a) => (a, None),
            Zeros::Edge(a, b) if collapsed(s, &a, &b) && inside(model, patch, &b)? => {
                (a, Some(doubles(&b)?))
            }
            _ => return None,
        };
        if !inside(model, patch, &uv)? {
            continue;
        }
        let p = exact_point(s, &uv)?;
        if common.as_ref().is_some_and(|q| *q != p) {
            return None;
        }
        common = Some(p);
        sides.push(PatchPointLift {
            patch,
            uv: doubles(&uv)?,
            end_uv,
        });
    }
    let p = common?;
    let point = [p[0].to_f64()?, p[1].to_f64()?, p[2].to_f64()?];
    let error = |s: &Surface, [u, v]: [f64; 2]| -> Option<f64> {
        let q = point3(&s.evaluate(u, v).ok()?.point);
        let e = norm(sub(q, point));
        (e.is_finite() && e <= options.distance_tolerance).then_some(e)
    };
    let mut residual = 0_f64;
    for lift in &sides {
        let s = &model.faces[lift.patch].surface;
        residual = residual.max(error(s, lift.uv)?);
        if let Some(end) = lift.end_uv {
            residual = residual.max(error(s, end)?)
        }
    }
    Some(Foot {
        exact: p,
        point,
        sides,
        residual,
    })
}

#[cfg(test)]
mod tests;

/// The only contact must be a whole ring of double patch edges, owned by
/// both incident profile quadrants. All other charts are strictly clear.
pub(super) fn double_ring(
    planar: &Model,
    model: &Model,
    torus: &crate::intersections::CanonicalTorus,
    row: usize,
    options: Options,
    visited: &mut usize,
) -> Option<()> {
    let eq = Support::new(planar, torus.center)?;
    let prev = (row + 3) % 4;
    let mut charge = || {
        if *visited >= options.max_boxes {
            return None;
        }
        *visited += 1;
        Some(())
    };
    for (j, patches) in torus.patches.iter().enumerate() {
        for (i, &patch) in patches.iter().enumerate() {
            let s = &model.faces[patch].surface;
            let height = eq.net(s)?;
            match net::classify_chart(&height, &mut charge)? {
                Zeros::Empty if j != row && j != prev => {}
                Zeros::Edge([a, b], [c, d])
                    if (j == row || j == prev)
                        && a.is_zero()
                        && c.is_one()
                        && b == d
                        && (if j == row { b.is_zero() } else { b.is_one() }) =>
                {
                    // The two pcurves of each seam share an identical
                    // homogeneous control polygon, including both ends.
                    let other = &model.faces[torus.patches[prev][i]].surface;
                    let next = &model.faces[patches[(i + 1) % 4]].surface;
                    if j == row
                        && ((0..3).any(|u| {
                            s.control_points[u][0] != other.control_points[u][2]
                                || s.weights[u][0] != other.weights[u][2]
                        }) || s.control_points[2][0] != next.control_points[0][0])
                    {
                        return None;
                    }
                }
                _ => return None,
            }
        }
    }
    Some(())
}
