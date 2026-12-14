//! Reject one sufficient proof early. No trimming or material classification
//! comes from this test. Inputs have passed structural and full-use checks.
use super::Model;

fn clamped(p: usize, count: usize, k: &[f64]) -> bool {
    count == p + 1
        && k[..count].iter().all(|&x| x == k[0])
        && k[count..].iter().all(|&x| x == k[count])
}
/// On a clamped Bezier chart, UV corners map exactly to the corresponding
/// stored poles. An active linear UV trim connects its endpoints continuously.
/// If it goes from strictly inside an exact closed box to outside, the two
/// source images intersect by continuity. A hole's rim counts as boundary.
pub(super) fn crosses(tool: &Model, source: &Model) -> bool {
    let Ok(bounds) = super::super::region_brep::box_bounds(tool) else {
        return false;
    };
    let side = |p: &[f64]| {
        if (0..3).all(|k| bounds[k][0] < p[k] && p[k] < bounds[k][1]) {
            1
        } else if (0..3).any(|k| p[k] < bounds[k][0] || p[k] > bounds[k][1]) {
            -1
        } else {
            0
        }
    };
    source.faces.iter().any(|f| {
        let s = &f.surface;
        let nu = s.control_points.len();
        let nv = s.control_points[0].len();
        if s.periodic_u
            || s.periodic_v
            || !clamped(s.degree_u, nu, &s.knots_u)
            || !clamped(s.degree_v, nv, &s.knots_v)
            || !s.weights.iter().flatten().all(|w| *w > 0.)
        {
            return false;
        }
        let slot = |x: f64, k: &[f64], n: usize| {
            if x == k[0] {
                Some(0)
            } else if x == k[n] {
                Some(n - 1)
            } else {
                None
            }
        };
        let corner = |uv: &[f64]| {
            let i = slot(uv[0], &s.knots_u, nu)?;
            let j = slot(uv[1], &s.knots_v, nv)?;
            Some(side(&s.control_points[i][j]))
        };
        std::iter::once(f.outer)
            .chain(f.holes.iter().copied())
            .any(|wire| {
                source.loops[wire].coedges.iter().any(|u| {
                    let c = &u.pcurve;
                    if u.trim().is_some()
                        || c.periodic
                        || c.degree != 1
                        || !clamped(c.degree, c.control_points.len(), &c.knots)
                        || !c.weights.iter().all(|w| *w > 0.)
                    {
                        return false;
                    }
                    matches!(
                        (corner(&c.control_points[0]), corner(&c.control_points[1])),
                        (Some(1), Some(-1)) | (Some(-1), Some(1))
                    )
                })
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_trim_crossing_skips_only_the_disjointness_branch() {
        let tool = crate::cuboid([0.; 3], [10.; 3]).unwrap();
        let ring = crate::transform::affine(
            &crate::torus(4., 1.).unwrap(),
            [
                [1., 0., 0., 0.3],
                [0., 1., 0., 0.7],
                [0., 0., 1., 0.4],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap();
        assert!(crosses(&tool, &ring));
        assert!(!crosses(&ring, &tool));
        let err = super::super::certify_nonintersecting_nurbs_boolean(&tool, &ring, "union", 0)
            .err()
            .unwrap();
        assert!(err.message.contains("crosses the exact box"));
        for (lo, hi) in [
            ([-8.; 3], [8.; 3]),
            ([6.; 3], [7.; 3]),
            ([0.; 3], [0.25; 3]),
        ] {
            assert!(!crosses(&crate::cuboid(lo, hi).unwrap(), &ring));
        }
        let mut changed = tool;
        changed.faces[0].surface.weights[0][0] = 1.1;
        assert!(!crosses(&changed, &ring));
    }
}
