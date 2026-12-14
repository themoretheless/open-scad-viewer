//! Multiplicity growth inside a Bezier extraction does not change the period.
use nurbs_foundation::{foundation::certify_surface_report, surface::Surface};

fn cylinder(p: usize, spans: usize, transpose: bool) -> Surface {
    let knots = (0..=spans + 2 * p)
        .map(|i| 3.5 + (i as f64 - p as f64) * 0.25)
        .collect::<Vec<_>>();
    let line = vec![-2., -2., 7., 7.];
    let sites = (0..spans + p)
        .map(|i| {
            let a = std::f64::consts::TAU * (i % spans) as f64 / spans as f64;
            (
                a.cos(),
                a.sin(),
                if (i % spans).is_multiple_of(3) {
                    0.875
                } else {
                    1.
                },
            )
        })
        .collect::<Vec<_>>();
    let (n, m) = if transpose {
        (2, sites.len())
    } else {
        (sites.len(), 2)
    };
    let at = |u: usize, v: usize| {
        if transpose {
            (sites[v], u)
        } else {
            (sites[u], v)
        }
    };
    let (ku, kv) = if transpose {
        (line, knots)
    } else {
        (knots, line)
    };
    Surface {
        degree_u: if transpose { 1 } else { p },
        degree_v: if transpose { p } else { 1 },
        knots_u: ku,
        knots_v: kv,
        control_points: (0..n)
            .map(|i| {
                (0..m)
                    .map(|j| {
                        let ((x, y, _), z) = at(i, j);
                        vec![x, y, z as f64]
                    })
                    .collect()
            })
            .collect(),
        weights: (0..n)
            .map(|i| (0..m).map(|j| at(i, j).0.2).collect())
            .collect(),
        periodic_u: !transpose,
        periodic_v: transpose,
    }
}
#[test]
fn authored_domains_and_local_cells_survive_nonclamped_seam_extraction() {
    for (p, n) in [(2, 4), (3, 31), (3, 128), (4, 9)] {
        for swapped in [false, true] {
            let s = cylinder(p, n, swapped);
            let r = certify_surface_report(&s, None).unwrap();
            let period = Some(n as f64 / 4.);
            assert_eq!(
                (r.period_u, r.period_v),
                if swapped {
                    (None, period)
                } else {
                    (period, None)
                }
            );
            assert_eq!(r.cells.len(), n);
            for (i, c) in r.cells.iter().enumerate() {
                let a = 3.5 + i as f64 / 4.;
                assert_eq!(if swapped { c.domain_v } else { c.domain_u }, [a, a + 0.25]);
                for t in [0., 0.125, 0.5, 0.9375, 1.] {
                    let pick = |[lo, hi]: [f64; 2]| lo + (hi - lo) * t;
                    let point = s
                        .evaluate(pick(c.domain_u), pick(c.domain_v))
                        .unwrap()
                        .point;
                    for (j, x) in point.into_iter().enumerate() {
                        assert!(c.min[j] - 1e-13 <= x && x <= c.max[j] + 1e-13);
                    }
                }
            }
        }
    }
}
