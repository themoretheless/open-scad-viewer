//! Exact clipping along straight preimages of surface knot lines.
//! The parameter map and its boundary may be nonlinear rational curves.
use super::*;
fn affine(h: &Net, axis: usize, work: &mut Work) -> Result<Option<[Q; 3]>> {
    let c = bernstein::corners(h).map(|p| p[axis].clone());
    let linear = vec![vec![c[0].clone(), c[2].clone()], vec![c[1].clone()]];
    let one = vec![vec![Q::one(), Q::one()], vec![Q::one()]];
    let lhs = bernstein::product(&bernstein::scalar(h, axis), &one, work)?;
    let rhs = bernstein::product(&bernstein::scalar(h, 3), &linear, work)?;
    Ok((lhs == rhs).then_some(c))
}
fn clip_line(
    poly: Vec<P>,
    values: &[Q; 3],
    limit: &Q,
    lower: bool,
    work: &mut Work,
) -> Result<Vec<P>> {
    let value = |p: &P| {
        &values[0] + (&values[1] - &values[0]) * &p[0] + (&values[2] - &values[0]) * &p[1] - limit
    };
    let mut out = Vec::new();
    for (a, b) in poly
        .iter()
        .zip(poly.iter().cycle().skip(1))
        .take(poly.len())
    {
        work.charge(1)?;
        let (va, vb) = (value(a), value(b));
        let inside = |v: &Q| {
            if lower {
                *v >= Q::zero()
            } else {
                *v <= Q::zero()
            }
        };
        let (ia, ib) = (inside(&va), inside(&vb));
        if ia {
            out.push(a.clone());
        }
        if ia != ib {
            let t = &va / (&va - &vb);
            out.push(std::array::from_fn(|k| &a[k] + &t * (&b[k] - &a[k])));
        }
    }
    out.dedup();
    if out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    Ok(out)
}
// The interval is only a proposal source. Substitution below must prove
// the recovered rational is a zero of the original edge polynomial.
fn rational_between(mut lo: Q, mut hi: Q, work: &mut Work) -> Result<Q> {
    let mut prefixes = Vec::new();
    let mut result = loop {
        work.charge(1)?;
        let integer = lo.ceil();
        if integer <= hi {
            break integer;
        }
        let prefix = lo.floor();
        lo -= &prefix;
        hi -= &prefix;
        (lo, hi) = (hi.recip(), lo.recip());
        prefixes.push(prefix);
    };
    for prefix in prefixes.into_iter().rev() {
        result = prefix + result.recip();
    }
    Ok(result)
}

// Exact roots on the triangle edges propose a line. Containment of
// every resulting Bernstein triangle is checked again during composition.
fn knot_cut(uv: &Net, axis: usize, knot: &Q, work: &mut Work) -> Result<Option<[Q; 3]>> {
    let residual = |p: &sb::H| &p[axis] - knot * &p[3];
    work.charge(uv.iter().map(Vec::len).sum())?;
    if uv.iter().flatten().all(|p| residual(p) >= Q::zero()) {
        return Ok(Some(std::array::from_fn(|_| Q::one())));
    }
    if uv.iter().flatten().all(|p| residual(p) <= Q::zero()) {
        return Ok(Some(std::array::from_fn(|_| -Q::one())));
    }
    let triangle = [
        [Q::zero(), Q::zero()],
        [Q::one(), Q::zero()],
        [Q::zero(), Q::one()],
    ];
    let mut points = BTreeSet::new();
    for (i, edge) in bernstein::edges(uv).iter().enumerate() {
        let equation = edge.iter().map(residual).collect::<Vec<_>>();
        if equation.iter().all(Q::is_zero) {
            return Ok(None);
        }
        let polynomial = nonlinear_cancel::power(&equation, work)?;
        for [lo, hi] in crate::profile_certificate::atlas_roots::roots(&polynomial)? {
            let root = if lo == hi {
                lo
            } else {
                let candidate = rational_between(lo, hi, work)?;
                work.charge(polynomial.len())?;
                let residual = polynomial
                    .iter()
                    .rev()
                    .fold(Q::zero(), |value, coefficient| {
                        value * &candidate + coefficient
                    });
                if !residual.is_zero() {
                    return Ok(None);
                }
                candidate
            };
            let a = &triangle[i];
            let b = &triangle[(i + 1) % 3];
            points.insert(std::array::from_fn::<_, 2, _>(|k| {
                &a[k] + &root * (&b[k] - &a[k])
            }));
        }
    }
    let [a, b]: [[Q; 2]; 2] = match points.into_iter().collect::<Vec<_>>().try_into() {
        Ok(points) => points,
        Err(_) => return Ok(None),
    };
    let mut line =
        triangle.map(|p| (&b[0] - &a[0]) * (&p[1] - &a[1]) - (&b[1] - &a[1]) * (&p[0] - &a[0]));
    let source = bernstein::corners(uv).map(|p| &p[axis] - knot);
    let Some(index) = (0..3).find(|&i| !line[i].is_zero() && !source[i].is_zero()) else {
        return Ok(None);
    };
    if line[index].is_positive() != source[index].is_positive() {
        line = line.map(|q| -q);
    }
    Ok(Some(line))
}

pub(super) fn charts(
    s: &crate::Surface,
    uv: &Net,
    us: &[[Q; 2]],
    vs: &[[Q; 2]],
    work: &mut Work,
) -> Result<Vec<Net>> {
    let affine = [affine(uv, 0, work)?, affine(uv, 1, work)?];
    let mut cuts = [BTreeMap::new(), BTreeMap::new()];
    for (axis, ranges) in [us, vs].iter().enumerate() {
        if affine[axis].is_some() || ranges.iter().any(|r| contained(uv, axis, r)) {
            continue;
        }
        for knot in ranges.iter().flat_map(|range| range.iter()) {
            if cuts[axis].contains_key(knot) {
                continue;
            }
            let line = knot_cut(uv, axis, knot, work)?.ok_or_else(|| {
                fail("nonlinear knot-line pullback needs an algebraic branch partition")
            })?;
            cuts[axis].insert(knot.clone(), line);
        }
    }
    let triangle = vec![
        [Q::zero(), Q::zero(), Q::zero()],
        [Q::one(), Q::zero(), Q::zero()],
        [Q::zero(), Q::one(), Q::zero()],
    ];
    let mut covered = Q::zero();
    let mut result = Vec::new();
    for u in us {
        for v in vs {
            let mut poly = triangle.clone();
            for (axis, range) in [u, v].iter().enumerate() {
                if let Some(values) = &affine[axis] {
                    poly = clip_line(poly, values, &range[0], true, work)?;
                    poly = clip_line(poly, values, &range[1], false, work)?;
                } else if !cuts[axis].is_empty() {
                    poly = clip_line(poly, &cuts[axis][&range[0]], &Q::zero(), true, work)?;
                    poly = clip_line(poly, &cuts[axis][&range[1]], &Q::zero(), false, work)?;
                } else if !contained(uv, axis, range) {
                    poly.clear();
                }
            }
            for i in 1..poly.len().saturating_sub(1) {
                let p = [poly[0].clone(), poly[i].clone(), poly[i + 1].clone()];
                let area = (&p[1][0] - &p[0][0]) * (&p[2][1] - &p[0][1])
                    - (&p[1][1] - &p[0][1]) * (&p[2][0] - &p[0][0]);
                if area.is_zero() {
                    continue;
                }
                if area < Q::zero() {
                    return Err(fail("curved knot pullback reversed a parameter triangle"));
                }
                covered += area;
                let vertices = p.map(|p| [Q::one() - &p[0] - &p[1], p[0].clone(), p[1].clone()]);
                let child = bernstein::restrict(uv, vertices, work)?;
                result.push(compose_cell(s, &child, u, v, work)?);
                if result.len() > 512 {
                    return Err(fail("curved knot pullback triangle budget exceeded"));
                }
            }
        }
    }
    if covered != Q::one() {
        return Err(fail(
            "curved knot pullback leaves a gap in the parameter disk",
        ));
    }
    Ok(result)
}
fn contained(uv: &Net, axis: usize, r: &[Q; 2]) -> bool {
    uv.iter()
        .flatten()
        .all(|p| p[axis] >= &r[0] * &p[3] && p[axis] <= &r[1] * &p[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonlinear_coordinate_clips_at_its_exact_straight_preimage() {
        // u=(x+x²)/2 at x=1/2, and u=(5x+3x²)/8 at x=1/3.
        for (knot_value, middle) in [(0.375, 0.25), (0.25, 0.3125)] {
            let mut surface = crate::cuboid([0.; 3], [1.; 3]).unwrap().faces[0]
                .surface
                .clone();
            surface.knots_u = vec![0., 0., knot_value, 1., 1.];
            // This middle row is not a knot insertion into an affine surface.
            surface.control_points.insert(
                1,
                vec![vec![knot_value, 0., 0.25], vec![knot_value, 1., 0.25]],
            );
            surface.weights.insert(1, vec![1.; 2]);
            let uv: Net = (0..=2)
                .map(|i| {
                    (0..=2 - i)
                        .map(|j| {
                            [
                                [Q::zero(), Q::from_float(middle).unwrap(), Q::one()][i].clone(),
                                Q::new(j.into(), 2.into()),
                                Q::zero(),
                                Q::one(),
                            ]
                        })
                        .collect()
                })
                .collect();
            let knot = Q::from_float(knot_value).unwrap();
            if knot_value == 0.375 {
                // The same map reaches 1/4 at an irrational parameter.
                assert!(
                    knot_cut(&uv, 0, &Q::new(1.into(), 4.into()), &mut Work::default())
                        .unwrap()
                        .is_none()
                );
            }
            let ranges = [[Q::zero(), knot.clone()], [knot, Q::one()]];
            let mut work = Work::default();
            let charts =
                charts(&surface, &uv, &ranges, &[[Q::zero(), Q::one()]], &mut work).unwrap();
            assert_eq!(charts.len(), 3);
            assert!(charts.iter().any(|chart| {
                bernstein::corners(chart)
                    .iter()
                    .any(|point| point[2] == Q::new(1.into(), 4.into()))
            }));
        }
    }
    #[test]
    fn nonlinear_coordinate_rejects_a_chord_with_correct_boundary_roots() {
        let surface = crate::cuboid([0.; 3], [1.; 3]).unwrap().faces[0]
            .surface
            .clone();
        let mut uv: Net = (0..=3)
            .map(|i| {
                (0..=3 - i)
                    .map(|j| {
                        [
                            Q::new((i * (i + 1)).into(), 12.into()),
                            Q::new(j.into(), 3.into()),
                            Q::zero(),
                            Q::one(),
                        ]
                    })
                    .collect()
            })
            .collect();
        uv[1][1][0] += Q::new(1.into(), 16.into());
        let knot = Q::new(3.into(), 8.into());
        let ranges = [[Q::zero(), knot.clone()], [knot, Q::one()]];
        let mut work = Work::default();
        assert!(
            knot_cut(&uv, 0, &ranges[0][1], &mut work)
                .unwrap()
                .is_some()
        );
        let error =
            charts(&surface, &uv, &ranges, &[[Q::zero(), Q::one()]], &mut work).unwrap_err();
        assert!(
            error.message.contains("trim leaves selected knot cell"),
            "{error:?}"
        );
    }
}
