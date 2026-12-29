//! Ray parity over authored trimmed surface images. This does not establish
//! that a model is a closed embedded geometric boundary of a valid volume.
use crate::{Error, Model, Result, face_domain::FaceDomain};
use nurbs_core::{ray_surface, trim_domain::Location};
use std::cell::OnceCell;
#[derive(Debug)]
pub struct Crossing {
    pub face: usize,
    pub uv: [[f64; 2]; 2],
    pub parameter: [f64; 2],
}
#[derive(Debug)]
pub struct Unresolved {
    pub face: usize,
    pub uv: [[f64; 2]; 2],
    pub reason: &'static str,
}
#[derive(Debug)]
pub struct Report {
    pub parity: Option<bool>,
    pub crossings: Vec<Crossing>,
    pub unresolved: Vec<Unresolved>,
    pub cells: usize,
    pub domain_cells: usize,
}
/// Bounded direction retries for point parity. A certified ray suffices only
/// after the caller establishes an embedded closed boundary. This report does
/// not certify that precondition or turn unresolved rays into outside points.
#[derive(Debug)]
pub struct PointReport {
    pub parity: Option<bool>,
    pub attempts: Vec<Report>,
    pub cells: usize,
    pub domain_cells: usize,
}

/// Domains of the faces that rays have come to.
struct Domains<'m> {
    model: &'m Model,
    ready: Vec<OnceCell<FaceDomain>>,
    make: fn(&Model, usize, f64) -> Result<FaceDomain>,
}

impl<'m> Domains<'m> {
    fn new(model: &'m Model, make: fn(&Model, usize, f64) -> Result<FaceDomain>) -> Self {
        let ready = model.faces.iter().map(|_| OnceCell::new()).collect();
        Self { model, ready, make }
    }

    fn of(&self, face: usize, tolerance_uv: f64) -> Result<&FaceDomain> {
        if let Some(ready) = self.ready[face].get() {
            return Ok(ready);
        }
        let made = (self.make)(self.model, face, tolerance_uv)?;
        Ok(self.ready[face].get_or_init(|| made))
    }
}

/// Many points against one closed boundary, in ordinary numbers. The domains of its faces
/// are cut once.
pub(crate) struct Caster<'m>(Domains<'m>);

impl<'m> Caster<'m> {
    const TOLERANCE_UV: f64 = 1e-7;

    pub(crate) fn new(model: &'m Model) -> Self {
        let made = |model: &Model, face: usize, tolerance_uv: f64| {
            FaceDomain::rounded(model, face, tolerance_uv)
                .or_else(|_| FaceDomain::new(model, face, tolerance_uv))
        };
        Self(Domains::new(model, made))
    }

    /// Whether a point lies inside; none where the ray does not tell.
    pub(crate) fn parity(&self, point: [f64; 3], ray: [f64; 3]) -> Result<Option<bool>> {
        let surfaces: Vec<_> = (self.0.model.faces.iter()).map(|f| &f.surface).collect();
        let found = classify_surface_ray(
            &surfaces,
            point,
            ray,
            Self::TOLERANCE_UV,
            1_000_000,
            8_000_000,
            |face, uv, work| {
                let c = self.0.of(face, Self::TOLERANCE_UV)?.classify(uv, work)?;
                Ok((c.location, c.cells))
            },
        )?;
        Ok(found.parity)
    }
}

pub fn classify_point(
    model: &Model,
    point: [f64; 3],
    directions: &[[f64; 3]],
    tolerance_uv: f64,
    max_cells: usize,
    max_domain_cells: usize,
) -> Result<PointReport> {
    model.validate()?;
    if model.faces.is_empty()
        || directions.is_empty()
        || directions.len() > 16
        || !point.iter().all(|x| x.is_finite())
        || directions
            .iter()
            .any(|d| !d.iter().all(|x| x.is_finite()) || d.iter().all(|&x| x == 0.))
        || !tolerance_uv.is_finite()
        || tolerance_uv <= 0.
        || !(1..=1000000).contains(&max_cells)
        || !(1..=8000000).contains(&max_domain_cells)
    {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Point parity requires 1..16 finite nonzero directions and bounded positive tolerances and work",
        ));
    }
    let mut result = PointReport {
        parity: None,
        attempts: Vec::new(),
        cells: 0,
        domain_cells: 0,
    };
    let domains = Domains::new(model, FaceDomain::new);
    let surfaces: Vec<_> = model.faces.iter().map(|f| &f.surface).collect();
    for (i, &direction) in directions.iter().enumerate() {
        let cells = max_cells - result.cells;
        let domain_cells = max_domain_cells - result.domain_cells;
        if cells == 0 || domain_cells == 0 {
            break;
        }
        // Reserve work for later directions instead of letting a tangent ray
        // consume the complete budget. Unused work carries forward.
        let remaining = directions.len() - i;
        let attempt = classify_surface_ray(
            &surfaces,
            point,
            direction,
            tolerance_uv,
            (cells / remaining).max(1),
            (domain_cells / remaining).max(1),
            |face, uv, work| {
                let c = domains.of(face, tolerance_uv)?.classify(uv, work)?;
                Ok((c.location, c.cells))
            },
        )?;
        result.cells += attempt.cells;
        result.domain_cells += attempt.domain_cells;
        result.parity = attempt.parity;
        result.attempts.push(attempt);
        if result.parity.is_some() {
            break;
        }
    }
    Ok(result)
}
pub fn classify_ray(
    model: &Model,
    point: [f64; 3],
    direction: [f64; 3],
    tolerance_uv: f64,
    max_cells: usize,
    max_domain_cells: usize,
) -> Result<Report> {
    model.validate()?;
    if model.faces.is_empty()
        || !point.iter().chain(&direction).all(|x| x.is_finite())
        || direction.iter().all(|&x| x == 0.)
        || !tolerance_uv.is_finite()
        || tolerance_uv <= 0.
        || !(1..=1000000).contains(&max_cells)
        || !(1..=8000000).contains(&max_domain_cells)
    {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Ray parity needs a nonempty model, finite point and nonzero direction, positive UV tolerance and bounded work",
        ));
    }
    let domains = Domains::new(model, FaceDomain::new);
    let surfaces: Vec<_> = model.faces.iter().map(|f| &f.surface).collect();
    classify_surface_ray(
        &surfaces,
        point,
        direction,
        tolerance_uv,
        max_cells,
        max_domain_cells,
        |face, uv, work| {
            let c = domains.of(face, tolerance_uv)?.classify(uv, work)?;
            Ok((c.location, c.cells))
        },
    )
}
mod shared;
pub(crate) use shared::classify_surface_ray;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn point_retries_a_boundary_hit_without_treating_it_as_outside() {
        let m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let before = format!("{m:?}");
        let r = classify_point(
            &m,
            [-1., 0., 0.5],
            &[[1., 0., 0.], [1., 0.3, 0.11]],
            1e-7,
            10000,
            100000,
        )
        .unwrap();
        assert_eq!(r.attempts.len(), 2);
        assert_eq!(r.attempts[0].parity, None);
        assert_eq!(r.parity, Some(false));
        assert_eq!(r.cells, r.attempts.iter().map(|a| a.cells).sum::<usize>());
        assert_eq!(
            r.domain_cells,
            r.attempts.iter().map(|a| a.domain_cells).sum::<usize>()
        );
        assert!(r.cells <= 10000 && r.domain_cells <= 100000);
        assert_eq!(format!("{m:?}"), before);
    }
    #[test]
    fn point_retry_budget_and_boundary_origins_remain_unresolved() {
        let m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let directions = [[1., 0.3, 0.11], [-1., 0.17, 0.29]];
        let r = classify_point(&m, [0., 0.4, 0.5], &directions, 1e-7, 10000, 100000).unwrap();
        assert_eq!(r.parity, None);
        let r = classify_point(&m, [0.3, 0.4, 0.5], &directions, 1e-7, 1, 1).unwrap();
        assert_eq!(r.parity, None);
        assert!(r.cells <= 1 && r.domain_cells <= 1);
        assert!(classify_point(&m, [0.; 3], &[], 1e-7, 100, 100).is_err());
        assert!(
            classify_point(
                &m,
                [0.; 3],
                &[[1., 0., 0.], [f64::NAN, 0., 0.]],
                1e-7,
                100,
                100
            )
            .is_err()
        );
    }
    #[test]
    fn cavity_and_rigid_placement_preserve_material_parity() {
        let outer = crate::cuboid([0.; 3], [10.; 3]).unwrap();
        let inner = crate::cuboid([2.; 3], [8.; 3]).unwrap();
        let cavity = crate::operations::boolean(&outer, &inner, "difference").unwrap();
        assert_eq!(cavity.bodies[0].inner_shells.len(), 1);
        let angle = 0.37_f64;
        let (s, c) = angle.sin_cos();
        let matrix = [
            [c, -s, 0., 13.],
            [s, c, 0., -7.],
            [0., 0., 1., 3.],
            [0., 0., 0., 1.],
        ];
        let placed = crate::transform::affine(&cavity, matrix).unwrap();
        for (point, expected) in [
            ([1., 4., 5.], true),
            ([5., 4., 5.], false),
            ([-1., 4., 5.], false),
        ] {
            for direction in [[1., 0.07, 0.03], [-1., 0.09, 0.02]] {
                let moved_point = [
                    c * point[0] - s * point[1] + 13.,
                    s * point[0] + c * point[1] - 7.,
                    point[2] + 3.,
                ];
                let moved_direction = [
                    c * direction[0] - s * direction[1],
                    s * direction[0] + c * direction[1],
                    direction[2],
                ];
                for (model, p, d) in [
                    (&cavity, point, direction),
                    (&placed, moved_point, moved_direction),
                ] {
                    let report = classify_ray(model, p, d, 1e-7, 100000, 1000000).unwrap();
                    assert_eq!(
                        report.parity,
                        Some(expected),
                        "{p:?} {d:?}: {:?}",
                        report.unresolved
                    );
                    let retry = classify_point(
                        model,
                        p,
                        &[d, [-d[0], -d[1], -d[2]]],
                        1e-7,
                        100000,
                        1000000,
                    )
                    .unwrap();
                    assert_eq!(retry.parity, Some(expected));
                    assert!(retry.cells <= 100000 && retry.domain_cells <= 1000000);
                }
            }
        }
    }

    #[test]
    fn cube_inside_outside_and_boundary() {
        let m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        for (p, expected, count) in [
            ([0.3, 0.4, 0.5], true, 1),
            ([-1., 0.4, 0.5], false, 2),
            ([2., 0.4, 0.5], false, 0),
        ] {
            let r = classify_ray(&m, p, [1., 0., 0.], 1e-7, 10000, 100000).unwrap();
            assert_eq!(r.parity, Some(expected), "{:?}", r.unresolved);
            assert_eq!(r.crossings.len(), count);
        }
        let r = classify_ray(&m, [0., 0.4, 0.5], [1., 0., 0.], 1e-7, 10000, 100000).unwrap();
        assert!(r.parity.is_none());
        assert!(r.unresolved.iter().any(|c| c.reason == "origin-band"));
    }
    #[test]
    fn rational_sphere_uses_complete_trimmed_crossings() {
        let m = crate::analytic::sphere(2.).unwrap();
        let r = classify_ray(&m, [0.; 3], [1., 0.37, 0.19], 1e-7, 50000, 1000000).unwrap();
        assert_eq!(r.parity, Some(true), "{:?}", r.unresolved);
        assert_eq!(r.crossings.len(), 1);
    }
    #[test]
    fn exhausted_budget_and_edge_hits_do_not_return_a_parity() {
        let m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let r = classify_ray(&m, [0.3, 0.4, 0.5], [1., 0., 0.], 1e-7, 1, 1).unwrap();
        assert!(r.parity.is_none());
        assert!(r.cells <= 1 && r.domain_cells <= 1);
        let r = classify_ray(&m, [-1., 0., 0.5], [1., 0., 0.], 1e-7, 100, 1000).unwrap();
        assert!(r.parity.is_none());
    }
    #[test]
    fn profile_hole_changes_ray_parity() {
        use nurbs_core::curve::Curve;
        let curve = |p: Vec<[f64; 2]>| {
            Curve::from_polyline(p.into_iter().map(|p| p.to_vec()).collect()).unwrap()
        };
        let outer = curve(vec![[0., 0.], [10., 0.], [10., 10.], [0., 10.], [0., 0.]]);
        let hole = curve(vec![[4., 4.], [4., 6.], [6., 6.], [6., 4.], [4., 4.]]);
        let m = crate::prism::extrude(&[vec![outer], vec![hole]], 0., 1.).unwrap();
        for (p, parity, count) in [([5., 5., 0.5], false, 2), ([3., 5., 0.5], true, 3)] {
            let r = classify_ray(&m, p, [1., 0., 0.], 1e-7, 10000, 100000).unwrap();
            assert_eq!(r.parity, Some(parity), "{:?}", r.unresolved);
            assert_eq!(r.crossings.len(), count)
        }
    }
}
