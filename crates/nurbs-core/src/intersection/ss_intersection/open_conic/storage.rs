//! Compose the homogeneous rim section with the original support graphs
//! before rounding to storage. Control and relative weight errors bound
//! the whole curve, including between knots.
use super::{
    Arc, Budget, Frame, GraphCurveTolerances, GraphCurveVertex, GraphEdgeCurves, OpenGraphConic,
    OriginalGraphSSBranch, Point, Q, Result, ensure, error, integer, q,
};
use crate::curve::Curve;
use num_traits::{One, Signed, ToPrimitive, Zero};

fn choose(n: usize, k: usize) -> usize {
    (0..k).fold(1, |v, i| v * (n - i) / (i + 1))
}
fn product(a: &[Q], b: &[Q], work: &mut Budget) -> Result<Vec<Q>> {
    let (m, n) = (a.len() - 1, b.len() - 1);
    work.charge(a.len() * b.len())?;
    let mut out = vec![Q::zero(); m + n + 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] +=
                x * y * integer(choose(m, i) * choose(n, j)) / integer(choose(m + n, i + j));
        }
    }
    Ok(out)
}

fn number(x: &Q) -> Result<f64> {
    x.to_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| error("Unrepresentable conic coefficient"))
}
fn upper(x: &Q) -> Result<f64> {
    let value = number(x)?;
    Ok(if q(value)? < *x {
        value.next_up()
    } else {
        value
    })
}

fn curve(weights: Vec<Q>, xyz: Vec<Vec<Q>>, work: &mut Budget) -> Result<(Curve, Q)> {
    let n = weights.len();
    work.charge(n * (xyz.len() + 3))?;
    let scale = weights
        .iter()
        .max()
        .ok_or_else(|| error("Empty graph curve"))?;
    let mut poles = vec![];
    let mut values = vec![];
    let mut eps = Q::zero();
    let mut radius = Q::zero();
    let mut displacement = Q::zero();
    for (i, w) in weights.iter().enumerate() {
        ensure(w.is_positive(), "Non-positive graph curve weight")?;
        let ratio = w / scale;
        let published = number(&ratio)?;
        ensure(published > 0., "Weight underflow on graph curve")?;
        eps = eps.max((q(published)? - &ratio).abs() / ratio);
        values.push(published);
        let mut pole = vec![];
        let mut delta = Q::zero();
        let mut r = Q::zero();
        for axis in &xyz {
            let p = &axis[i] / w;
            let stored = number(&p)?;
            delta += (&p - q(stored)?).abs();
            r += (&p - &axis[0] / &weights[0]).abs();
            pole.push(stored);
        }
        poles.push(pole);
        displacement = displacement.max(delta);
        radius = radius.max(r);
    }
    // Each positive normalized basis weight changes by at most
    // 2 eps/(1-eps) times its original value. Subtract the first pole
    // from all poles to avoid magnifying errors after a translation.
    ensure(eps < Q::one(), "Ill-conditioned graph curve weights")?;
    let distance = displacement + integer(2) * eps.clone() * radius / (Q::one() - eps);
    let curve = Curve {
        degree: n - 1,
        knots: [vec![0.; n], vec![1.; n]].concat(),
        control_points: poles,
        weights: values,
        periodic: false,
    };
    curve.validate()?;
    Ok((curve, distance))
}

fn pcurve(arc: &Arc, f: &Frame, work: &mut Budget) -> Result<(Curve, Q)> {
    let coordinates = (0..2)
        .map(|k| {
            let [a, b] = &f.domain[k];
            arc.iter()
                .map(|h| {
                    let t = if f.reverse[k] {
                        &h[2] - &h[k]
                    } else {
                        h[k].clone()
                    };
                    &h[2] * a + (b - a) * t
                })
                .collect()
        })
        .collect();
    curve(
        arc.iter().map(|x| x[2].clone()).collect(),
        coordinates,
        work,
    )
}

fn world(arc: &Arc, f: &Frame, work: &mut Budget) -> Result<(Curve, Q)> {
    let mut terms = Vec::new();
    let mut degree = 1;
    for (i, row) in f.height.iter().enumerate() {
        for (j, z) in row.iter().enumerate() {
            if !z.is_zero() {
                terms.push((i, j, z));
                degree = degree.max(i + j);
            }
        }
    }
    let [x, y, w] = [0, 1, 2].map(|k| arc.iter().map(|h| h[k].clone()).collect::<Vec<Q>>());
    let mut denominators = vec![vec![Q::one()], w];
    for k in 2..=degree {
        denominators.push(product(&denominators[k - 1], &denominators[1], work)?);
    }
    let mut z = vec![Q::zero(); 2 * degree + 1];
    for (i, j, c) in terms {
        let mut a = denominators[degree - i - j].clone();
        for _ in 0..i {
            a = product(&a, &x, work)?;
        }
        for _ in 0..j {
            a = product(&a, &y, work)?;
        }
        for (v, p) in z.iter_mut().zip(a) {
            *v += c * p;
        }
    }
    let w = denominators
        .pop()
        .ok_or_else(|| error("Missing conic denominator"))?;
    let mut axis = |k: usize, h: &[Q]| -> Result<Vec<Q>> {
        let v = product(h, &denominators[degree - 1], work)?;
        Ok(v.iter()
            .zip(&w)
            .map(|(p, d)| p * &f.size[k] + d * &f.origin[k])
            .collect())
    };
    let xyz = vec![axis(0, &x)?, axis(1, &y)?, z];
    curve(w, xyz, work)
}

fn lipschitz(f: &Frame) -> Q {
    let mut partial = f.size.clone();
    for (i, row) in f.height.iter().enumerate() {
        for (j, c) in row.iter().enumerate() {
            partial[0] += integer(i) * c.abs();
            partial[1] += integer(j) * c.abs();
        }
    }
    let [u, v] = &f.domain;
    (&partial[0] / (&u[1] - &u[0])).max(&partial[1] / (&v[1] - &v[0]))
}

fn build(
    arc: &Arc,
    frames: [&Frame; 2],
    tol: GraphCurveTolerances,
    work: &mut Budget,
    i: usize,
) -> Result<GraphEdgeCurves> {
    let (spatial, err) = world(arc, frames[0], work)?;
    let (a, du) = pcurve(arc, frames[0], work)?;
    let (b, dv) = pcurve(arc, frames[1], work)?;
    let lift_agreement_upper = [
        upper(&(&err + lipschitz(frames[0]) * &du))?,
        upper(&(&err + lipschitz(frames[1]) * &dv))?,
    ];
    let uv_error_upper = [upper(&du)?, upper(&dv)?];
    ensure(
        lift_agreement_upper.iter().all(|&v| v <= tol.world)
            && uv_error_upper.iter().all(|&v| v <= tol.uv),
        "Conic lift exceeds the requested error budget",
    )?;
    Ok(GraphEdgeCurves {
        original_edge: i,
        world: spatial,
        pcurves: [a, b],
        world_error_upper: upper(&err)?,
        uv_error_upper,
        lift_agreement_upper,
    })
}

fn vertex(out: &mut OpenGraphConic, e: &GraphEdgeCurves, key: Point, last: bool) -> Result<usize> {
    let sample = |c: &Curve| c.control_points[if last { c.degree } else { 0 }].clone();
    let uv = |p: &Curve| <[f64; 2]>::try_from(sample(p)).map_err(|_| error("Invalid UV pole"));
    let native_uv = [uv(&e.pcurves[0])?, uv(&e.pcurves[1])?];
    let world =
        <[f64; 3]>::try_from(sample(&e.world)).map_err(|_| error("Invalid spatial pole"))?;
    let i = out.vertices.len();
    if let Some(j) = out.normalized.iter().position(|x| *x == key) {
        let v = &out.vertices[j];
        ensure(
            v.world == world && v.native_uv == native_uv,
            "Inconsistent conic endpoints",
        )?;
        return Ok(j);
    }
    ensure(
        out.vertices.iter().all(|v| {
            v.world != world && v.native_uv[0] != native_uv[0] && v.native_uv[1] != native_uv[1]
        }),
        "Distinct conic vertices collapsed in storage",
    )?;
    out.normalized.push(key);
    out.vertices.push(GraphCurveVertex {
        original_vertex: i,
        world,
        native_uv,
        world_error_upper: e.world_error_upper,
        uv_error_upper: e.uv_error_upper,
        lift_agreement_upper: e.lift_agreement_upper,
    });
    Ok(i)
}
pub(super) fn publish(
    out: &mut OpenGraphConic,
    section: Vec<Arc>,
    frames: [&Frame; 2],
    tol: GraphCurveTolerances,
    work: &mut Budget,
) -> Result<()> {
    let mut branch = OriginalGraphSSBranch {
        edges: vec![],
        closed: false,
    };
    let mut previous = None;
    for arc in section {
        let i = out.edges.len();
        let e = build(&arc, frames, tol, work, i)?;
        let key = |i: usize| [&arc[i][0] / &arc[i][2], &arc[i][1] / &arc[i][2]];
        let a = vertex(out, &e, key(0), false)?;
        let b = vertex(out, &e, key(2), true)?;
        ensure(
            previous.is_none_or(|j| j == a) && a != b,
            "Disconnected conic branch",
        )?;
        out.endpoints.push([a, b]);
        branch.edges.push(i);
        out.edges.push(e);
        previous = Some(b);
    }
    out.branches.push(branch);
    Ok(())
}
