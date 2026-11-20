//! Continuous exact-coefficient audit for polynomial roof patches in a shared affine chart.
use crate::{Model, TopoId};
use num_rational::BigRational as Q;
use num_traits::{One, Signed, ToPrimitive, Zero};
use nurbs_core::NurbsSurface;
use std::collections::BTreeMap;

type Poly = Vec<Q>;
type Jets = Vec<Vec<Poly>>;
type Point = [Q; 2];
fn q(x: f64) -> Q {
    Q::from_float(x).expect("finite validated CAD coordinate")
}
fn integer(n: usize) -> Q {
    Q::from_integer(n.into())
}
fn choose(n: usize, k: usize) -> Q {
    (0..k).fold(Q::one(), |a, i| a * integer(n - i) / integer(i + 1))
}
fn add_scaled(out: &mut Poly, input: &Poly, scale: &Q) {
    out.resize(out.len().max(input.len()), Q::zero());
    for (v, x) in out.iter_mut().zip(input) {
        *v += x * scale;
    }
}
fn product(a: &Poly, b: &Poly) -> Poly {
    let mut out = vec![Q::zero(); a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] += x * y;
        }
    }
    out
}
fn bound(p: &Poly) -> Q {
    let n = p
        .iter()
        .rposition(|coefficient| !coefficient.is_zero())
        .unwrap_or(0);
    (0..=n)
        .map(|i| {
            (0..=i)
                .map(|j| &p[j] * choose(i, j) / choose(n, j))
                .sum::<Q>()
                .abs()
        })
        .max()
        .unwrap()
}
// Repeated Bernstein recurrence along the authored straight trim, in power basis.
fn basis(n: usize, a: &Q, b: &Q) -> Vec<Poly> {
    let t = vec![a.clone(), b - a];
    let complement = vec![Q::one() - a, a - b];
    let mut row = vec![vec![Q::one()]];
    for _ in 0..n {
        let mut next = vec![vec![]; row.len() + 1];
        for (i, p) in row.iter().enumerate() {
            add_scaled(&mut next[i], &product(p, &complement), &Q::one());
            add_scaled(&mut next[i + 1], &product(p, &t), &Q::one());
        }
        row = next;
    }
    row
}
fn jets(s: &NurbsSurface, ends: &[Point; 2], inv: &[Q; 4]) -> Jets {
    let [a, b, c, d] = inv;
    let two = integer(2);
    let coeffs = [
        vec![Q::one()],
        vec![a.clone(), c.clone()],
        vec![b.clone(), d.clone()],
        vec![a * a, &two * a * c, c * c],
        vec![a * b, a * d + b * c, c * d],
        vec![b * b, &two * b * d, d * d],
    ];
    let mut result = vec![vec![vec![Q::zero()]; 6]; 3];
    for (component, orders) in [
        [(0, 0)].as_slice(),
        &[(1, 0), (0, 1)],
        &[(1, 0), (0, 1)],
        &[(2, 0), (1, 1), (0, 2)],
        &[(2, 0), (1, 1), (0, 2)],
        &[(2, 0), (1, 1), (0, 2)],
    ]
    .iter()
    .enumerate()
    {
        for (&(u, v), factor) in orders.iter().zip(&coeffs[component]) {
            if factor.is_zero() || u > s.degree_u || v > s.degree_v {
                continue;
            }
            let bu = basis(s.degree_u - u, &ends[0][0], &ends[1][0]);
            let bv = basis(s.degree_v - v, &ends[0][1], &ends[1][1]);
            let scale = factor
                * choose(s.degree_u, u)
                * choose(s.degree_v, v)
                * integer(if u == 2 || v == 2 { 2 } else { 1 });
            for (i, pu) in bu.iter().enumerate() {
                for (j, pv) in bv.iter().enumerate() {
                    let basis = product(pu, pv);
                    for k in 0..3 {
                        let mut diff = Q::zero();
                        for h in 0..=u {
                            for l in 0..=v {
                                let term = q(s.control_points[i + h][j + l][k])
                                    * choose(u, h)
                                    * choose(v, l);
                                if (u + v - h - l) % 2 == 0 {
                                    diff += term
                                } else {
                                    diff -= term
                                }
                            }
                        }
                        add_scaled(&mut result[k][component], &basis, &(&scale * diff));
                    }
                }
            }
        }
    }
    result
}

/// Propose a frame from the bottom patch. Its suitability is proven separately
/// by the projection norm and Jacobian tests over every seam.
pub struct RoofSeamCheck {
    pub edge: usize,
    pub edge_id: TopoId,
    pub position_mm: f64,
    pub normal: f64,
    pub curvature_per_mm: f64,
    pub position_passed: bool,
    pub normal_passed: bool,
    pub curvature_passed: bool,
}
impl RoofSeamCheck {
    pub fn passed(&self) -> bool {
        self.position_passed && self.normal_passed && self.curvature_passed
    }
}
pub fn inspect_six_arm_seams(
    model: &Model,
) -> Result<Vec<RoofSeamCheck>, Box<dyn std::error::Error>> {
    model.validate_topology()?;
    let layout = crate::region_replacement::six_arm_seam_layout(model)?;
    let cap = &model.faces[layout.floor].surface;
    cap.validate()?;
    if cap.degree_u != 1 || cap.degree_v != 1 || cap.control_points[0][0].len() != 3 {
        return Err("Missing bilinear bottom chart".into());
    }
    let origin = &cap.control_points[0][0];
    let mut frame = [[0.; 4]; 4];
    for (axis, point) in [&cap.control_points[1][0], &cap.control_points[0][1]]
        .iter()
        .enumerate()
    {
        let direction: [f64; 3] = std::array::from_fn(|i| point[i] - origin[i]);
        let length = direction[0].hypot(direction[1]).hypot(direction[2]);
        if !length.is_finite() || length == 0. {
            return Err("Singular bottom chart".into());
        }
        for k in 0..3 {
            frame[k][axis] = direction[k] / length;
        }
    }
    inspect(model, None, frame, &layout.roof)
}

pub fn inspect_with_reference(
    model: &Model,
    reference: &Model,
    rotation: [[f64; 4]; 4],
) -> Result<Vec<RoofSeamCheck>, Box<dyn std::error::Error>> {
    inspect(
        model,
        Some(reference),
        rotation,
        &(0..25).collect::<Vec<_>>(),
    )
}

fn inspect(
    model: &Model,
    reference: Option<&Model>,
    rotation: [[f64; 4]; 4],
    roof: &[usize],
) -> Result<Vec<RoofSeamCheck>, Box<dyn std::error::Error>> {
    let require = |ok| {
        if ok {
            Ok(())
        } else {
            Err("Unsupported roof topology, chart or regularity")
        }
    };
    model.validate_topology()?;
    if let Some(r) = reference {
        r.validate_topology()?;
    }
    require(
        rotation.iter().flatten().all(|v| v.is_finite())
            && model.tolerance_mm.is_finite()
            && model.tolerance_mm > 0.,
    )?;
    require(model.faces.len() == 32 && reference.is_none_or(|r| r.faces.len() == 32))?;
    require(
        (0..2)
            .flat_map(|i| (0..3).map(move |k| q(rotation[k][i]).pow(2)))
            .sum::<Q>()
            <= integer(4),
    )?;
    let mut seams = BTreeMap::<usize, Vec<([Point; 2], Jets)>>::new();
    for &i in roof {
        let face = &model.faces[i];
        let original = reference.map_or(face, |r| &r.faces[i]);
        let s = &face.surface;
        let r = &original.surface;
        s.validate()?;
        r.validate()?;
        require(
            [s, r]
                .iter()
                .all(|patch| patch.control_points[0][0].len() == 3),
        )?;
        require(
            s.degree_u <= 8
                && s.degree_v <= 8
                && !s.periodic_u
                && !s.periodic_v
                && s.weights.iter().flatten().all(|w| *w == 1.)
                && face.holes.is_empty()
                && original.holes.is_empty(),
        )?;
        let mut domain = Vec::new();
        for (n, knots, expected) in [
            (s.degree_u, &s.knots_u, &r.knots_u),
            (s.degree_v, &s.knots_v, &r.knots_v),
        ] {
            require(
                knots == expected
                    && knots.len() == 2 * (n + 1)
                    && knots[..=n].iter().all(|x| *x == knots[0])
                    && knots[n + 1..].iter().all(|x| *x == knots[n + 1])
                    && knots[n + 1] > knots[0],
            )?;
            domain.push((q(knots[0]), q(knots[n + 1]) - q(knots[0])));
        }
        let origin = &r.control_points[0][0];
        let axis = |p: &Vec<f64>| -> Point {
            if reference.is_some() {
                return [q(p[0]) - q(origin[0]), q(p[1]) - q(origin[1])];
            }
            std::array::from_fn(|j| {
                (0..3)
                    .map(|k| (q(p[k]) - q(origin[k])) * q(rotation[k][j]))
                    .sum()
            })
        };
        let u = axis(&r.control_points.last().unwrap()[0]);
        let v = axis(r.control_points[0].last().unwrap());
        let det = &u[0] * &v[1] - &u[1] * &v[0];
        require(det > Q::zero())?;
        let inv = [&v[1] / &det, -&v[0] / &det, -&u[1] / &det, &u[0] / &det];
        let edges = &model.loops[face.outer].coedges;
        if let Some(r) = reference {
            require(edges == &r.loops[original.outer].coedges)?;
        }
        for co in edges {
            let p = &co.pcurve;
            p.validate()?;
            require(p.control_points[0].len() == 2)?;
            require(
                co.trim().is_none()
                    && p.degree == 1
                    && p.knots == [0., 0., 1., 1.]
                    && p.weights == [1., 1.]
                    && !p.periodic,
            )?;
            let mut ends: [Point; 2] = std::array::from_fn(|i| {
                std::array::from_fn(|k| (q(p.control_points[i][k]) - &domain[k].0) / &domain[k].1)
            });
            require(
                ends.iter()
                    .flatten()
                    .all(|x| x >= &Q::zero() && x <= &Q::one()),
            )?;
            let mut xy: [Point; 2] = std::array::from_fn(|i| {
                std::array::from_fn(|k| q(origin[k]) + &u[k] * &ends[i][0] + &v[k] * &ends[i][1])
            });
            require(xy[0] != xy[1])?;
            if reference.map_or(co.reversed, |_| xy[0] > xy[1]) {
                xy.swap(0, 1);
                ends.swap(0, 1);
            }
            seams
                .entry(co.edge)
                .or_default()
                .push((xy, jets(s, &ends, &inv)));
        }
    }
    let mut checks = Vec::new();
    for (edge, sides) in seams {
        if sides.len() == 1 {
            continue;
        }
        require(sides.len() == 2 && (reference.is_none() || sides[0].0 == sides[1].0))?;
        // Each directed trim must also track its stored spatial edge over the
        // entire normalized clock. A coincident pair on a misplaced edge fails.
        let mut ownership = Q::zero();
        if reference.is_none() {
            let curve = &model.edges[edge].curve;
            curve.validate()?;
            let n = curve.degree;
            require(
                n <= 16
                    && !curve.periodic
                    && curve.control_points.len() == n + 1
                    && curve.control_points[0].len() == 3
                    && curve.weights.iter().all(|w| *w == 1.)
                    && curve.knots[..=n].iter().all(|k| *k == curve.knots[0])
                    && curve.knots[n + 1..]
                        .iter()
                        .all(|k| *k == curve.knots[n + 1]),
            )?;
            let weights = basis(n, &Q::zero(), &Q::one());
            for (_, side) in &sides {
                let mut error = Q::zero();
                for (k, axis) in side.iter().enumerate() {
                    let mut difference = axis[0].clone();
                    for (weight, pole) in weights.iter().zip(&curve.control_points) {
                        add_scaled(&mut difference, weight, &-q(pole[k]));
                    }
                    error += bound(&difference);
                }
                ownership = ownership.max(error);
            }
        }
        let delta = |indices: &[usize]| -> Q {
            let mut total = Q::zero();
            for k in 0..3 {
                for &i in indices {
                    let mut p = sides[0].1[k][i].clone();
                    add_scaled(&mut p, &sides[1].1[k][i], &-Q::one());
                    total += bound(&p);
                }
            }
            total
        };
        let mut tangent = Q::zero();
        let mut hessian = Q::zero();
        for (_, j) in &sides {
            let mut defect = Q::zero();
            for i in 0..2 {
                for col in 0..2 {
                    let mut p = vec![-integer(usize::from(i == col))];
                    for k in 0..3 {
                        add_scaled(&mut p, &j[k][1 + col], &q(rotation[k][i]));
                    }
                    defect += bound(&p);
                }
            }
            require(defect <= Q::one() / integer(10))?;
            let norm = |indices: &[usize]| {
                j.iter()
                    .flat_map(|axis| indices.iter().map(move |&i| bound(&axis[i])))
                    .sum::<Q>()
            };
            tangent = tangent.max(norm(&[1, 2]));
            hessian = hessian.max(norm(&[3, 4, 4, 5]));
        }
        // The projected Jacobian differs from I by at most 1/10, and the
        // projection norm is <= 2. Both chart Jacobians have sigma_min >= 9/20.
        let sigma = integer(9) / integer(20);
        let first = delta(&[1, 2]);
        let position = delta(&[0]).max(ownership);
        let normal = integer(4) * tangent * &first / sigma.pow(2);
        // Pull the second fundamental form back to world space with D+.
        // ||D1+ - D2+|| <= 2 ||D1-D2|| / sigma_min^2 for full-column-rank D.
        let tensor = (delta(&[3, 4, 4, 5]) + &hessian * &normal) / sigma.pow(2)
            + integer(4) * hessian * first / sigma.pow(3);
        checks.push(RoofSeamCheck {
            edge,
            edge_id: model.1.edges[edge],
            position_passed: position <= q(model.tolerance_mm),
            normal_passed: normal <= q(1e-7),
            curvature_passed: tensor <= q(1e-6),
            position_mm: position
                .to_f64()
                .filter(|v| v.is_finite())
                .ok_or("Position overflow")?,
            normal: normal
                .to_f64()
                .filter(|v| v.is_finite())
                .ok_or("Normal overflow")?,
            curvature_per_mm: tensor
                .to_f64()
                .filter(|v| v.is_finite())
                .ok_or("Curvature overflow")?,
        });
    }
    require(checks.len() == 45)?;
    Ok(checks)
}
