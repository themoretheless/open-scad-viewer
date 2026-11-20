//! Complete original-face coverage for minimum aligned interior material chords.
//! Curved same-face pairs retain a zero lower bound until a complete intrinsic
//! exclusion is available. Sampling supplies an upper witness, never coverage.
#[path = "wall_graph_slope.rs"]
mod graph_slope;
use crate::{Error, Model, Result, material_chord, material_wall, shell_distance};
use cad_predicates::Sign;
use nurbs_core::{surface::Surface, surface_distance::enclosure_distance};

pub struct Limits {
    pub wall: material_wall::Limits,
    pub pairs: usize,
    pub plane_controls: usize,
    pub normal_spans: usize,
}
pub struct Pair {
    pub faces: [usize; 2],
    pub lower_bound_mm: Option<f64>,
    pub reason: &'static str,
}
pub struct Report {
    pub candidate: material_chord::NormalReport,
    pub pairs: Vec<Pair>,
    pub total_pairs: usize,
    pub enumeration_complete: bool,
    pub lower_bound_mm: f64,
    pub interval_mm: Option<[f64; 2]>,
    pub converged: bool,
    pub reason: &'static str,
    pub plane_controls: usize,
    pub normal_spans: usize,
    pub cells: usize,
    pub domain_cells: usize,
}
pub(crate) type Plane = [[f64; 3]; 3];
#[doc(hidden)]
pub fn plane(surface: &Surface, remaining: usize) -> (Option<Plane>, usize) {
    let count = surface.control_points.iter().map(Vec::len).sum::<usize>();
    if count > remaining {
        return (None, 0);
    }
    let points = surface.control_points.iter().flatten().collect::<Vec<_>>();
    let a = points[0];
    let Some(b) = points.iter().copied().find(|p| *p != a) else {
        return (None, count);
    };
    let Some(c) = points.iter().copied().find(|p| {
        [[0, 1], [0, 2], [1, 2]].into_iter().any(|axes| {
            crate::shared_boundary::orient(&[a, b, p], Some(axes))
                .is_some_and(|sign| sign != Sign::Zero)
        })
    }) else {
        return (None, count);
    };
    if !points
        .iter()
        .all(|p| crate::shared_boundary::orient(&[a, b, c, p], None) == Some(Sign::Zero))
    {
        return (None, count);
    }
    (
        Some([
            a.as_slice().try_into().unwrap(),
            b.as_slice().try_into().unwrap(),
            c.as_slice().try_into().unwrap(),
        ]),
        count,
    )
}
#[doc(hidden)]
pub fn same_plane(a: Plane, b: Plane) -> bool {
    b.iter().all(|p| {
        crate::shared_boundary::orient(&[&a[0], &a[1], &a[2], p], None) == Some(Sign::Zero)
    })
}
fn domain(s: &Surface) -> [[f64; 2]; 2] {
    [
        [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
        [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
    ]
}

// Supplement Cartesian boxes with fixed diagonal support directions. The
// numerator is a conservative gap, and the denominator rounds upward.
const DIAGONALS: [[i8; 3]; 10] = [
    [0, 1, -1], [0, 1, 1], [1, -1, -1], [1, -1, 0], [1, -1, 1],
    [1, 0, -1], [1, 0, 1], [1, 1, -1], [1, 1, 0], [1, 1, 1],
];

fn diagonal_hull(surface: &Surface) -> [[f64; 2]; 10] {
    DIAGONALS.map(|axis| {
        let mut range = [f64::INFINITY, f64::NEG_INFINITY];
        for p in surface.control_points.iter().flatten() {
            let (mut lo, mut hi) = (0.0, 0.0);
            for (k,sign) in axis.iter().enumerate() {
                if *sign != 0 {
                    let term = if *sign < 0 { -p[k] } else { p[k] };
                    lo = (lo + term).next_down();
                    hi = (hi + term).next_up();
                }
            }
            if !lo.is_finite() || !hi.is_finite() {
                return [f64::NEG_INFINITY, f64::INFINITY];
            }
            range[0] = range[0].min(lo);
            range[1] = range[1].max(hi);
        }
        range
    })
}

fn diagonal_gap(a: &[[f64; 2]; 10], b: &[[f64; 2]; 10]) -> f64 {
    let mut lower = 0.0_f64;
    for ((x,y),axis) in a.iter().zip(b).zip(DIAGONALS) {
        let gap = (x[0]-y[1]).max(y[0]-x[1]).next_down();
        if gap > 0. {
            let length = (axis.iter().filter(|v| **v != 0).count() as f64).sqrt().next_up();
            lower = lower.max((gap / length).next_down());
        }
    }
    lower
}

/// Exclude zero-bound pairs using full-chart intervals and authored shell normals.
pub(crate) fn exclude_rooted_zero_pairs(
    model: &Model,
    pairs: &mut [Pair],
    max_sine_squared: f64,
) -> Result<Vec<[usize; 2]>> {
    use nurbs_core::normal_alignment;

    let mut bounds = vec![None; model.faces.len()];
    for use_ in &model.shells[0].faces {
        let surface = &model.faces[use_.face].surface;
        let point = std::array::from_fn::<_, 3, _>(|axis| {
            surface.control_points.iter().flatten().fold(
                [f64::INFINITY, f64::NEG_INFINITY],
                |[lo, hi], p| [lo.min(p[axis]), hi.max(p[axis])],
            )
        });
        let (mut normal, _) = normal_alignment::normal_bounds(surface, domain(surface), 64)?;
        if use_.reversed {
            normal = normal.map(|n| n.map(|[lo, hi]| [-hi, -lo]));
        }
        bounds[use_.face] = Some((point, normal));
    }
    let mut excluded = Vec::new();
    for pair in pairs.iter_mut().filter(|p| p.lower_bound_mm == Some(0.)) {
        let [a, b] = pair.faces;
        let (Some((point_a, normal_a)), Some((point_b, normal_b))) = (bounds[a], bounds[b]) else {
            continue;
        };
        if rooted_pair_incompatible([point_a, point_b], [normal_a, normal_b], max_sine_squared)? {
            pair.lower_bound_mm = None;
            excluded.push(pair.faces);
        }
    }
    Ok(excluded)
}
fn rooted_pair_incompatible(
    points: [[[f64; 2]; 3]; 2],
    normals: [Option<[[f64; 2]; 3]>; 2],
    max_sine_squared: f64,
) -> Result<bool> {
    use nurbs_core::{interval_eval::Interval, normal_alignment};
    if max_sine_squared <= 0.5 {
        if let [Some(a), Some(b)] = normals {
            // Close alignment at both ends of a material chord requires
            // opposite-facing outward normals.
            let mut dot = Interval::point(0.);
            for ([al, ah], [bl, bh]) in a.into_iter().zip(b) {
                dot = dot.add(Interval::new(al, ah)?.mul(Interval::new(bl, bh)?)?)?;
            }
            if dot.lo > 0. {
                return Ok(true);
            }
        }
    }
    normal_alignment::endpoint_chord_excluded(points, normals, max_sine_squared)
}

#[path = "material_wall_coverage_cells.rs"]
mod cells;
pub(crate) use cells::{adapt_rooted_pairs, refine_rooted_zero_pairs};

// If a line is within alpha of each unoriented endpoint normal, the normals
// must be within 2*alpha. Use an outward upper bound, not a rounded threshold.
pub(crate) fn necessary_normal_sine(sine_squared: f64) -> Result<Option<f64>> {
    if sine_squared >= 0.5 {
        return Ok(None);
    }
    let upper = ((4. * sine_squared).next_up() * (1. - sine_squared).next_up()).next_up();
    Ok((upper < 1.).then_some(upper))
}
/// Enumerates distinct and same-face pairs of every original face. A pair with
/// no refined proof still contributes zero. Missing pairs also force zero and
/// prohibit convergence. No adjacency, trimming hole or body is skipped.
pub fn inspect(
    model: &Model,
    origin: [f64; 3],
    direction: [f64; 3],
    tolerance_mm: f64,
    tolerance_uv: f64,
    max_sine_squared: f64,
    limits: Limits,
) -> Result<Report> {
    model.validate()?;
    if !tolerance_mm.is_finite()
        || tolerance_mm <= 0.
        || !max_sine_squared.is_finite()
        || !(0. ..1.).contains(&max_sine_squared)
        || !(1..=100000).contains(&limits.pairs)
        || !(1..=1000000).contains(&limits.plane_controls)
        || !(1..=100000).contains(&limits.normal_spans)
        || !(1..=1000000).contains(&limits.wall.distance_cells)
        || !(1..=8000000).contains(&limits.wall.distance_domain_cells)
    {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Whole-wall coverage requires finite tolerances and bounded positive work",
        ));
    }
    let candidate = material_chord::inspect_with_normals(
        model,
        origin,
        direction,
        tolerance_uv,
        limits.wall.material,
        max_sine_squared,
        limits.wall.normal_spans,
    )?;
    let upper = (candidate.aligned == Some(true) && candidate.chord.proven)
        .then_some(candidate.chord.length_interval_mm)
        .flatten()
        .map(|length| length[1]);
    let coverage = cover_pairs(
        model, tolerance_mm, tolerance_uv, max_sine_squared,
        PairLimits {
            pairs: limits.pairs,
            plane_controls: limits.plane_controls,
            normal_spans: limits.normal_spans,
            distance_cells: limits.wall.distance_cells,
            distance_domain_cells: limits.wall.distance_domain_cells,
        },
        upper, true,
    )?;
    let mut report = Report {
        candidate,
        pairs: coverage.pairs,
        total_pairs: coverage.total_pairs,
        enumeration_complete: coverage.enumeration_complete,
        lower_bound_mm: coverage.lower_bound_mm.unwrap_or(0.),
        interval_mm: None,
        converged: false,
        reason: "candidate-unproven",
        plane_controls: coverage.plane_controls,
        normal_spans: coverage.normal_spans,
        cells: coverage.cells,
        domain_cells: coverage.domain_cells,
    };
    report.reason = if !report.candidate.chord.proven {
        "material-chord-unproven"
    } else if report.candidate.aligned != Some(true) {
        "candidate-normal-unproven"
    } else {
        "whole-wall-bounds"
    };
    if report.reason == "whole-wall-bounds" {
        let upper = report.candidate.chord.length_interval_mm.unwrap()[1];
        if coverage.lower_bound_mm.is_none() || report.lower_bound_mm > upper {
            return Err(Error::new(
                "BREP_INVALID_INPUT",
                "Whole-wall coverage contradicts its material witness",
            ));
        }
        report.interval_mm = Some([report.lower_bound_mm, upper]);
        report.converged = report.enumeration_complete
            && (upper - report.lower_bound_mm).next_up() <= tolerance_mm;
        if !report.enumeration_complete {
            report.reason = "face-pair-limit";
        }
    }
    Ok(report)
}

pub(crate) struct PairCoverage {
    pub pairs: Vec<Pair>,
    pub total_pairs: usize,
    pub enumeration_complete: bool,
    pub lower_bound_mm: Option<f64>,
    pub plane_controls: usize,
    pub normal_spans: usize,
    pub cells: usize,
    pub domain_cells: usize,
}

pub(crate) struct PairLimits {
    pub pairs: usize,
    pub plane_controls: usize,
    pub normal_spans: usize,
    pub distance_cells: usize,
    pub distance_domain_cells: usize,
}

pub(crate) fn cover_pairs(
    model: &Model,
    tolerance_mm: f64,
    tolerance_uv: f64,
    max_sine_squared: f64,
    limits: PairLimits,
    candidate_upper: Option<f64>,
    refine_trims: bool,
) -> Result<PairCoverage> {
    let count = model.faces.len();
    let total_pairs = count
        .checked_mul(count + 1)
        .and_then(|n| n.checked_div(2))
        .ok_or_else(|| Error::new("BREP_RESOURCE_LIMIT", "Whole-wall face pair count overflow"))?;
    let mut used_controls = 0;
    let (planes, enclosures): (Vec<_>, Vec<_>) = model
        .faces
        .iter()
        .map(|f| {
            let (p, used) = plane(&f.surface, limits.plane_controls - used_controls);
            used_controls += used;
            // Positive rational weights enclose the entire original chart in
            // the Cartesian control hull. Trimming only restricts that image.
            // Keep this bound even after subdivision work is exhausted.
            let enclosure = (used > 0).then(|| {
                std::array::from_fn::<_, 3, _>(|axis| {
                    f.surface
                        .control_points
                        .iter()
                        .flatten()
                        .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| {
                            [lo.min(p[axis]), hi.max(p[axis])]
                        })
                })
            });
            (p, enclosure)
        })
        .unzip();
    let diagonal_hulls: Vec<_> = model.faces.iter().zip(&enclosures)
        .map(|(face, bounds)| bounds.as_ref().map(|_| diagonal_hull(&face.surface))).collect();
    let graphs: Vec<_> = model.faces.iter().zip(&planes).map(|(face, plane)| {
        if plane.is_some() {return None;}
        let (graph,cost)=graph_slope::inspect(&face.surface,limits.plane_controls-used_controls);
        used_controls+=cost;
        graph
    }).collect();
    let necessary = necessary_normal_sine(max_sine_squared)?;
    let mut report = PairCoverage {
        pairs: Vec::with_capacity(total_pairs.min(limits.pairs)),
        total_pairs,
        enumeration_complete: false,
        lower_bound_mm: None,
        plane_controls: used_controls,
        normal_spans: 0,
        cells: 0,
        domain_cells: 0,
    };
    let mut lower = f64::INFINITY;
    'pairs: for a in 0..count {
        for b in a..count {
            if report.pairs.len() == limits.pairs {
                break 'pairs;
            }
            let enclosure_lower = match (&enclosures[a], &enclosures[b]) {
                (Some(a), Some(b)) => enclosure_distance(a, b)?.0,
                _ => 0.,
            };
            let enclosure_lower = match (&diagonal_hulls[a], &diagonal_hulls[b]) {
                (Some(x), Some(y)) => enclosure_lower.max(diagonal_gap(x,y)),
                _ => enclosure_lower,
            };
            let mut pair = Pair {
                faces: [a, b],
                lower_bound_mm: Some(enclosure_lower),
                reason: "control-hull-distance-bound",
            };
            if matches!((&graphs[a], &graphs[b]), (Some(x),Some(y)) if graph_slope::excludes(x,y,a==b,max_sine_squared)) {
                pair.lower_bound_mm=None;
                pair.reason="graph-slope-chord-excluded";
            } else if a == b {
                if planes[a].is_some() {
                    pair.lower_bound_mm = None;
                    pair.reason = "planar-self-excluded";
                } else {
                    pair.reason = "self-pair-unresolved";
                }
            } else if matches!((planes[a],planes[b]),(Some(x),Some(y)) if same_plane(x,y)) {
                pair.lower_bound_mm = None;
                pair.reason = "coplanar-chord-excluded";
            } else {
                let remaining = limits.normal_spans - report.normal_spans;
                if let Some(threshold) = necessary.filter(|_| remaining > 0) {
                    let normal = nurbs_core::normal_alignment::inspect_pair(
                        [&model.faces[a].surface, &model.faces[b].surface],
                        [
                            domain(&model.faces[a].surface),
                            domain(&model.faces[b].surface),
                        ],
                        threshold,
                        remaining,
                    )?;
                    report.normal_spans += normal.spans;
                    if normal.aligned == Some(false) {
                        pair.lower_bound_mm = None;
                        pair.reason = "endpoint-normal-excluded";
                    }
                }
                let enclosure_sufficient = candidate_upper
                    .is_some_and(|upper| (upper - enclosure_lower).next_up() <= tolerance_mm);
                if refine_trims && pair.lower_bound_mm.is_some() && !enclosure_sufficient {
                    let cells = limits.distance_cells - report.cells;
                    let domains = limits.distance_domain_cells - report.domain_cells;
                    if cells > 0 && domains > 0 {
                        let d = shell_distance::distance_between_face_sets(
                            model,
                            &[a],
                            model,
                            &[b],
                            shell_distance::DistanceLimits {
                                tolerance_mm,
                                tolerance_uv,
                                max_cells: cells,
                                max_domain_cells: domains,
                            },
                        )?;
                        report.cells += d.cells;
                        report.domain_cells += d.domain_cells;
                        pair.lower_bound_mm = Some(enclosure_lower.max(d.lower_bound_mm));
                        pair.reason = "complete-face-distance-bound";
                    }
                }
            }
            if let Some(value) = pair.lower_bound_mm {
                lower = lower.min(value);
            }
            report.pairs.push(pair);
        }
    }
    report.enumeration_complete = report.pairs.len() == total_pairs;
    if !report.enumeration_complete {
        lower = 0.;
    }
    report.lower_bound_mm = lower.is_finite().then_some(lower);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn limits() -> Limits {
        Limits {
            wall: material_wall::Limits {
                material: crate::material_segment::tests::limits(),
                distance_cells: 10000,
                distance_domain_cells: 1000000,
                normal_spans: 100,
            },
            pairs: 10000,
            plane_controls: 10000,
            normal_spans: 10000,
        }
    }
    #[test]
    fn disjoint_oblique_patches_with_overlapping_boxes_have_positive_clearance() {
        let model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let mut a = model.faces[0].surface.clone();
        a.control_points = vec![
            vec![vec![0., 2., 0.], vec![0., 2., 1.]],
            vec![vec![2., 0., 0.], vec![2., 0., 1.]],
        ];
        let mut b = a.clone();
        for p in b.control_points.iter_mut().flatten() {
            p[1] += 1.;
        }
        let gap = diagonal_gap(&diagonal_hull(&a), &diagonal_hull(&b));
        assert!(gap > 0.707106 && gap <= std::f64::consts::FRAC_1_SQRT_2);
        assert_eq!(diagonal_gap(&diagonal_hull(&a), &diagonal_hull(&a)), 0.);
    }

    #[test]
    fn all_box_faces_and_diagonal_pairs_qualify_the_true_smallest_width() {
        let model = crate::cuboid([0.; 3], [10., 20., 30.]).unwrap();
        let before = format!("{model:?}");
        let r = inspect(
            &model,
            [-2., 10., 15.],
            [14., 0., 0.],
            1e-5,
            1e-7,
            1e-6,
            limits(),
        )
        .unwrap();
        assert_eq!(r.total_pairs, 21);
        assert_eq!(r.pairs.len(), 21);
        assert_eq!(
            r.pairs
                .iter()
                .filter(|p| p.reason == "planar-self-excluded")
                .count(),
            6
        );
        assert!(r.enumeration_complete && r.converged);
        let d = r.interval_mm.unwrap();
        assert!(d[0] <= 10. && d[1] >= 10. && d[1] - d[0] <= 1e-5);
        assert_eq!(format!("{model:?}"), before);
    }
    #[test]
    fn control_hull_bounds_survive_minimal_distance_work_and_face_permutation() {
        let mut model = crate::cuboid([10., -7., 5.], [20., 13., 35.]).unwrap();
        for reversed in [false, true] {
            if reversed {
                let count = model.faces.len();
                model.faces.reverse();
                for shell in &mut model.shells {
                    for use_ in &mut shell.faces {
                        use_.face = count - 1 - use_.face;
                    }
                }
                model.rebuild_topology_ids();
            }
            let mut limited = limits();
            limited.wall.distance_cells = 1;
            limited.wall.distance_domain_cells = 1;
            let r = inspect(
                &model,
                [8., 3., 20.],
                [14., 0., 0.],
                1e-5,
                1e-7,
                1e-6,
                limited,
            )
            .unwrap();
            assert!(r.enumeration_complete && r.converged);
            assert_eq!(r.cells, 0);
            assert_eq!(r.domain_cells, 0);
            assert!(
                r.pairs
                    .iter()
                    .any(|p| p.reason == "control-hull-distance-bound")
            );
            let d = r.interval_mm.unwrap();
            assert!(d[0] <= 10. && d[1] >= 10. && d[1] - d[0] <= 1e-5);
        }
    }
    #[test]
    fn missing_pairs_and_plane_work_never_become_whole_wall_success() {
        let model = crate::cuboid([0.; 3], [10., 20., 30.]).unwrap();
        let mut limited = limits();
        limited.pairs = 1;
        let r = inspect(
            &model,
            [-2., 10., 15.],
            [14., 0., 0.],
            100.,
            1e-7,
            1e-6,
            limited,
        )
        .unwrap();
        assert!(!r.enumeration_complete && !r.converged && r.lower_bound_mm == 0.);
        assert_eq!(r.reason, "face-pair-limit");
        let mut limited = limits();
        limited.plane_controls = 1;
        let r = inspect(
            &model,
            [-2., 10., 15.],
            [14., 0., 0.],
            1e-5,
            1e-7,
            1e-6,
            limited,
        )
        .unwrap();
        assert!(r.enumeration_complete && !r.converged && r.lower_bound_mm == 0.);
        assert_eq!(
            r.pairs
                .iter()
                .filter(|p| p.reason == "self-pair-unresolved")
                .count(),
            6
        );
    }
    #[test]
    fn a_long_chord_does_not_replace_the_global_minimum() {
        let model = crate::cuboid([0.; 3], [10., 20., 30.]).unwrap();
        let r = inspect(
            &model,
            [5., -2., 15.],
            [0., 24., 0.],
            1e-5,
            1e-7,
            1e-6,
            limits(),
        )
        .unwrap();
        let d = r.interval_mm.unwrap();
        assert!(r.enumeration_complete && !r.converged);
        assert!(d[0] > 9.99 && d[0] <= 10. && d[1] >= 20. && d[1] < 20.01);
    }
    #[test]
    fn all_open_enclosure_walls_and_floor_contribute_to_the_minimum() {
        let model = crate::operations::boolean(
            &crate::cuboid([0.; 3], [40., 30., 20.]).unwrap(),
            &crate::cuboid([1.4, 1.4, 2.], [38.6, 28.6, 22.]).unwrap(),
            "difference",
        )
        .unwrap();
        let r = inspect(
            &model,
            [-2., 15., 10.],
            [3.5, 0., 0.],
            1e-5,
            1e-7,
            1e-6,
            limits(),
        )
        .unwrap();
        assert_eq!(
            r.total_pairs,
            model.faces.len() * (model.faces.len() + 1) / 2
        );
        let d = r.interval_mm.unwrap();
        assert!(r.enumeration_complete && r.converged);
        assert!(d[0] <= 1.4 && d[1] >= 1.4 && d[1] - d[0] <= 1e-5);
    }
    #[test]
    fn warped_controls_and_unfinished_plane_checks_cannot_exclude_a_self_pair() {
        let model = crate::cuboid([0.; 3], [10., 20., 30.]).unwrap();
        let source = &model.faces[0].surface;
        assert!(plane(source, 100).0.is_some());
        assert!(plane(source, 1).0.is_none());
        let axis = (0..3)
            .find(|&k| {
                source
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[k] == source.control_points[0][0][k])
            })
            .unwrap();
        let mut warped = source.clone();
        warped.control_points[1][1][axis] += 1e-12;
        assert!(plane(&warped, 100).0.is_none());
        let mut rational = source.clone();
        rational.weights[0][0] *= 0.25;
        assert!(plane(&rational, 100).0.is_some());
    }
    #[test]
    fn curved_self_pairs_remain_visible_even_with_a_valid_radial_witness() {
        let model = crate::cylinder(5., 6.).unwrap();
        let r = inspect(
            &model,
            [-7., -7., 3.],
            [14., 14., 0.],
            1e-5,
            1e-7,
            1e-6,
            limits(),
        )
        .unwrap();
        assert!(r.enumeration_complete);
        assert!(
            r.pairs
                .iter()
                .any(|p| p.faces[0] == p.faces[1] && p.reason == "self-pair-unresolved")
        );
        assert_eq!(r.lower_bound_mm, 0.);
        assert!(!r.converged);
        assert!(r.candidate.chord.proven && r.candidate.aligned == Some(true));
        assert!(r.interval_mm.unwrap()[1] >= 10.);
    }
}
