//! Clip polynomial quadrant spans against a finite rectangular section. All
//! roots and generated control points are checked before admitting a BRep.
use super::*;
use nurbs_core::curve::Curve;

type Point = [Q; 2];
type Arc = Vec<Point>;

fn lerp(a: &Point, b: &Point, t: &Q) -> Point {
    std::array::from_fn(|k| &a[k] + t * (&b[k] - &a[k]))
}

fn split(arc: &Arc, t: &Q) -> (Arc, Arc) {
    let m = lerp(&arc[0], &arc[1], t);
    if arc.len() == 2 {
        return (vec![arc[0].clone(), m.clone()], vec![m, arc[1].clone()]);
    }
    let n = lerp(&arc[1], &arc[2], t);
    let p = lerp(&m, &n, t);
    (
        vec![arc[0].clone(), m, p.clone()],
        vec![p, n, arc[2].clone()],
    )
}

fn root(arc: &Arc, axis: usize, level: &Q) -> Option<Q> {
    let c = &arc[0][axis] - level;
    let d = &arc[1][axis] - &arc[0][axis];
    if arc.len() == 2 {
        return Some(-c / d);
    }
    let b = q(2.) * &d;
    let a = &arc[2][axis] - &arc[1][axis] - d;
    if a.is_zero() {
        return Some(-c / b);
    }
    let disc = &b * &b - q(4.) * &a * c;
    if disc < Q::zero() {
        return None;
    }
    let sqrt = Q::new(disc.numer().sqrt(), disc.denom().sqrt());
    if &sqrt * &sqrt != disc {
        return None;
    }
    [(-&b + &sqrt) / (q(2.) * &a), (-b - sqrt) / (q(2.) * a)]
        .into_iter()
        .find(|t| t >= &Q::zero() && t <= &q(1.))
}

// Every clipped source arc remains coordinate-monotone. Convexity makes a
// single straight cut-plane segment close each gap in the retained cycle.
fn clip(arcs: Vec<Arc>, axis: usize, level: &Q, lower: bool) -> Option<Vec<Arc>> {
    let inside = |p: &Point| {
        if lower {
            &p[axis] >= level
        } else {
            &p[axis] <= level
        }
    };
    let mut kept = vec![];
    for arc in arcs {
        let first = &arc[0];
        let last = arc.last()?;
        let part = match (inside(first), inside(last)) {
            (true, true) => arc,
            (false, false) => continue,
            (a, _) => {
                if (a && &first[axis] == level) || (!a && &last[axis] == level) {
                    continue;
                }
                let (left, right) = split(&arc, &root(&arc, axis, level)?);
                if a { left } else { right }
            }
        };
        kept.push(part);
    }
    let mut closed = vec![];
    for (arc, next) in kept.iter().zip(kept.iter().cycle().skip(1)) {
        closed.push(arc.clone());
        let end = arc.last()?;
        if end != &next[0] {
            closed.push(vec![end.clone(), next[0].clone()]);
        }
    }
    Some(closed)
}

fn cross(a: &Point, b: &Point) -> Q {
    &a[0] * &b[1] - &a[1] * &b[0]
}

pub(super) fn polynomial_box(
    layer: &Model,
    wall: usize,
    cutter: &Model,
    lo: [f64; 3],
    hi: [f64; 3],
    z: [f64; 2],
    tolerance: f64,
) -> Result<Option<independent_ports::EndCutSlab>> {
    use independent_ports::EndCutSlab;
    let surface = &layer.faces[wall].surface;
    let mut arcs: Vec<Arc> = (0..4)
        .map(|i| {
            (2 * i..=2 * i + 2)
                .map(|k| {
                    [
                        q(surface.control_points[k][0][0]),
                        q(surface.control_points[k][0][1]),
                    ]
                })
                .collect()
        })
        .collect();
    for axis in 0..2 {
        for (level, lower) in [(lo[axis], true), (hi[axis], false)] {
            let Some(next) = clip(arcs, axis, &q(level), lower) else {
                return Ok(None);
            };
            arcs = next;
        }
    }
    let area: Q = arcs
        .iter()
        .map(|p| {
            if p.len() == 2 {
                cross(&p[0], &p[1]) / q(2.)
            } else {
                (cross(&p[0], &p[1]) + cross(&p[1], &p[2])) / q(3.) + cross(&p[0], &p[2]) / q(6.)
            }
        })
        .sum();
    if area.is_zero() {
        return Ok(Some(EndCutSlab::Solid(
            Model::empty(layer.tolerance_mm.max(cutter.tolerance_mm))?,
            [0.; 2],
        )));
    }
    if area < Q::zero() {
        return Err(unproved("Reversed lateral section"));
    }
    let mut curves = vec![];
    for arc in arcs {
        let mut poles = vec![];
        for point in &arc {
            let mut pole = vec![];
            for x in point {
                let Some(v) = x.to_f64().filter(|&v| v.is_finite() && q(v) == *x) else {
                    return Ok(None);
                };
                pole.push(v);
            }
            poles.push(pole);
        }
        let n = poles.len();
        curves.push(Curve {
            degree: n - 1,
            knots: [vec![0.; n], vec![1.; n]].concat(),
            weights: vec![1.; n],
            control_points: poles,
            periodic: false,
        });
    }
    let mut body = crate::profile::prism::extrude_exact_profile(&[curves], z[0], z[1])?;
    body.inherit_topology_ids(&[layer, cutter]);
    body.validate()?;
    let v = area * (q(z[1]) - q(z[0]));
    let bounds = independent_ports::outward(&[v.clone(), v])?;
    if bounds[1] - bounds[0] > tolerance {
        return Err(unproved("Lateral volume tolerance exceeded"));
    }
    Ok(Some(EndCutSlab::Solid(body, bounds)))
}
