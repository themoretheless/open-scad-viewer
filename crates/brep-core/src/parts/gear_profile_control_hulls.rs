//! Quick, sufficient proof on the original nets. It is independent of the
//! fan construction. If a hull overlaps, use the subdividing verifier.
use super::*;

type Point = [f64; 2];
type Net = [Vec<f64>];

fn direction(a: &[f64], b: &[f64]) -> Point {
    let (x, y) = (b[0] - a[0], b[1] - a[1]);
    // Only proposes an axis. The actual support inequalities are enclosed.
    let d = x.abs().max(y.abs());
    if d == 0. { [0.; 2] } else { [x / d, y / d] }
}
fn chord(p: &Net) -> Point {
    direction(&p[0], p.last().unwrap())
}
fn projected(p: &[f64], a: Point) -> Result<I> {
    I::point(p[0])
        .mul(I::point(a[0]))?
        .add(I::point(p[1]).mul(I::point(a[1]))?)
}
fn bounds(p: &Net, a: Point, work: &mut usize, limits: ProfileEmbeddingLimits) -> Result<Point> {
    let mut b = [f64::INFINITY, f64::NEG_INFINITY];
    for x in p {
        charge(work, limits)?;
        let h = projected(x, a)?;
        b[0] = b[0].min(h.lo);
        b[1] = b[1].max(h.hi);
    }
    Ok(b)
}

// Nondecreasing projected controls stay ordered under homogeneous knot
// insertion with positive weights. Each resulting rational Bezier is
// monotone (its derivative numerator is a sum of ordered differences
// times positive Bernstein products). Local linear independence rules
// out a constant span unless all its active projections coincide.
fn injective(c: &Curve, work: &mut usize, limits: ProfileEmbeddingLimits) -> Result<bool> {
    let p = &c.control_points;
    let d = c.degree;
    let u = &c.knots;
    if c.weights.iter().any(|w| *w <= 0.)
        || u[d] >= u[d + 1]
        || u[p.len() - 1] >= u[p.len()]
        || (d + 1..p.len()).any(|i| u[i] == u[i + d])
    {
        return Ok(false);
    }
    let axis = chord(p);
    let mut prev = projected(&p[0], axis)?;
    let mut repeated = 0;
    for (i, pair) in p.windows(2).enumerate() {
        charge(work, limits)?;
        if pair[0] == pair[1] {
            repeated += 1;
        } else {
            let next = projected(&pair[1], axis)?;
            if next.lo <= prev.hi {
                return Ok(false);
            }
            prev = next;
            repeated = 0;
        }
        if repeated >= d && u[i + 1] < u[i + 2] {
            return Ok(false);
        }
    }
    Ok(true)
}

// A line through the shared endpoint separates all other controls. By
// injectivity an interior parameter cannot map back to that endpoint.
fn joined(p: &Net, q: &Net, work: &mut usize, limits: ProfileEmbeddingLimits) -> Result<bool> {
    let joint = &q[0];
    let a = p
        .iter()
        .rev()
        .find(|x| *x != joint)
        .ok_or_else(|| refuse("Constant gear curve"))?;
    let b = q
        .iter()
        .find(|x| *x != joint)
        .ok_or_else(|| refuse("Constant gear curve"))?;
    for (x, y) in [
        (chord(p), chord(q)),
        (direction(a, joint), direction(joint, b)),
    ] {
        let axis = [x[0] + y[0], x[1] + y[1]];
        let zero = projected(joint, axis)?;
        let mut good = true;
        for (points, before) in [(p, true), (q, false)] {
            for point in points.iter().filter(|s| *s != joint) {
                charge(work, limits)?;
                let v = projected(point, axis)?;
                if if before {
                    v.hi >= zero.lo
                } else {
                    v.lo <= zero.hi
                } {
                    good = false;
                    break;
                }
            }
            if !good {
                break;
            }
        }
        if good {
            return Ok(true);
        }
    }
    Ok(false)
}

fn apart(p: &Net, q: &Net, work: &mut usize, limits: ProfileEmbeddingLimits) -> Result<bool> {
    for d in [
        chord(p),
        chord(q),
        direction(&p[0], &q[0]),
        direction(p.last().unwrap(), &q[0]),
        direction(&p[0], q.last().unwrap()),
    ] {
        for axis in [d, [-d[1], d[0]]] {
            let a = bounds(p, axis, work, limits)?;
            let b = bounds(q, axis, work, limits)?;
            if a[1] < b[0] || b[1] < a[0] {
                return Ok(true);
            }
        }
    }
    Ok(false)
}
fn simple(wire: &[Curve], work: &mut usize, limits: ProfileEmbeddingLimits) -> Result<bool> {
    let n = wire.len();
    if n < 3 {
        return Ok(false);
    }
    let mut boxes = Vec::with_capacity(n);
    for (i, c) in wire.iter().enumerate() {
        if !injective(c, work, limits)? {
            return Ok(false);
        }
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for p in &c.control_points {
            for j in 0..2 {
                lo[j] = lo[j].min(p[j]);
                hi[j] = hi[j].max(p[j]);
            }
        }
        boxes.push((lo, hi, i));
    }
    boxes.sort_unstable_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    for (k, &(lo, hi, i)) in boxes.iter().enumerate() {
        let p = &wire[i].control_points;
        if !joined(p, &wire[(i + 1) % n].control_points, work, limits)? {
            return Ok(false);
        }
        for &(a, b, j) in &boxes[k + 1..] {
            if a[0] > hi[0] {
                break;
            }
            if a[1] > hi[1] || b[1] < lo[1] || adjacent(n, i.min(j), i.max(j)) {
                continue;
            }
            if !apart(p, &wire[j].control_points, work, limits)? {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

pub(in super::super) fn embedded_profile(
    wires: &[Vec<Curve>],
    teeth: usize,
    k: usize,
    tooth: usize,
    tolerance: f64,
    limits: ProfileEmbeddingLimits,
) -> Result<VerifiedGearProfile> {
    validate(wires, teeth, k, tooth, tolerance, limits)?;
    let mut work = 0;
    for wire in wires {
        if !simple(wire, &mut work, limits)? {
            return certify_grouped_profile_embedding(wires, teeth, k, tooth, tolerance, limits)
                .map(|r| r.1);
        }
    }
    finish(wires, teeth, tooth, work, limits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_crossings_and_overlap_including_the_wrap_join() {
        let path = |p: &[Point]| {
            (0..p.len())
                .map(|i| line2(p[i], p[(i + 1) % p.len()]))
                .collect::<Vec<_>>()
        };
        let test = |p: &[Point]| simple(&path(p), &mut 0, Default::default()).unwrap();
        assert!(test(&[[0., 0.], [1., 0.], [2., 1.], [0., 2.], [-1., 1.]]));
        assert!(!test(&[[0., 0.], [1., 1.], [1., 0.], [0., 1.]]));
        assert!(!test(&[[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0.5, 0.]]));
        assert!(!test(&[[0., 0.], [1., 0.], [1., 1.], [0., 0.], [0., 1.]]));
        assert!(!test(&[[0., 0.], [1., 0.], [2., 1.], [2., 1.], [0., 1.]]));
    }

    #[test]
    fn repeated_endpoint_poles_are_allowed_but_a_stationary_span_is_not() {
        let mut c = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 0.5, 0.5, 1., 1., 1.],
            control_points: vec![
                vec![1., 0.],
                vec![1., 0.],
                vec![2., 0.],
                vec![3., 0.],
                vec![4., 1.],
            ],
            weights: vec![1., 0.25, 10., 0.5, 3.],
            periodic: false,
        };
        let admit = |c: &Curve| injective(c, &mut 0, Default::default()).unwrap();
        assert!(admit(&c));
        c.control_points[2] = vec![1., 0.];
        assert!(!admit(&c));
        c.control_points[2] = vec![2., 0.];
        c.control_points[3] = vec![1.5, 0.];
        assert!(!admit(&c));
        c.control_points[3] = vec![3., 0.];
        c.weights[2] = -1.;
        assert!(!admit(&c));
    }

    #[test]
    fn exact_supports_cover_both_original_spinner_wires_and_respect_limits() {
        for (teeth, internal, bore) in [(32, false, 44.), (40, true, 0.), (4, false, 0.)] {
            let spec = GearSpec {
                teeth,
                internal,
                bore,
                module: 1.5,
                rim_width: 0.4,
                clearance: 0.1,
                backlash: 0.05,
                ..Default::default()
            };
            let (wires, _) = profile_with_report(&spec).unwrap();
            let mut work = 0;
            for w in &wires {
                assert!(simple(w, &mut work, Default::default()).unwrap(), "{teeth}");
            }
            assert!(work < 50000);
            let i = usize::from(internal);
            assert!(
                embedded_profile(
                    &wires,
                    teeth,
                    wires[i].len() / teeth,
                    i,
                    1e-7,
                    ProfileEmbeddingLimits {
                        exact_signs: 2,
                        ..Default::default()
                    }
                )
                .is_err()
            );
            let profile = finish(&wires, teeth, i, work, Default::default()).unwrap();
            assert_eq!(profile.winding()[0], 1);
        }
    }
}
