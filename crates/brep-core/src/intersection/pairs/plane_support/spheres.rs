//! External contact uses a common separating plane with a single zero on
//! each operand. For internal tangency a shared tangent plane alone cannot
//! rule out another intersection. Use an intermediate sphere as a strict
//! separator everywhere except the one proven contact.
use super::super::plane_equation::{delta, dot};
use super::*;
use crate::intersections::sphere_sphere::{
    CanonicalSphere, SphereSphereComponent, SupportRelation as Relation,
};

/// The recognition frame is a floating estimate. Even six additions
/// of 2 / 6 can miss 2 by one ulp. Reconstruct the center and squared
/// radius without normalizing an axis or rounding a square root.
pub(super) fn exact_frame(model: &Model) -> Option<(P, Q)> {
    if model.vertices.len() != 6 {
        return None;
    }
    let mut sum = P::default();
    for vertex in &model.vertices {
        let p = point(&vertex.point)?;
        for k in 0..3 {
            sum[k] += &p[k]
        }
    }
    let center = sum.map(|x| x / Q::from_integer(6.into()));
    let mut radius = None;
    for vertex in &model.vertices {
        let d = delta(&point(&vertex.point)?, &center);
        let r = dot(&d, &d);
        if !r.is_positive() || radius.as_ref().is_some_and(|value| *value != r) {
            return None;
        }
        radius = Some(r);
    }
    Some((center, radius?))
}

pub(crate) fn sphere_pair(
    models: [&Model; 2],
    pair: [&CanonicalSphere; 2],
    external: bool,
    options: Options,
    visited: &mut usize,
) -> Option<SphereSphereComponent> {
    let [a, b] = pair;
    let (ca, ra) = exact_frame(models[0])?;
    let (cb, rb) = exact_frame(models[1])?;
    let normal = delta(&cb, &ca);
    let d2 = dot(&normal, &normal);
    if d2.is_zero() {
        return None;
    }
    let fraction = (&d2 + &ra - &rb) / (&d2 + &d2);
    if external != (fraction.is_positive() && fraction < Q::one())
        || &fraction * &fraction * &d2 != ra
    {
        return None;
    }
    let candidate: P = std::array::from_fn(|i| &ca[i] + &normal[i] * &fraction);
    let support =
        |center| Support::oriented(Equation::at(candidate.clone(), normal.clone())?, center);
    let (left, right) = (support(a.center)?, support(b.center)?);
    if external != (left.negative != right.negative) {
        return None;
    }
    let first = foot(&left, models[0], options, visited)?;
    let second = foot(&right, models[1], options, visited)?;
    if first.exact != candidate || second.exact != candidate {
        return None;
    }
    let relation = if external {
        Relation::External
    } else {
        let two = Q::one() + Q::one();
        let center: P = std::array::from_fn(|i| (&ca[i] + &cb[i]) / &two);
        let radius = delta(&candidate, &center);
        let r2 = dot(&radius, &radius);
        for (model, side, inner) in [(models[0], &left, ra < rb), (models[1], &right, rb < ra)] {
            for face in &model.faces {
                if *visited >= options.max_boxes {
                    return None;
                }
                *visited += 1;
                if !separated(&face.surface, &center, &r2, side, inner, || {
                    charge(visited, options)
                })? {
                    return None;
                }
            }
        }
        if ra < rb {
            Relation::FirstInsideSecond
        } else {
            Relation::SecondInsideFirst
        }
    };
    Some(SphereSphereComponent::Point {
        point: first.point,
        relation,
        multiplicity: 2,
        first_uv: first.sides,
        second_uv: second.sides,
        max_sample_residual: first.residual.max(second.residual),
    })
}

/// With H the nonnegative signed height numerator and W positive, prove
/// 2 * sign * (|X - C W|² - r² W²) >= H W. The right side is strictly
/// positive away from the common foot. Each product coefficient uses
/// positive binomial factors. Its common positive denominator can be
/// omitted because only its sign is needed.
pub(super) fn separated(
    s: &Surface,
    center: &P,
    r2: &Q,
    side: &Support,
    inner: bool,
    debit: impl FnMut() -> Option<()>,
) -> Option<bool> {
    let height = side.net(s)?;
    let mut controls = vec![];
    let binomial = [1, 2, 1];
    for (i, row) in height.iter().enumerate() {
        for (j, h) in row.iter().enumerate() {
            let a = delta(&point(&s.control_points[i][j])?, center);
            let scale = Q::from_integer((binomial[i] * binomial[j]).into());
            let w = Q::from_float(s.weights[i][j])? * &scale;
            controls.push((i, j, a.map(|x| x * &w), w, h * scale));
        }
    }
    let mut test = <[[Q; 5]; 5]>::default();
    for (i, j, p, w, h) in &controls {
        for (k, l, q, v, _) in &controls {
            let value = dot(p, q) - r2 * w * v;
            let signed = if inner { -value } else { value };
            test[i + k][j + l] += &signed + &signed - h * v;
        }
    }
    net::quartic_nonnegative(&height, &test, debit)
}
