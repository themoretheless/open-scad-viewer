//! A sufficient whole-volume embedding test for the rulings joining two charts.
//!
//! Let F(u,v,t) = (1-t) S(u,v) + t T(u,v). Choose ONE real linear map P
//! for the entire domain. If sym(P DF) is positive definite everywhere,
//! then P F is strictly monotone. Integrate its directional derivative along
//! the segment joining any two parameters. The scalar product with their
//! difference is strictly positive, so the images cannot coincide. This
//! works across C0 knots: split the segment there and use either one-sided
//! tangent along the knot. Inside a cell DF is affine in t and the cone of
//! positive definite matrices is convex. Enclosing t=0 and t=1 is enough.
//!
//! A positive result certifies both rank and global one-to-one mapping. A
//! failed enclosure is inconclusive. There is no sampled fallback.
use crate::{
    Result, check, distance_bounds::Interval as I, surface::Surface, surface_measure::jets,
};

type Vector = [I; 3];
type Matrix = [Vector; 3];
type Rectangle = [[f64; 2]; 2];

#[derive(Clone, Debug, PartialEq)]
pub struct RuledVolumeReport {
    /// Sign of the Jacobian with axes (u, v, source-to-cap). None means unresolved.
    pub orientation: Option<i8>,
    /// Each original or bisected rectangle tested, including inconclusive tests.
    pub cells: usize,
    /// One unresolved subset in the original chart coordinates, for all t.
    pub unresolved_cell: Option<Rectangle>,
}

fn dot(a: Vector, b: Vector) -> Result<I> {
    a[0].mul(b[0])?.add(a[1].mul(b[1])?)?.add(a[2].mul(b[2])?)
}

fn determinant([a, b, c]: Matrix) -> Result<I> {
    let mut cross = [I::point(0.); 3];
    for (k, x) in cross.iter_mut().enumerate() {
        let i = (k + 1) % 3;
        let j = (k + 2) % 3;
        *x = b[i].mul(c[j])?.sub(b[j].mul(c[i])?)?;
    }
    dot(a, cross)
}

// A floating point proposal only. Even a poor choice is safe because all
// inequalities (including the orientation of P) use outward bounds.
fn frame(a: &Surface, b: &Surface, domain: Rectangle) -> Result<Option<(Matrix, i8)>> {
    let [u, v] = domain.map(|[l, h]| l.midpoint(h));
    let a = a.evaluate_validated(u, v)?;
    let b = b.evaluate_validated(u, v)?;
    let (Some((au, av)), Some((bu, bv))) = (a.first_derivatives(), b.first_derivatives()) else {
        return Ok(None);
    };
    let raw: [[f64; 3]; 3] = [
        std::array::from_fn(|k| au[k].midpoint(bu[k])),
        std::array::from_fn(|k| av[k].midpoint(bv[k])),
        std::array::from_fn(|k| b.point[k] - a.point[k]),
    ];
    if !raw.iter().flatten().all(|v| v.is_finite()) {
        return Ok(None);
    }
    let p = raw.map(|r| r.map(I::point));
    let det = determinant(p)?;
    Ok(if det.lo > 0. {
        Some((p, 1))
    } else if det.hi < 0. {
        Some((p, -1))
    } else {
        None
    })
}

fn positive(
    p: Matrix,
    cache: &mut jets::FirstStableSpanCache<'_>,
    span: [usize; 2],
    rect: Rectangle,
    widths: [I; 2],
    d: Vector,
) -> Result<bool> {
    let [_, mut u, mut v] = cache.calculate(span, rect)?;
    // Jets are derivatives in the original normalized *span*, not in the
    // current subrectangle. Restore the single global chart on both axes.
    for k in 0..3 {
        u[k] = u[k].div(widths[0])?;
        v[k] = v[k].div(widths[1])?;
    }
    let columns = [u, v, d];
    let mut m = [[I::point(0.); 3]; 3];
    for i in 0..3 {
        m[i][i] = dot(p[i], columns[i])?;
        if m[i][i].lo <= 0. {
            return Ok(false);
        }
        for j in 0..i {
            m[i][j] = dot(p[i], columns[j])?
                .add(dot(p[j], columns[i])?)?
                .mul(I::point(0.5))?;
            m[j][i] = m[i][j];
        }
    }
    // Sylvester's criterion. Each minor is strictly separated from zero.
    Ok(m[0][0].mul(m[1][1])?.sub(m[0][1].mul(m[0][1])?)?.lo > 0. && determinant(m)?.lo > 0.)
}

fn axis(degree: usize, n: usize, k: &[f64]) -> Result<Vec<usize>> {
    check(
        (1..=16).contains(&degree)
            && k[..=degree].iter().all(|&x| x == k[degree])
            && k[n..].iter().all(|&x| x == k[n])
            && (1..n).all(|i| k[i] < k[i + degree]),
        "Ruled volume needs clamped continuous splines of degree 1..16",
    )?;
    Ok((degree..n).filter(|&i| k[i] < k[i + 1]).collect())
}

fn halves(r: Rectangle, full: Rectangle, depth: usize) -> Option<[Rectangle; 2]> {
    if depth >= 48 {
        return None;
    }
    let size = |i: usize| (r[i][1] - r[i][0]) / (full[i][1] - full[i][0]);
    let choice = usize::from(size(1) > size(0));
    for i in [choice, 1 - choice] {
        let mid = r[i][0].midpoint(r[i][1]);
        if r[i][0] < mid && mid < r[i][1] {
            let mut pair = [r; 2];
            pair[0][i][1] = mid;
            pair[1][i][0] = mid;
            return Some(pair);
        }
    }
    None
}

/// Inspect the image of the entire closed parameter box between two identically
/// based positive rational 3D charts. The number of tested UV cells is bounded
/// by `max_cells` (1..100000). A proof covers the faces, edges and interior.
/// It says nothing about prescribed normal distance or a separately sewn B-rep.
pub fn inspect_ruled_volume(
    source: &Surface,
    cap: &Surface,
    max_cells: usize,
) -> Result<RuledVolumeReport> {
    check(
        (1..=100_000).contains(&max_cells),
        "Invalid ruled-volume cell budget",
    )?;
    source.validate()?;
    cap.validate()?;
    check(
        !source.periodic_u
            && !source.periodic_v
            && !cap.periodic_u
            && !cap.periodic_v
            && source.degree_u == cap.degree_u
            && source.degree_v == cap.degree_v
            && source.knots_u == cap.knots_u
            && source.knots_v == cap.knots_v
            && source.weights == cap.weights
            && source.weights.iter().flatten().all(|&w| w > 0.)
            && [source, cap]
                .into_iter()
                .all(|s| s.control_points.iter().flatten().all(|p| p.len() == 3)),
        "Ruled volume needs the same nonperiodic positive rational 3D basis",
    )?;
    let ku = &source.knots_u;
    let kv = &source.knots_v;
    let us = axis(source.degree_u, source.control_points.len(), ku)?;
    let vs = axis(source.degree_v, source.control_points[0].len(), kv)?;
    let rectangle = |i: usize, j: usize| [[ku[i], ku[i + 1]], [kv[j], kv[j + 1]]];
    let domain = rectangle(us[us.len() / 2], vs[vs.len() / 2]);
    let unresolved = |cells, cell| {
        Ok(RuledVolumeReport {
            orientation: None,
            cells,
            unresolved_cell: Some(cell),
        })
    };
    let Some((p, orientation)) = frame(source, cap, domain)? else {
        return unresolved(0, domain);
    };
    let mut a = jets::FirstStableSpanCache::new(source);
    let mut b = jets::FirstStableSpanCache::new(cap);
    let mut cells = 0;
    let mut pending = Vec::new();
    for i in us {
        for &j in &vs {
            let span = [i, j];
            let full = rectangle(i, j);
            let widths = [
                I::point(ku[i + 1]).sub(I::point(ku[i]))?,
                I::point(kv[j + 1]).sub(I::point(kv[j]))?,
            ];
            pending.push((full, 0));
            while let Some((rect, depth)) = pending.pop() {
                if cells == max_cells {
                    return unresolved(cells, rect);
                }
                cells += 1;
                let d =
                    jets::calculate_partial_stable_difference(cap, source, span, rect, 0)?[0][0];
                if positive(p, &mut a, span, rect, widths, d)?
                    && positive(p, &mut b, span, rect, widths, d)?
                {
                    continue;
                }
                let Some([left, right]) = halves(rect, full, depth) else {
                    return unresolved(cells, rect);
                };
                pending.push((right, depth + 1));
                pending.push((left, depth + 1));
            }
        }
    }
    Ok(RuledVolumeReport {
        orientation: Some(orientation),
        cells,
        unresolved_cell: None,
    })
}
