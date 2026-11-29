//! Cover a regular seam with coordinate projections of its oriented normal.
//! Each selected projection also needs an exact jet identity on the original edge.
use super::{Result, Surface, inward_sign, normal_alignment};

type Domain = [[f64; 2]; 2];

fn sign(bounds: [f64; 2]) -> i8 {
    if bounds[0] > 0. {
        1
    } else if bounds[1] < 0. {
        -1
    } else {
        0
    }
}

pub(super) fn cover(
    surfaces: [&Surface; 2],
    domains: [Domain; 2],
    borders: [&str; 2],
    budget: u64,
) -> Result<(Option<[bool; 3]>, u64)> {
    let inward = borders.map(|border| inward_sign(border) as i8);
    let along = borders.map(|border| usize::from(border.starts_with('u')));
    let mut axes = [false; 3];
    let mut used = 0;
    let mut pending = vec![(domains, 0)];
    while let Some((domains, depth)) = pending.pop() {
        if budget - used < 2 {
            return Ok((None, used));
        }
        let (left, a) = normal_alignment::normal_bounds(surfaces[0], domains[0], 1)?;
        let (right, b) = normal_alignment::normal_bounds(surfaces[1], domains[1], 1)?;
        used += (a + b) as u64;
        let (Some(left), Some(right)) = (left, right) else {
            return Ok((None, used));
        };
        let orientation: [i8; 3] =
            std::array::from_fn(|i| inward[0] * sign(left[i]) * inward[1] * sign(right[i]));
        if let Some(i) = orientation.iter().position(|&s| s < 0) {
            axes[i] = true;
            continue;
        }
        // A common signed component pointing to the same material side
        // cannot witness a regular continuation across this edge.
        if orientation.contains(&1) || depth == 8 {
            return Ok((None, used));
        }
        let intervals = [domains[0][along[0]], domains[1][along[1]]];
        let mids = intervals.map(|[low, high]| low.midpoint(high));
        if intervals
            .iter()
            .zip(mids)
            .any(|(&[lo, hi], mid)| !(lo < mid && mid < hi))
        {
            return Ok((None, used));
        }
        if intervals[0] != intervals[1] {
            // A rounded half on just one original clock could leave unmatched subarcs.
            if budget - used < 8 {
                return Ok((None, used));
            }
            used += 8;
            if !intervals.into_iter().zip(mids).all(|([low, high], mid)| {
                use num_rational::BigRational as Q;
                let (Some(low), Some(high), Some(mid)) =
                    (Q::from_float(low), Q::from_float(high), Q::from_float(mid))
                else {
                    return false;
                };
                low + high == &mid + &mid
            }) {
                return Ok((None, used));
            }
        }
        let mut lower = domains;
        let mut upper = domains;
        for side in 0..2 {
            lower[side][along[side]][1] = mids[side];
            upper[side][along[side]][0] = mids[side];
        }
        pending.push((upper, depth + 1));
        pending.push((lower, depth + 1));
    }
    Ok((Some(axes), used))
}

#[cfg(test)]
mod tests {
    use super::super::{Surface, inspect};

    fn cylinder(right: bool, bend: f64, singular: bool) -> Surface {
        let y = [0., 0.5, -1.];
        let z = [0., -0.375, -0.25];
        let control_points = (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| {
                        let u = i as f64 * 0.5;
                        let x = if right {
                            u * (1. + 0.5 * j as f64)
                        } else {
                            u - 1.
                        };
                        let height = if singular { 0. } else { z[j] };
                        vec![x, y[j], height + if i == 2 { bend } else { 0. }]
                    })
                    .collect()
            })
            .collect();
        Surface {
            degree_u: 2,
            degree_v: 2,
            knots_u: vec![0., 0., 0., 1., 1., 1.],
            knots_v: vec![0., 0., 0., 1., 1., 1.],
            control_points,
            weights: vec![vec![1.; 3]; 3],
            periodic_u: false,
            periodic_v: false,
        }
    }

    #[test]
    fn changing_projection_certifies_only_supported_geometric_order() {
        let left = cylinder(false, 0., false);
        let right = cylinder(true, 0., false);
        let check = |a, b, order, budget| inspect([a, b], ["uMax", "uMin"], order, budget).unwrap();
        for order in [1, 2] {
            let (ok, used) = check(&left, &right, order, 1_000_000);
            assert!(ok);
            assert!(!check(&left, &right, order, used - 1).0);
        }
        let mut reclocked = right.clone();
        reclocked.knots_v = vec![2., 2., 2., 8., 8., 8.];
        let seam = super::super::ProjectiveSeam {
            patches: [0, 1],
            boundaries: ["uMax".into(), "uMin".into()],
            order: 2,
            normal_scale: 1.,
        };
        let report = super::super::qualify(&[left.clone(), reclocked], &[seam], 1_000_000).unwrap();
        assert!(report.certified, "{}", report.seams[0].reason);
        assert_eq!(report.certified_order, Some(2));
        let bent = cylinder(true, 0.0625, false);
        assert!(check(&left, &bent, 1, 1_000_000).0);
        assert!(!check(&left, &bent, 2, 1_000_000).0);
        assert!(
            !check(
                &cylinder(false, 0., true),
                &cylinder(true, 0., true),
                1,
                1_000_000
            )
            .0
        );
    }
}
