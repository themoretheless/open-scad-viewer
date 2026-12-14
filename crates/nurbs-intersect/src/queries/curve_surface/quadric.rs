//! Automatic quadric-graph recognition for singular and boundary cells.
//! Interpolation supplies a candidate only. The entire original tensor net
//! must satisfy the exact implicit identity, the projected chart must be a
//! bijection, and each original curve span must have a complete root census.
use super::curved::Root;
use super::*;
use num_rational::BigRational as Q;
use num_traits::{One, ToPrimitive, Zero};
use nurbs_core::intersection::certified_curve_surface::original_quadric_graph_contacts;

type Matrix = [[f64; 4]; 4];
type Basis = Vec<(usize, Q)>;

/// Exact nonzero B-spline basis at the two endpoints and the midpoint. The
/// work is bounded by the graph owner's original degree and pole limits.
fn basis(knots: &[f64], p: usize, n: usize) -> Option<[Basis; 3]> {
    if !(1..=8).contains(&p)
        || n > 256
        || knots[..=p].iter().any(|k| *k != knots[p])
        || knots[n..].iter().any(|k| *k != knots[n])
    {
        return None;
    }
    let x = (Q::from_float(knots[p])? + Q::from_float(knots[n])?) / Q::from_integer(2.into());
    let span = (p..n).find(|&i| Q::from_float(knots[i + 1]).is_some_and(|k| x < k))?;
    let mut a = vec![Q::one()];
    for degree in 1..=p {
        let mut next = vec![Q::zero(); degree + 1];
        for (j, b) in a.iter().enumerate() {
            let i = span + 1 - degree + j;
            let left = Q::from_float(knots[i])?;
            let right = Q::from_float(knots[i + degree])?;
            if right <= left {
                return None;
            }
            let term = b * (&x - &left) / (&right - left);
            next[j] += b - &term;
            next[j + 1] += term;
        }
        a = next;
    }
    Some([
        vec![(0, Q::one())],
        (span - p..=span).zip(a).collect(),
        vec![(n - 1, Q::one())],
    ])
}

fn samples(s: &Surface) -> Option<Vec<[Q; 4]>> {
    let u = basis(&s.knots_u, s.degree_u, s.control_points.len())?;
    let v = basis(&s.knots_v, s.degree_v, s.control_points[0].len())?;
    let mut points = Vec::with_capacity(9);
    for row in &u {
        for col in &v {
            let mut h: [Q; 4] = std::array::from_fn(|_| Q::zero());
            for (i, a) in row {
                for (j, b) in col {
                    let w = a * b * Q::from_float(s.weights[*i][*j])?;
                    for (t, &x) in h.iter_mut().zip(&s.control_points[*i][*j]) {
                        *t += Q::from_float(x)? * &w;
                    }
                    h[3] += w;
                }
            }
            points.push(h);
        }
    }
    Some(points)
}

fn propose(points: &[[Q; 4]], [x, y, z]: [usize; 3]) -> Option<Matrix> {
    // f(X,Y,Z) = a X² + b XY + c Y² + d X + e Y + f - Z
    let mut rows: Vec<_> = points
        .iter()
        .map(|p| {
            let (u, v, w) = (&p[x], &p[y], &p[3]);
            [u * u, u * v, v * v, u * w, v * w, w * w, &p[z] * w]
        })
        .collect();
    for col in 0..6 {
        let pivot = (col..rows.len()).find(|&i| !rows[i][col].is_zero())?;
        rows.swap(col, pivot);
        let d = rows[col][col].clone();
        for q in &mut rows[col][col..] {
            *q /= &d;
        }
        let normalized = rows[col].clone();
        for (i, row) in rows.iter_mut().enumerate() {
            if i == col || row[col].is_zero() {
                continue;
            }
            let scale = row[col].clone();
            for j in col..=6 {
                row[j] -= &normalized[j] * &scale;
            }
        }
    }
    if rows[6..].iter().any(|r| !r[6].is_zero()) {
        return None;
    }
    // Clear denominators before narrowing. Never round an implicit coefficient.
    let mut scale = Q::one();
    for r in &rows[..6] {
        scale *= Q::from_integer((&r[6] * &scale).denom().clone());
    }
    let narrow = |q: Q| {
        let v = q.to_f64()?;
        (Q::from_float(v)? == q).then_some(v)
    };
    let mut m = [[0.; 4]; 4];
    for (i, [a, b]) in [[x, x], [x, y], [y, y], [x, 3], [y, 3], [3, 3]]
        .into_iter()
        .enumerate()
    {
        let coefficient = narrow(&rows[i][6] * &scale)?;
        m[a][b] = if a == b {
            coefficient
        } else {
            coefficient * 0.5
        };
        m[b][a] = m[a][b];
    }
    m[z][3] = -0.5 * narrow(scale)?;
    m[3][z] = m[z][3];
    Some(m)
}

pub(super) fn contacts(
    c: &Curve,
    s: &Surface,
    options: Options,
    used: &mut usize,
) -> Result<Option<Vec<Root>>> {
    if c.degree > 25 || c.control_points.len() > 256 || options.max_boxes - *used < 64 {
        return Ok(None);
    }
    let Some(net) = samples(s) else {
        return Ok(None);
    };
    *used += 9;
    for axes in [[0, 1, 2], [0, 2, 1], [1, 2, 0]] {
        if *used >= options.max_boxes {
            break;
        }
        *used += 1;
        let Some(matrix) = propose(&net, axes) else {
            continue;
        };
        let remaining = options.max_boxes - *used;
        if remaining == 0 {
            break;
        }
        let budget = (remaining as u64 * 128).min(cad_predicates::MAX_WORK);
        let report = match original_quadric_graph_contacts(
            c,
            s,
            matrix,
            &[],
            options.parameter_tolerance * 0.125,
            remaining,
            budget,
        ) {
            Ok(r) => r,
            Err(e) if e.code == nurbs_numerics::INVALID_INPUT => continue,
            Err(e) if e.code == nurbs_numerics::RESOURCE_LIMIT => {
                *used = options.max_boxes;
                break;
            }
            Err(e) => return Err(e),
        };
        let spans = report.carrier.as_ref().map_or(0, |r| r.spans);
        *used += spans.max(report.exact_work.div_ceil(128) as usize);
        if !report.target_graph_proven || !report.complete {
            continue;
        }
        let mut roots = Vec::new();
        for hit in report.contacts {
            let Some(&m) = hit.multiplicities.first() else {
                return Ok(None);
            };
            if m == 0 || hit.multiplicities.iter().any(|&x| x != m) {
                return Ok(None);
            }
            let boundary = hit
                .parameter_box
                .iter()
                .zip([
                    c.domain(),
                    [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
                    [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
                ])
                .any(|(b, d)| b[0] == b[1] && d.contains(&b[0]));
            let contact = if m > 1 {
                Contact::Tangent {
                    multiplicity: m as u32,
                }
            } else if boundary {
                Contact::Boundary
            } else {
                Contact::Transverse
            };
            roots.push(Root {
                parameters: hit.parameter_box,
                position: hit.position_bounds,
                contact,
                orientation: None,
            });
        }
        return Ok(Some(roots));
    }
    Ok(None)
}
