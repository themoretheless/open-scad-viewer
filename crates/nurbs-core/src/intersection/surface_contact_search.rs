//! Conservative search over the full product of two natural surface domains.
//! Spatial separation or a complete outside-trim classification removes a cell. A section
//! witness proves existence, never coverage of its surrounding intersection arc.
use crate::{
    Result, check,
    foundation::guards::Budget,
    surface::Surface,
    surface_contact::{self, Witness},
};
use std::collections::VecDeque;

pub type Cell = [[[f64; 2]; 2]; 2];
#[derive(Clone, Debug)]
pub struct Report {
    pub contact: Option<Witness>,
    pub cells: usize,
    pub domain_cells: usize,
    /// Empty only after all parameter pairs have been excluded.
    pub unresolved: Vec<Cell>,
    pub absence_proven: bool,
}
/// Conservative complete-rectangle classification. Implementations must return
/// Outside only when the entire rectangle misses their original material domain,
/// and Inside only when it lies wholly inside. Search authority is conditional
/// on this contract; source B-rep adapters use freshly qualified original loops.
pub trait DomainClassifier {
    fn classify_domain(
        &self,
        rectangle: [[f64; 2]; 2],
        max_cells: usize,
    ) -> Result<DomainClassification>;
}
pub struct DomainClassification {
    pub location: crate::trim_domain::Location,
    pub cells: usize,
}
impl DomainClassifier for crate::trim_domain::TrimDomain {
    fn classify_domain(
        &self,
        rectangle: [[f64; 2]; 2],
        max_cells: usize,
    ) -> Result<DomainClassification> {
        let r = self.classify(rectangle, max_cells)?;
        Ok(DomainClassification {
            location: r.location,
            cells: r.cells,
        })
    }
}
/// Original-source classifiers can retain root-valued boundaries without
/// manufacturing trimmed curves. Only complete classifications prune or admit.
pub fn search_domains(
    a: &Surface,
    b: &Surface,
    domains: [&dyn DomainClassifier; 2],
    max_cells: usize,
    max_domain_cells: usize,
) -> Result<Report> {
    check(
        !(a.periodic_u || a.periodic_v || b.periodic_u || b.periodic_v),
        "Periodic source domains require branch-aware classification",
    )?;
    check(
        (1..=1_000_000).contains(&max_domain_cells),
        "Bound original domain classification work",
    )?;
    search_impl(a, b, max_cells, Some([domains[0],domains[1]]), max_domain_cells, false, None)
}
fn natural(s: &Surface) -> [[f64; 2]; 2] {
    [
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    ]
}
/// Stops at the first contact witness or the work limit. The unprocessed cells
/// remain explicit, including the current search cell. No mesh or seed convergence is
/// used as a proof of absence. This searches surface charts, not trimmed faces.
pub fn search(a: &Surface, b: &Surface, max_cells: usize) -> Result<Report> {
    search_impl(a, b, max_cells, None, 0, false, None)
}
/// Full native-chart search with additional certified control-hull pruning.
pub fn search_with_control_hulls(a: &Surface, b: &Surface, max_cells: usize) -> Result<Report> {
    search_impl(a, b, max_cells, None, 0, true, None)
}
/// Search the closed product of two explicit native chart rectangles.
/// A wrapped face must be covered in the native period by the caller.
pub fn search_chart_rectangles(
    a: &Surface,
    b: &Surface,
    rectangles: Cell,
    max_cells: usize,
) -> Result<Report> {
    search_impl(a, b, max_cells, None, 0, false, Some(rectangles))
}
/// Search authored nonperiodic trimmed charts. Only complete outside
/// classifications prune cells; only two inside classifications accept roots.
pub fn search_trimmed(
    a: &Surface,
    b: &Surface,
    domains: [&crate::trim_domain::TrimDomain; 2],
    max_cells: usize,
    max_domain_cells: usize,
) -> Result<Report> {
    check(
        !(a.periodic_u || a.periodic_v || b.periodic_u || b.periodic_v),
        "Periodic trim charts require branch-aware contact classification",
    )?;
    check(
        (1..=1_000_000).contains(&max_domain_cells),
        "Trim contact work budget must be in 1..1000000",
    )?;
    search_impl(a, b, max_cells, Some([domains[0],domains[1]]), max_domain_cells, false, None)
}
/// Sweep admission additionally prunes whole cells using outward oblique
/// rational control hulls. Existing plain contact accounting stays unchanged.
pub fn search_trimmed_with_control_hulls(
    a: &Surface,
    b: &Surface,
    domains: [&crate::trim_domain::TrimDomain; 2],
    max_cells: usize,
    max_domain_cells: usize,
) -> Result<Report> {
    check(
        !(a.periodic_u || a.periodic_v || b.periodic_u || b.periodic_v),
        "Periodic trim charts require branch-aware contact classification",
    )?;
    check(
        (1..=1_000_000).contains(&max_domain_cells),
        "Trim contact work budget must be in 1..1000000",
    )?;
    search_impl(a, b, max_cells, Some([domains[0],domains[1]]), max_domain_cells, true, None)
}
fn search_impl(
    a: &Surface,
    b: &Surface,
    max_cells: usize,
    domains: Option<[&dyn DomainClassifier; 2]>,
    max_domain_cells: usize,
    control_hulls: bool,
    rectangles: Option<Cell>,
) -> Result<Report> {
    a.validate()?;
    b.validate()?;
    check(
        (1..=100_000).contains(&max_cells),
        "Surface contact work budget must be in 1..100000",
    )?;
    let domains_uv = [natural(a), natural(b)];
    let initial = rectangles.unwrap_or(domains_uv);
    check(
        initial.iter().zip(domains_uv).all(|(axes, native)| {
            axes.iter().zip(native).all(|(&[lo, hi], [start, end])| {
                start <= lo && lo < hi && hi <= end
            })
        }),
        "Surface contact rectangles must have positive extent within native domains",
    )?;
    let knots = [&a.knots_u, &a.knots_v, &b.knots_u, &b.knots_v];
    let mut queue = VecDeque::from([initial]);
    let mut stalled = Vec::new();
    let mut cells = 0;
    let mut contact = None;
    let mut domain_cells = 0;
    let classify = |boxes: Cell, used: &mut usize| -> Result<crate::trim_domain::Location> {
        use crate::trim_domain::Location;
        let Some(domains) = domains else {
            return Ok(Location::Inside);
        };
        let mut inside = true;
        for i in 0..2 {
            if *used == max_domain_cells {
                return Ok(Location::Unresolved);
            }
            let allowance = (max_domain_cells - *used).min(100_000);
            let r = domains[i].classify_domain(boxes[i], allowance)?;
            check(
                r.cells <= allowance,
                "Domain classifier exceeded its shared work allowance",
            )?;
            *used += r.cells;
            if r.location == Location::Outside {
                return Ok(Location::Outside);
            }
            inside &= r.location == Location::Inside;
        }
        Ok(if inside {
            Location::Inside
        } else {
            Location::Unresolved
        })
    };
    // Unified guard backing the max_cells work limit (item 1065); it fires
    // only if the cell bookkeeping above is ever broken.
    let mut guard = Budget::with_iterations(max_cells)?.guard("surface_contact_search");
    let mut prepared_a=surface_contact::PreparedSurface::new(a)?;
    let mut prepared_b=surface_contact::PreparedSurface::new(b)?;
    while cells < max_cells {
        guard.tick()?;
        guard.check()?;
        let Some(cell) = queue.pop_front() else { break };
        cells += 1;
        let aa = prepared_a.bounds(cell[0])?;
        let bb = prepared_b.bounds(cell[1])?;
        if (0..3).any(|k| aa[k].hi < bb[k].lo || bb[k].hi < aa[k].lo) {
            continue;
        }
        if control_hulls
            && crate::surface_distance::rectangle_control_gap(a, b, cell)?
                .is_some_and(|gap| gap > 0.)
        {
            continue;
        }
        if surface_contact::excludes_cell(&mut prepared_a, &mut prepared_b, cell)? {
            continue;
        }
        if classify(cell, &mut domain_cells)? == crate::trim_domain::Location::Outside {
            continue;
        }
        if domains.is_some() && domain_cells == max_domain_cells {
            queue.push_front(cell);
            break;
        }
        // Overlap search neighborhoods so a root on an artificial subdivision
        // plane can still be strictly enclosed. These probes prove existence
        // only; they never remove cells from the coverage queue.
        let mut probe = cell;
        for k in 0..4 {
            let [lo, hi] = cell[k / 2][k % 2];
            let [start, end] = initial[k / 2][k % 2];
            let width = (hi - lo) * 0.5;
            let lower_knot = knots[k].partition_point(|&t| t <= lo);
            let upper_knot = knots[k].partition_point(|&t| t < hi);
            let span_start = knots[k].get(lower_knot.saturating_sub(1)).copied().unwrap_or(start);
            let span_end = knots[k].get(upper_knot).copied().unwrap_or(end);
            probe[k / 2][k % 2] = [
                (lo - width).max(start).max(span_start),
                (hi + width).min(end).min(span_end),
            ];
        }
        for driver in 0..4 {
            let side = driver / 2;
            let axis = driver % 2;
            let fixed = cell[side][axis][0] * 0.5 + cell[side][axis][1] * 0.5;
            let (first, second) = if side == 0 {
                (&mut prepared_a, &mut prepared_b)
            } else {
                (&mut prepared_b, &mut prepared_a)
            };
            if let surface_contact::Verdict::Witness(mut witness) = surface_contact::certify_prepared(
                first, second, axis, fixed, probe[side][1 - axis], probe[1 - side],
            )? {
                if side == 1 {
                    std::mem::swap(&mut witness.first_uv, &mut witness.second_uv);
                }
                if classify([witness.first_uv, witness.second_uv], &mut domain_cells)?
                    == crate::trim_domain::Location::Inside
                {
                    contact = Some(witness);
                    break;
                }
            }
        }
        if contact.is_some() || (domains.is_some() && domain_cells == max_domain_cells) {
            queue.push_front(cell);
            break;
        }
        // Normalize by original parameter widths so rescaled charts do not
        // starve one axis. Split both closed halves: their shared boundary is
        // deliberately retained, including possible tangent contacts.
        let split = (0..4).filter_map(|k| {
            let [lo, hi] = cell[k / 2][k % 2];
            let [start, end] = initial[k / 2][k % 2];
            let mid = lo * 0.5 + hi * 0.5;
            let nearest = knots[k].partition_point(|&t| t < mid);
            let knot = [nearest.checked_sub(1), Some(nearest)].into_iter().flatten()
                .filter_map(|i| knots[k].get(i).copied())
                .filter(|&t| lo < t && t < hi)
                .min_by(|a, b| (a - mid).abs().total_cmp(&(b - mid).abs()));
            let t = knot.unwrap_or(mid);
            (lo < t && t < hi).then_some((k, t, knot.is_some(), (hi - lo) / (end - start)))
        }).max_by(|a, b| a.2.cmp(&b.2).then_with(|| a.3.total_cmp(&b.3)));
        let Some((axis, mid, _, _)) = split else {
            stalled.push(cell);
            continue;
        };
        let mut left = cell;
        let mut right = cell;
        left[axis / 2][axis % 2][1] = mid;
        right[axis / 2][axis % 2][0] = mid;
        queue.push_back(left);
        queue.push_back(right);
    }
    stalled.extend(queue);
    Ok(Report {
        contact,
        cells,
        domain_cells,
        absence_proven: stalled.is_empty(),
        unresolved: stalled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plane() -> Surface {
        Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            weights: vec![vec![1.; 2]; 2],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![1., 0., 0.], vec![1., 1., 0.]],
            ],
            periodic_u: false,
            periodic_v: false,
        }
    }
    #[test]
    fn separated_charts_are_proven_and_crossing_retains_unresolved_volume() {
        let a = plane();
        let mut b = plane();
        for row in &mut b.control_points {
            for p in row {
                p[2] = 2.;
            }
        }
        let r = search(&a, &b, 1).unwrap();
        assert!(r.absence_proven);
        assert_eq!(r.cells, 1);
        for row in &mut b.control_points {
            for p in row {
                p[2] = p[1] - 0.5;
                p[1] = 0.5;
            }
        }
        let r = search(&a, &b, 100).unwrap();
        assert!(r.contact.is_some());
        assert!(!r.absence_proven);
        assert_eq!(r.unresolved, vec![[natural(&a), natural(&b)]]);
    }
    #[test]
    fn full_product_exclusion_separates_overlapping_axis_aligned_hulls() {
        let a = plane();
        let mut b = plane();
        for p in b.control_points.iter_mut().flatten() {
            let (u, v) = (p[0], p[1]);
            *p = vec![1. + u, 1.5 - u, v - 0.5];
        }
        let cell = [natural(&a), natural(&b)];
        let aa = surface_contact::PreparedSurface::new(&a).unwrap().bounds(cell[0]).unwrap();
        let bb = surface_contact::PreparedSurface::new(&b).unwrap().bounds(cell[1]).unwrap();
        assert!((0..3).all(|k| aa[k].hi >= bb[k].lo && bb[k].hi >= aa[k].lo));
        for (first, second) in [(&a, &b), (&b, &a)] {
            let result = search(first, second, 1).unwrap();
            assert!(result.absence_proven);
            assert_eq!(result.cells, 1);
        }
    }

    #[test]
    fn short_transverse_contact_is_found_from_either_surface() {
        let a = plane();
        let mut b = plane();
        for p in b.control_points.iter_mut().flatten() {
            let (u, v) = (p[0], p[1]);
            *p = vec![0.125 + 0.25 * u, 0.25, v - 0.5];
        }
        let ab = search(&a, &b, 1).unwrap();
        let ba = search(&b, &a, 1).unwrap();
        let w = ab.contact.unwrap();
        let rev = ba.contact.unwrap();
        assert_eq!(w.first_uv, rev.second_uv);
        assert_eq!(w.second_uv, rev.first_uv);
        assert_eq!(ab.unresolved, vec![[natural(&a), natural(&b)]]);
    }

    #[test]
    fn native_knot_split_preserves_both_closed_sides() {
        let mut a = plane();
        let b = a.clone();
        a.knots_u = vec![0., 0., 0.125, 1., 1.];
        a.control_points.insert(1, vec![vec![0.125, 0., 0.], vec![0.125, 1., 0.]]);
        a.weights.insert(1, vec![1.; 2]);
        let report = search(&a, &b, 1).unwrap();
        assert!(report.contact.is_none());
        let mut left = [natural(&a), natural(&b)];
        let mut right = left;
        left[0][0][1] = 0.125;
        right[0][0][0] = 0.125;
        assert_eq!(report.unresolved, vec![left, right]);
    }

    #[test]
    fn periodic_contact_search_keeps_only_the_certified_chart_cover() {
        let profile = crate::curve::Curve {
            degree: 1,
            knots: vec![-0.25, 0., 0.25, 0.5, 0.75, 1., 1.25],
            control_points: [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 0.]]
                .map(Vec::from).to_vec(),
            weights: vec![1.; 5],
            periodic: true,
        };
        let wall = crate::surface::extrude(&profile, [0., 0., 1.]).unwrap();
        let mut section = plane();
        for point in section.control_points.iter_mut().flatten() {
            point[2] = 0.5;
        }
        assert!(!search(&wall, &section, 1).unwrap().absence_proven);
        let cover = [[[0., 1.], [0., 0.25]], natural(&section)];
        let report = search_chart_rectangles(&wall, &section, cover, 1).unwrap();
        assert!(report.absence_proven);
        assert_eq!(report.cells, 1);

        let mut invalid = cover;
        invalid[0][0][1] = 1.25;
        assert!(search_chart_rectangles(&wall, &section, invalid, 1).is_err());
    }

    #[test]
    fn coincident_charts_keep_full_parameter_coverage() {
        let a = plane();
        let r = search(&a, &a, 7).unwrap();
        assert!(!r.absence_proven);
        assert!(r.contact.is_none());
        assert_eq!(r.cells, 7);
        // Every retained cell is unresolved, and no section exclusion may
        // discard the diagonal {(u,v,u,v)} of the full parameter product.
        for i in 0..=16 {
            for j in 0..=16 {
                let p = [i as f64 / 16., j as f64 / 16.];
                assert!(r.unresolved.iter().any(|c| {
                    (0..2).all(|s| (0..2).all(|k| c[s][k][0] <= p[k] && c[s][k][1] >= p[k]))
                }));
            }
        }
    }
    #[test]
    fn overlapping_initial_bounds_need_subdivision_to_prove_separation() {
        let mut a = plane();
        for row in &mut a.control_points {
            for p in row {
                p[2] = p[0] + p[1];
            }
        }
        let mut b = a.clone();
        for row in &mut b.control_points {
            for p in row {
                p[2] += 0.5;
            }
        }
        assert!(!search(&a, &b, 1).unwrap().absence_proven);
        let r = search(&a, &b, 10000).unwrap();
        assert!(
            r.absence_proven,
            "{} unresolved after {}",
            r.unresolved.len(),
            r.cells
        );
        assert!(r.contact.is_none());
    }
    #[test]
    fn tangent_root_is_never_lost_at_subdivision_boundaries() {
        let a = plane();
        let mut b = plane();
        b.degree_u = 2;
        b.knots_u = vec![0., 0., 0., 1., 1., 1.];
        b.weights = vec![vec![1.; 2]; 3];
        b.control_points = (0..3)
            .map(|i| {
                (0..2)
                    .map(|j| vec![i as f64 * 0.5, j as f64, [0.25, -0.25, 0.25][i]])
                    .collect()
            })
            .collect();
        let r = search(&a, &b, 127).unwrap();
        assert!(!r.absence_proven);
        assert!(r.contact.is_none());
        assert!(r
            .unresolved
            .iter()
            .any(|c| c.iter().flatten().all(|d| d[0] <= 0.5 && d[1] >= 0.5)));
    }

    #[test]
    fn cell_guard_matches_the_work_limit() {
        // Guard sized exactly at max_cells: the loop can never outrun it.
        let mut guard = Budget::with_iterations(7)
            .unwrap()
            .guard("surface_contact_search");
        for _ in 0..7 {
            guard.tick().unwrap();
        }
        let err = guard.tick().unwrap_err();
        assert_eq!(err.code, crate::RESOURCE_LIMIT, "{err:?}");
        assert!(err.contains("surface_contact_search"));
        // And the public search still honors its own limit unchanged.
        let a = plane();
        let r = search(&a, &a, 7).unwrap();
        assert_eq!(r.cells, 7);
    }
}
