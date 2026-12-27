//! Global distance between the trimmed boundary images of two B-rep models.
//! Filled-volume containment is deliberately a separate predicate.
use crate::{Error, Model, Result, face_domain::FaceDomain};
use std::{cmp::{Ordering, Reverse}, collections::BinaryHeap};
use nurbs_core::{
    numerics::progress::Stage,
    surface_distance::{enclosure_distance, hull_gap, rectangle_bounds},
    trimmed_surface_distance::{self, TrimmedDistance},
};

mod hull;
use hull::hull;

/// Least work of the first visit that subdivides, and most work of any visit.
const FIRST_SUBDIVISION: usize = 1024;
const PAIR_CELLS: usize = 100_000;
const MAX_PAIRS: usize = 1_000_000;

pub struct ShellDistance {
    pub lower_bound_mm: f64,
    pub upper_bound_mm: Option<f64>,
    pub faces: Option<[usize; 2]>,
    pub witness: Option<TrimmedDistance>,
    pub converged: bool,
    pub reason: &'static str,
    pub pairs: usize,
    pub evaluated_pairs: usize,
    pub cells: usize,
    pub domain_cells: usize,
}
/// Unvisited pairs first, then the least bound.
struct Rank {
    visited: bool,
    lower: f64,
    index: usize,
}
impl Ord for Rank {
    fn cmp(&self, b: &Self) -> Ordering {
        self.visited
            .cmp(&b.visited)
            .then(self.lower.total_cmp(&b.lower))
            .then(self.index.cmp(&b.index))
    }
}
impl PartialOrd for Rank {
    fn partial_cmp(&self, b: &Self) -> Option<Ordering> {
        Some(self.cmp(b))
    }
}
impl PartialEq for Rank {
    fn eq(&self, b: &Self) -> bool {
        self.cmp(b).is_eq()
    }
}
impl Eq for Rank {}
struct Pair {
    slots: [usize; 2],
    faces: [usize; 2],
    lower: f64,
}
pub use crate::face_domain::DistanceLimits;
/// Every face pair contributes a lower bound, even when the shared budget ends.
/// The upper bound always comes from admitted points on two authored faces.
pub fn distance(
    a: &Model,
    b: &Model,
    tolerance_mm: f64,
    tolerance_uv: f64,
    max_cells: usize,
    max_domain_cells: usize,
) -> Result<ShellDistance> {
    distance_between_face_sets(
        a,
        &(0..a.faces.len()).collect::<Vec<_>>(),
        b,
        &(0..b.faces.len()).collect::<Vec<_>>(),
        DistanceLimits {
            tolerance_mm,
            tolerance_uv,
            max_cells,
            max_domain_cells,
        },
    )
}
fn vertex_bounds_center<const N: usize>(models: [&Model; N]) -> [f64; 3] {
    let mut lower = [f64::INFINITY; 3];
    let mut upper = [f64::NEG_INFINITY; 3];
    for model in models {
        for vertex in &model.vertices {
            for axis in 0..3 {
                lower[axis] = lower[axis].min(vertex.point[axis]);
                upper[axis] = upper[axis].max(vertex.point[axis]);
            }
        }
    }
    std::array::from_fn(|axis| lower[axis] / 2. + upper[axis] / 2.)
}

/// Complete clearance between selected unions of authored trimmed faces.
/// Every selected pair retains a lower bound, including pairs not subdivided.
/// This does not certify a wall-thickness direction or a material chord.
pub fn distance_between_face_sets(
    a: &Model,
    faces_a: &[usize],
    b: &Model,
    faces_b: &[usize],
    limits: DistanceLimits,
) -> Result<ShellDistance> {
    let DistanceLimits {
        tolerance_mm,
        tolerance_uv,
        max_cells,
        max_domain_cells,
    } = limits;
    a.validate()?;
    b.validate()?;
    if !tolerance_mm.is_finite()
        || tolerance_mm <= 0.
        || !(1..=1000000).contains(&max_cells)
        || !(1..=8000000).contains(&max_domain_cells)
    {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Shell distance requires positive tolerance, 1..1000000 geometry cells and 1..8000000 domain cells",
        ));
    }
    for (model, selected) in [(a, faces_a), (b, faces_b)] {
        if selected.is_empty()
            || selected.len() > model.faces.len()
            || selected.iter().any(|&face| face >= model.faces.len())
            || selected
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != selected.len()
        {
            return Err(Error::new(
                "BREP_INVALID_INPUT",
                "Face groups require nonempty unique original face indices",
            ));
        }
    }
    let pairs = faces_a.len().saturating_mul(faces_b.len());
    if pairs == 0 || pairs > MAX_PAIRS {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Shell distance requires 1..1000000 face pairs",
        ));
    }
    // Any shared finite center gives a valid radial lower bound. Retain the
    // world origin and also center the bounds on the placed models, so a rigid
    // translation cannot erase the useful concentric-wall estimate.
    let center = vertex_bounds_center([a, b]);
    let origins = [
        [0.; 3],
        if center.iter().all(|x| x.is_finite()) {
            center
        } else {
            [0.; 3]
        },
    ];
    // Each patch can also be enclosed in a ball about its model's own center.
    // Bernstein radius bounds prove that enclosure from authored controls;
    // no analytic-shape recognition or sampled radius is used.
    let centers = [a, b].map(|model| {
        vertex_bounds_center([model]).map(|x| if x.is_finite() { x } else { 0. })
    });
    let center_distance =
        enclosure_distance(&centers[0].map(|x| [x; 2]), &centers[1].map(|x| [x; 2]));
    let prepare = |m: &Model, selected: &[usize], own_center: [f64; 3]| -> Result<_> {
        selected
            .iter()
            .map(|&i| {
                let f = &m.faces[i];
                let s = &f.surface;
                let domain = [
                    [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
                    [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
                ];
                Ok((
                    FaceDomain::new(m, i, tolerance_uv)?,
                    rectangle_bounds(s, domain)?,
                    // Radius is an optional tightening; numeric range failure keeps the Cartesian bound.
                    origins.map(|origin| {
                        nurbs_core::radial_bounds::radius_bounds(s, origin)
                            .ok()
                            .flatten()
                    }),
                    std::array::from_fn::<_, 6, _>(|slot| {
                        nurbs_core::radial_bounds::axis_radius_bounds(
                            s,
                            slot % 3,
                            origins[slot / 3],
                        )
                        .ok()
                        .flatten()
                    }),
                    nurbs_core::radial_bounds::radius_bounds(s, own_center)
                        .ok()
                        .flatten(),
                ))
            })
            .collect::<Result<Vec<_>>>()
    };
    let aa = prepare(a, faces_a, centers[0])?;
    let bb = prepare(b, faces_b, centers[1])?;
    let mut queue = Vec::with_capacity(pairs);
    for (i, (_, ba, ra, axes_a, own_a)) in aa.iter().enumerate() {
        for (j, (_, bb, rb, axes_b, own_b)) in bb.iter().enumerate() {
            let mut radial = 0_f64;
            for (a, b) in ra.iter().zip(rb) {
                if let (Some(a), Some(b)) = (a, b) {
                    radial = radial.max(
                        enclosure_distance(&[*a, [0.; 2], [0.; 2]], &[*b, [0.; 2], [0.; 2]])?.0,
                    );
                }
            }
            let axial = axes_a
                .iter()
                .zip(axes_b)
                .filter_map(|(a, b)| match (a, b) {
                    (Some(a), Some(b)) => Some((a[0] - b[1]).max(b[0] - a[1]).next_down().max(0.)),
                    _ => None,
                })
                .fold(0_f64, f64::max);
            let ball = match (&center_distance, own_a, own_b) {
                (Ok((lower, _)), Some(a), Some(b)) => {
                    ((lower - a[1]).next_down() - b[1]).next_down().max(0.)
                }
                _ => 0.,
            };
            queue.push(Pair {
                slots: [i, j],
                faces: [faces_a[i], faces_b[j]],
                lower: enclosure_distance(ba, bb)?
                    .0
                    .max(radial)
                    .max(axial)
                    .max(ball),
            })
        }
    }
    // Initial knot pairs must fit before entering the face solver.
    let spans = |s: &nurbs_core::surface::Surface| {
        let count = |knots: &[f64], degree: usize, n: usize| {
            (degree..n).filter(|&k| knots[k] < knots[k + 1]).count()
        };
        count(&s.knots_u, s.degree_u, s.control_points.len())
            * count(&s.knots_v, s.degree_v, s.control_points[0].len())
    };
    let spans_a = faces_a.iter().map(|&i| spans(&a.faces[i].surface)).collect::<Vec<_>>();
    let spans_b = faces_b.iter().map(|&j| spans(&b.faces[j].surface)).collect::<Vec<_>>();
    let mut upper = f64::INFINITY;
    let mut witness = None;
    let mut faces = None;
    let mut cells = 0;
    let mut domain_cells = 0;
    let mut evaluated_pairs = 0;
    let mut reason = "pair-resolution-limit";
    // The least bound decides the answer, so the pair that holds it is worked
    // on next. Every pair is first visited once over its initial knot pairs
    // only, to find witnesses; each later visit starts over with four times the
    // work. Pairs that are pruned, stuck or never visited keep their bounds.
    let mut open = queue
        .iter()
        .enumerate()
        .map(|(index, pair)| Reverse(Rank { visited: false, lower: pair.lower, index }))
        .collect::<BinaryHeap<_>>();
    let mut budgets = vec![0; queue.len()];
    let hulls_a = (faces_a.iter().zip(&aa))
        .map(|(&i, (_, bounds, ..))| hull(a, &a.faces[i], bounds, tolerance_uv))
        .collect::<Result<Vec<_>>>()?;
    let hulls_b = (faces_b.iter().zip(&bb))
        .map(|(&i, (_, bounds, ..))| hull(b, &b.faces[i], bounds, tolerance_uv))
        .collect::<Result<Vec<_>>>()?;
    let mut lower = f64::INFINITY;
    let mut stage = Stage::new("distance", max_cells);
    while let Some(Reverse(rank)) = open.pop() {
        stage.after(cells, 1)?;
        let pair = &mut queue[rank.index];
        let mut starts = vec![];
        if !(pair.lower >= upper || upper - pair.lower <= tolerance_mm) {
            let hulls = [&hulls_a[pair.slots[0]], &hulls_b[pair.slots[1]]];
            if let Some(gap) = hull_gap(&hulls[0].points, &hulls[1].points, 0.)? {
                pair.lower = pair.lower.max(gap.lower);
                if let [Some(a), Some(b)] = [&hulls[0].plane, &hulls[1].plane] {
                    starts.extend([1e-6, 1e-4, 1e-2].map(|inward| {
                        [a.parameters(gap.points[0], inward), b.parameters(gap.points[1], inward)]
                    }));
                }
            }
        }
        let pair = &queue[rank.index];
        if pair.lower >= upper || upper - pair.lower <= tolerance_mm {
            lower = lower.min(pair.lower);
            continue;
        }
        if cells == max_cells || domain_cells == max_domain_cells {
            lower = lower.min(pair.lower);
            reason = if domain_cells == max_domain_cells {
                "domain-work-limit"
            } else {
                "work-limit"
            };
            continue;
        }
        let [i, j] = pair.faces;
        let [slot_a, slot_b] = pair.slots;
        let initial = spans_a[slot_a].saturating_mul(spans_b[slot_b]);
        let budget = if rank.visited {
            (budgets[rank.index] * 4).max(FIRST_SUBDIVISION)
        } else {
            initial
        }
        .min(PAIR_CELLS);
        if initial > budget.min(max_cells - cells) {
            lower = lower.min(pair.lower);
            reason = "work-limit";
            continue;
        }
        if !rank.visited {
            evaluated_pairs += 1;
        }
        let r = trimmed_surface_distance::distance_below(
            &a.faces[i].surface,
            &aa[slot_a].0.region,
            &b.faces[j].surface,
            &bb[slot_b].0.region,
            upper,
            &starts,
            tolerance_mm,
            budget.min(max_cells - cells),
            max_domain_cells - domain_cells,
        )?;
        cells += r.cells;
        domain_cells += r.domain_cells;
        if r.reason == nurbs_core::DistanceStopReason::EmptyDomain {
            continue;
        }
        let pair_lower = pair.lower.max(r.lower_bound_mm);
        let spent = budgets[rank.index];
        budgets[rank.index] = budget;
        let resolved = r.reason != nurbs_core::DistanceStopReason::WorkLimit
            && r.reason != nurbs_core::DistanceStopReason::DomainWorkLimit;
        if let Some(u) = r.upper_bound_mm {
            if u < upper {
                upper = u;
                faces = Some([i, j]);
                witness = Some(r)
            }
        }
        if resolved || spent == PAIR_CELLS {
            // More work repeats the same answer.
            lower = lower.min(pair_lower);
        } else {
            queue[rank.index].lower = pair_lower;
            open.push(Reverse(Rank { visited: true, lower: pair_lower, index: rank.index }));
        }
    }
    let empty = lower == f64::INFINITY && upper == f64::INFINITY;
    let converged = upper.is_finite() && upper - lower.min(upper) <= tolerance_mm;
    Ok(ShellDistance {
        lower_bound_mm: if empty { 0. } else { lower.min(upper) },
        upper_bound_mm: upper.is_finite().then_some(upper),
        faces,
        witness,
        converged,
        reason: if converged {
            "tolerance"
        } else if empty {
            "empty-domain"
        } else {
            reason
        },
        pairs,
        evaluated_pairs,
        cells,
        domain_cells,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Thousands of face pairs may not starve the few that hold the answer.
    #[test]
    fn many_faced_bodies_reach_the_tolerance() {
        const SIDES: usize = 60;
        let ring = (0..SIDES)
            .map(|i| std::f64::consts::TAU * (i as f64 + 0.3) / SIDES as f64)
            .map(|t| [10. * t.cos(), 10. * t.sin()])
            .collect::<Vec<_>>();
        let a = crate::boolean::operations::extrude_polygon_with_holes(&ring, &[], 0., 4.).unwrap();
        let b = crate::transform::affine(
            &a,
            [
                [0.8, -0.6, 0., 19.],
                [0.6, 0.8, 0., 11.],
                [0., 0., 1., 1.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap();
        let r = distance(&a, &b, 1e-3, 1e-7, 100_000, 1_000_000).unwrap();
        assert!(r.pairs > 3_800);
        assert!(r.converged, "{} [{}, {:?}]", r.reason, r.lower_bound_mm, r.upper_bound_mm);
        // The circles around both polygons are 1.954... apart.
        assert!(r.lower_bound_mm > 19f64.hypot(11.) - 20. - 1e-3);
        assert!(r.upper_bound_mm.unwrap() < 19f64.hypot(11.) - 20. * (std::f64::consts::PI / SIDES as f64).cos() + 1e-3);
    }
    #[test]
    fn oblique_sphere_separation_uses_certified_balls_and_authored_witnesses() {
        let a = crate::sphere(3.).unwrap();
        for offset in [[4., 4., 4.], [8., 1., 2.]] {
            let b = crate::transform::affine(
                &a,
                [
                    [1., 0., 0., offset[0]],
                    [0., 1., 0., offset[1]],
                    [0., 0., 1., offset[2]],
                    [0., 0., 0., 1.],
                ],
            )
            .unwrap();
            let expected = offset[0].hypot(offset[1]).hypot(offset[2]) - 6.;
            let r = distance(&a, &b, 1e-5, 1e-8, 20000, 1000000).unwrap();
            assert!(r.lower_bound_mm <= expected && r.upper_bound_mm.unwrap() >= expected);
            assert!(
                r.converged,
                "{offset:?}: [{}, {:?}], {} cells",
                r.lower_bound_mm, r.upper_bound_mm, r.cells
            );
            assert!(r.upper_bound_mm.unwrap() - r.lower_bound_mm <= 1e-5);
            assert!(r.cells <= 20000 && r.domain_cells <= 1000000);
            let faces = r.faces.unwrap();
            let witness = r.witness.unwrap();
            let uv = witness.parameters.unwrap();
            let points = witness.points.unwrap();
            for (side, model) in [&a, &b].into_iter().enumerate() {
                let actual = model.faces[faces[side]]
                    .surface
                    .evaluate(uv[side][0], uv[side][1])
                    .unwrap()
                    .point;
                assert!(
                    actual
                        .iter()
                        .zip(points[side])
                        .all(|(a, b)| (a - b).abs() < 1e-10)
                );
            }
            eprintln!(
                "offset={offset:?} interval=[{}, {}] cells={} domainCells={}",
                r.lower_bound_mm,
                r.upper_bound_mm.unwrap(),
                r.cells,
                r.domain_cells
            );
        }
    }
    #[test]
    fn enclosing_ball_does_not_treat_an_ellipsoid_as_a_sphere() {
        let a = crate::transform::affine(
            &crate::sphere(3.).unwrap(),
            [
                [1., 0., 0., 0.],
                [0., 2., 0., 0.],
                [0., 0., 1.5, 0.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap();
        let b = crate::transform::affine(
            &a,
            [
                [1., 0., 0., 8.],
                [0., 1., 0., 0.],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap();
        // The two convex ellipsoids meet the supporting X planes at X=3,5.
        // Their maximum radius is six, whereas their X radius is three.
        let r = distance(&a, &b, 1e-5, 1e-8, 20000, 1000000).unwrap();
        assert!(r.lower_bound_mm <= 2. && r.upper_bound_mm.unwrap() >= 2.);
        assert!(
            r.converged,
            "{} [{}, {:?}]",
            r.reason, r.lower_bound_mm, r.upper_bound_mm
        );
        assert!(r.cells <= 20000 && r.domain_cells <= 1000000);
    }
    #[test]
    fn complete_opposing_face_groups_keep_original_indices_and_global_coverage() {
        let model =
            crate::circular_blend::partial_annular_quarter(20., 5., 6., 1.25, 1., 1e-7).unwrap();
        let before = format!("{model:?}");
        for (a, b, expected) in [
            (vec![10, 0, 5], vec![25, 8, 3, 17, 13, 21], 13.75),
            (vec![0, 5, 10], vec![4, 9, 14, 18, 22, 26], 4.75),
            (vec![2, 7, 12, 16, 20, 24], vec![3, 8, 13, 17, 21, 25], 15.),
        ] {
            let r = distance_between_face_sets(
                &model,
                &a,
                &model,
                &b,
                DistanceLimits {
                    tolerance_mm: 1e-5,
                    tolerance_uv: 1e-8,
                    max_cells: 10000,
                    max_domain_cells: 1000000,
                },
            )
            .unwrap();
            assert!(
                r.converged,
                "{expected}: {} [{}, {:?}]",
                r.reason, r.lower_bound_mm, r.upper_bound_mm
            );
            assert_eq!(r.pairs, a.len() * b.len());
            assert!(r.lower_bound_mm <= expected && r.upper_bound_mm.unwrap() >= expected);
            assert!(r.upper_bound_mm.unwrap() - r.lower_bound_mm <= 1e-5);
            let faces = r.faces.unwrap();
            assert!(a.contains(&faces[0]) && b.contains(&faces[1]));
            let witness = r.witness.unwrap();
            let uv = witness.parameters.unwrap();
            let points = witness.points.unwrap();
            for side in 0..2 {
                let actual = model.faces[faces[side]]
                    .surface
                    .evaluate(uv[side][0], uv[side][1])
                    .unwrap()
                    .point;
                assert!(
                    actual
                        .iter()
                        .zip(points[side])
                        .all(|(a, b)| (a - b).abs() < 1e-10)
                );
            }
        }
        assert_eq!(format!("{model:?}"), before);
        for group in [vec![], vec![0, 0], vec![27]] {
            assert!(
                distance_between_face_sets(
                    &model,
                    &group,
                    &model,
                    &[3],
                    DistanceLimits {
                        tolerance_mm: 1e-5,
                        tolerance_uv: 1e-8,
                        max_cells: 10,
                        max_domain_cells: 100,
                    },
                )
                .is_err()
            );
        }
        let exhausted = distance_between_face_sets(
            &model,
            &[0, 5, 10],
            &model,
            &[3, 8, 13, 17, 21, 25],
            DistanceLimits {
                tolerance_mm: 1e-5,
                tolerance_uv: 1e-8,
                max_cells: 1,
                max_domain_cells: 10000,
            },
        )
        .unwrap();
        assert!(!exhausted.converged && exhausted.pairs == 18 && exhausted.cells == 1);
        assert!(exhausted.lower_bound_mm <= 13.75);
        let no_witness = distance_between_face_sets(
            &model,
            &[0, 5, 10],
            &model,
            &[3, 8, 13, 17, 21, 25],
            DistanceLimits {
                tolerance_mm: 1e-5,
                tolerance_uv: 1e-8,
                max_cells: 10000,
                max_domain_cells: 1,
            },
        )
        .unwrap();
        assert!(!no_witness.converged && no_witness.witness.is_none());
        assert!(no_witness.lower_bound_mm <= 13.75);
        let same = distance_between_face_sets(
            &model,
            &[5],
            &model,
            &[5],
            DistanceLimits {
                tolerance_mm: 1e-5,
                tolerance_uv: 1e-8,
                max_cells: 10,
                max_domain_cells: 10000,
            },
        )
        .unwrap();
        assert!(same.converged && same.lower_bound_mm == 0. && same.upper_bound_mm.unwrap() < 1e-5);
        assert_eq!(same.faces, Some([5, 5]));
    }

    #[test]
    fn separated_boxes_have_global_face_witnesses() {
        let a = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let b = crate::cuboid([3., 0., 0.], [4., 1., 1.]).unwrap();
        let r = distance(&a, &b, 0.001, 1e-7, 100000, 1000000).unwrap();
        assert!(r.converged);
        assert!(r.lower_bound_mm <= 2. && r.upper_bound_mm.unwrap() >= 2.);
        assert_eq!(r.pairs, 36);
        assert!(r.evaluated_pairs < 36);
        assert!(r.faces.is_some());
    }
    #[test]
    fn placed_annular_wall_keeps_concentric_lower_bounds() {
        let original =
            crate::circular_blend::partial_annular_quarter(20., 5., 6., 1.25, 1., 1e-7).unwrap();
        let placed = crate::transform::affine(
            &original,
            [
                [0., -1., 0., 123.],
                [0., 0., -1., -45.],
                [1., 0., 0., 67.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap();
        let before = format!("{placed:?}");
        let aa = [2, 7, 12, 16, 20, 24];
        let bb = [3, 8, 13, 17, 21, 25];
        for model in [&original, &placed] {
            let r = distance_between_face_sets(
                model,
                &aa,
                model,
                &bb,
                DistanceLimits {
                    tolerance_mm: 1e-5,
                    tolerance_uv: 1e-7,
                    max_cells: 100000,
                    max_domain_cells: 1000000,
                },
            )
            .unwrap();
            assert!(
                r.converged,
                "{} {} {:?}",
                r.reason, r.lower_bound_mm, r.upper_bound_mm
            );
            assert!(r.lower_bound_mm <= 15. && r.upper_bound_mm.unwrap() >= 15.);
            assert!(r.upper_bound_mm.unwrap() - r.lower_bound_mm <= 1e-5);
            assert_eq!(r.pairs, 36);
            let coarse = distance_between_face_sets(
                model,
                &aa,
                model,
                &bb,
                DistanceLimits {
                    tolerance_mm: 1e-5,
                    tolerance_uv: 1e-7,
                    max_cells: 1,
                    max_domain_cells: 1,
                },
            )
            .unwrap();
            assert!(coarse.lower_bound_mm > 14.99 && coarse.lower_bound_mm <= 15.);
        }
        assert_eq!(format!("{placed:?}"), before);
    }
    #[test]
    fn exhausted_budget_keeps_unvisited_pairs_in_lower_bound() {
        let a = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let b = crate::cuboid([3., 0., 0.], [4., 1., 1.]).unwrap();
        let r = distance(&a, &b, 0.001, 1e-7, 1, 1).unwrap();
        assert!(!r.converged);
        assert!(r.upper_bound_mm.is_none());
        assert!(r.lower_bound_mm <= 2.);
        assert!(r.cells <= 1 && r.domain_cells <= 1);
        assert_eq!(r.reason, "domain-work-limit");
    }
    #[test]
    fn nested_shells_do_not_claim_zero_volume_clearance() {
        let a = crate::cuboid([0.; 3], [10.; 3]).unwrap();
        let b = crate::cuboid([2.; 3], [8.; 3]).unwrap();
        let r = distance(&a, &b, 0.001, 1e-7, 100000, 1000000).unwrap();
        assert!(r.converged);
        assert!(r.lower_bound_mm <= 2. && r.upper_bound_mm.unwrap() >= 2.);
    }
    #[test]
    fn diagonal_and_touching_boxes_match_analytic_distance() {
        let a = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        for (origin, expected) in [([2., 3., 4.], 14_f64.sqrt()), ([1., 0., 0.], 0.)] {
            let b = crate::cuboid(origin, origin.map(|v| v + 1.)).unwrap();
            let r = distance(&a, &b, 0.003, 1e-7, 1000000, 8000000).unwrap();
            assert!(r.converged, "{} {:?}", r.reason, r.upper_bound_mm);
            assert!(r.lower_bound_mm <= expected && r.upper_bound_mm.unwrap() >= expected);
        }
    }
    #[test]
    fn all_face_pairs_respect_a_hole_in_the_top_cap() {
        use nurbs_core::curve::Curve;
        let line = |points: Vec<[f64; 2]>| {
            Curve::from_polyline(points.into_iter().map(|p| p.to_vec()).collect()).unwrap()
        };
        let outer = line(vec![[0., 0.], [10., 0.], [10., 10.], [0., 10.], [0., 0.]]);
        let hole = line(vec![[4., 4.], [4., 6.], [6., 6.], [6., 4.], [4., 4.]]);
        let a = crate::prism::extrude(&[vec![outer], vec![hole]], -1., 0.).unwrap();
        let b = crate::cuboid([4.75, 4.75, 2.], [5.25, 5.25, 3.]).unwrap();
        let r = distance(&a, &b, 0.003, 1e-7, 1000000, 8000000).unwrap();
        let expected = (4_f64 + 0.75 * 0.75).sqrt();
        assert!(
            r.converged,
            "{} {} {:?}",
            r.reason, r.lower_bound_mm, r.upper_bound_mm
        );
        assert!(r.lower_bound_mm <= expected && r.upper_bound_mm.unwrap() >= expected);
        assert!(r.cells <= 1000000 && r.domain_cells <= 8000000);
    }
    #[test]
    fn deterministic_box_family_matches_independent_axis_gap_formula() {
        for k in 0..24 {
            let origin = [
                (k % 4) as f64 * 0.7,
                (k % 3) as f64 * 1.1,
                (k % 5) as f64 * 0.9,
            ];
            let b = crate::cuboid(origin, origin.map(|x| x + 0.5)).unwrap();
            let a = crate::cuboid([0.; 3], [1.; 3]).unwrap();
            // Restrict this test to disjoint or touching boxes: volume overlap
            // requires a separate shell-intersection or containment formula.
            if origin.iter().all(|&x| x < 1.) {
                continue;
            }
            let expected = origin
                .iter()
                .map(|&x| (x - 1.).max(0.).powi(2))
                .sum::<f64>()
                .sqrt();
            let r = distance(&a, &b, 0.003, 1e-7, 1000000, 8000000).unwrap();
            assert!(r.converged, "case {k}: {}", r.reason);
            assert!(
                r.lower_bound_mm <= expected && r.upper_bound_mm.unwrap() >= expected,
                "case {k}"
            );
            let witness = r.witness.unwrap();
            let points = witness.points.unwrap();
            let sampled = points[0]
                .iter()
                .zip(points[1])
                .map(|(x, y)| (x - y).powi(2))
                .sum::<f64>()
                .sqrt();
            assert!((sampled - expected).abs() <= 0.003);
        }
    }
    #[test]
    fn concentric_rational_spheres_keep_a_positive_shell_gap() {
        let a = crate::analytic::sphere(2.).unwrap();
        let b = crate::analytic::sphere(5.).unwrap();
        let r = distance(&a, &b, 0.01, 1e-7, 1000000, 8000000).unwrap();
        assert!(r.lower_bound_mm <= 3. && r.upper_bound_mm.unwrap() >= 3.);
        assert!(
            r.converged,
            "{} {} {:?}",
            r.reason, r.lower_bound_mm, r.upper_bound_mm
        );
    }
}
