//! Numerical proposals only. Original-source operators and the complete mixed
//! census are the authority; Newton convergence never proves a root or absence.
use super::*;
const AXES: [FiberAxis; 4] = [
    FiberAxis::FirstU,
    FiberAxis::FirstV,
    FiberAxis::SecondU,
    FiberAxis::SecondV,
];
fn det(a: [[f64; 3]; 3]) -> f64 {
    a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
        - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
        + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
}
fn solve(a: [[f64; 3]; 3], rhs: [f64; 3]) -> Option<[f64; 3]> {
    let d = det(a);
    if !d.is_finite() || d == 0. {
        return None;
    }
    let mut out = [0.; 3];
    for k in 0..3 {
        let mut b = a;
        for i in 0..3 {
            b[i][k] = rhs[i];
        }
        out[k] = det(b) / d;
    }
    out.iter().all(|x| x.is_finite()).then_some(out)
}
fn system(
    source: &FiberSources,
    domain: [[f64; 2]; 4],
    x: [f64; 4],
) -> Option<([f64; 3], [[f64; 4]; 3])> {
    let p: [f64; 4] = std::array::from_fn(|k| domain[k][0] + x[k] * (domain[k][1] - domain[k][0]));
    let a = source.first().evaluate(p[0], p[1]).ok()?;
    let b = source.second().evaluate(p[2], p[3]).ok()?;
    let (au, av) = a.first_derivatives()?;
    let (bu, bv) = b.first_derivatives()?;
    let columns = [au, av, bu.map(|v| -v), bv.map(|v| -v)];
    Some((
        std::array::from_fn(|k| a.point[k] - b.point[k]),
        std::array::from_fn(|k| {
            std::array::from_fn(|j| columns[j][k] * (domain[j][1] - domain[j][0]))
        }),
    ))
}
fn polish(
    source: &FiberSources,
    domain: [[f64; 2]; 4],
    mut x: [f64; 4],
    free: usize,
) -> Option<[f64; 4]> {
    let unknown: Vec<_> = (0..4).filter(|&k| k != free).collect();
    for _ in 0..20 {
        let (r, j) = system(source, domain, x)?;
        let m = std::array::from_fn(|i| std::array::from_fn(|k| j[i][unknown[k]]));
        let step = solve(m, r)?;
        let mut scale = 1.;
        // Keep proposals in the natural parameter product. This line search is
        // not a root existence argument.
        while scale >= 1. / 1024.
            && unknown
                .iter()
                .enumerate()
                .any(|(i, &k)| !(0. ..=1.).contains(&(x[k] - scale * step[i])))
        {
            scale *= 0.5;
        }
        if scale < 1. / 1024. {
            return None;
        }
        for (i, &k) in unknown.iter().enumerate() {
            x[k] -= scale * step[i];
        }
        if step.iter().all(|v| v.abs() * scale < 1e-12) {
            return Some(x);
        }
    }
    None
}
fn proposal(
    source: &FiberSources,
    domain: [[f64; 2]; 4],
    x: [f64; 4],
    free: usize,
    h: f64,
) -> [[f64; 2]; 4] {
    let slope = system(source, domain, x).and_then(|(_, j)| {
        let cols: Vec<_> = (0..4).filter(|&k| k != free).collect();
        solve(
            std::array::from_fn(|i| std::array::from_fn(|k| j[i][cols[k]])),
            std::array::from_fn(|i| -j[i][free]),
        )
        .map(|r| {
            let mut d = [1.; 4];
            for (i, &k) in cols.iter().enumerate() {
                d[k] = r[i];
            }
            d
        })
    });
    // Tangent-only padding undershoots a scaled turning branch at EVERY
    // step size (e.g. x=3u needs curvature 18h^2, not a fixed 8h^2).
    // Two bounded numerical endpoint solves propose curvature padding only;
    // fresh original operators still prove the entire continuum or refuse.
    let mut deviation = [0_f64; 4];
    if let Some(d) = slope {
        for direction in [-1., 1.] {
            let mut seed = x;
            seed[free] = (x[free] + direction * h).clamp(0., 1.);
            let delta = seed[free] - x[free];
            if let Some(at) = polish(source, domain, seed, free) {
                for k in 0..4 {
                    deviation[k] = deviation[k].max((at[k] - x[k] - delta * d[k]).abs());
                }
            }
        }
    }
    std::array::from_fn(|k| {
        // Near a flat turning point, a small unknown interval can support a
        // wide free interval. Isotropic boxes unnecessarily shrink BOTH.
        // The numerical tangent chooses a box only; original operators prove it.
        let radius = if k == free {
            h
        } else {
            slope.map_or(2. * h, |d| {
                1.25 * h * d[k].abs() + (1.5 * deviation[k]).max(8. * h * h)
            })
        };
        [
            domain[k][0] + (x[k] - radius).max(0.) * (domain[k][1] - domain[k][0]),
            domain[k][0] + (x[k] + radius).min(1.) * (domain[k][1] - domain[k][0]),
        ]
    })
}
pub(super) fn natural_product(source: &FiberSources) -> [[f64; 2]; 4] {
    let a = surface_domain(source.first());
    let b = surface_domain(source.second());
    [a[0], a[1], b[0], b[1]]
}

pub(super) fn construct(
    source: &FiberSources,
    domain: [[f64; 2]; 4],
    limits: ClosedSSBuildLimits,
    stagger_second: bool,
) -> crate::Result<(Vec<QualifiedFiber>, usize)> {
    crate::check(
        (2..=32).contains(&limits.seed_steps)
            && (1..=4096).contains(&limits.max_seeds)
            && (1..=250000).contains(&limits.proposal_rectangles),
        "Need bounded closed intersection proposals",
    )?;
    let mut charts: Vec<QualifiedFiber> = vec![];
    let mut used = 0;
    let mut seeds = 0;
    let mut tried = Vec::<[f64; 4]>::new();
    let mut stations = (1..limits.seed_steps).collect::<Vec<_>>();
    stations.sort_by_key(|&k| (k.abs_diff(limits.seed_steps / 2), k));
    for station in stations {
        for free in 0..4 {
            let unknown: Vec<_> = (0..4).filter(|&k| k != free).collect();
            for seed in 0..27 {
                if seeds == limits.max_seeds || used == limits.proposal_rectangles {
                    return Ok((charts, used));
                }
                seeds += 1;
                let mut x = [0.5; 4];
                // On matched affine windows both carriers otherwise propose the
                // same physical stations. Interleave their clocks within the
                // original seed, chart and rectangle allowances.
                let phase = if stagger_second && free >= 2 { 0.5 } else { 0. };
                x[free] = (station as f64 + phase) / limits.seed_steps as f64;
                let mut n = seed;
                for &k in &unknown {
                    x[k] = (1 + n % 3) as f64 / 4.;
                    n /= 3;
                }
                let Some(x) = polish(source, domain, x, free) else {
                    continue;
                };
                // Repeated Newton seeds often propose the SAME ill-conditioned
                // root. Deduplicate proposals only; missed roots still make the
                // independent complete census refuse.
                if tried
                    .iter()
                    .any(|p| (0..4).all(|k| (p[k] - x[k]).abs() < 1e-4))
                {
                    continue;
                }
                tried.push(x);
                let Some((_, jacobian)) = system(source, domain, x) else {
                    continue;
                };
                // The polishing coordinate need not be a stable local clock.
                // Rank proposals only; original operators still verify it.
                let minor = |axis| {
                    let cols: Vec<_> = (0..4).filter(|&k| k != axis).collect();
                    det(std::array::from_fn(|i| {
                        std::array::from_fn(|j| jacobian[i][cols[j]])
                    }))
                    .abs()
                };
                let free = (0..4)
                    .max_by(|&a, &b| minor(a).total_cmp(&minor(b)))
                    .unwrap();
                let p: [f64; 4] =
                    std::array::from_fn(|k| domain[k][0] + x[k] * (domain[k][1] - domain[k][0]));
                // A qualified graph already owns all roots in its box. Skip a
                // numerically interior proposal, but never use it as coverage.
                if charts.iter().any(|f| {
                    (0..4).all(|k| {
                        f.domain()[k][0] + 0.1 * (f.domain()[k][1] - f.domain()[k][0]) < p[k]
                            && p[k] < f.domain()[k][1] - 0.1 * (f.domain()[k][1] - f.domain()[k][0])
                    })
                }) {
                    continue;
                }
                for level in 0..5 {
                    let h = 0.125 / (1usize << level) as f64;
                    let proposal = proposal(source, domain, x, free, h);
                    if used == limits.proposal_rectangles {
                        return Ok((charts, used));
                    }
                    let result = source.certify_contracted(
                        proposal,
                        AXES[free],
                        (limits.proposal_rectangles - used).min(100000),
                    )?;
                    used += result.rectangles();
                    if let Some(f) = result.into_fiber() {
                        charts.push(f);
                        if charts.len() == limits.max_charts {
                            return Ok((charts, used));
                        }
                        break;
                    }
                }
            }
        }
    }
    Ok((charts, used))
}

/// Propose one additional chart at a cell the complete verifier could not
/// resolve. The cell is not assumed nonempty; only fresh operators may admit it.
fn repair_one(
    source: &FiberSources,
    domain: [[f64; 2]; 4],
    cell: [[f64; 2]; 4],
    remaining: usize,
    preferred: Option<usize>,
    seed_fraction: f64,
) -> crate::Result<(Option<QualifiedFiber>, usize)> {
    let mut used = 0;
    for axis in preferred.map_or_else(|| vec![0, 1, 2, 3], |axis| vec![axis]) {
        let seed = std::array::from_fn(|k| {
            let fraction = if k == axis { seed_fraction } else { 0.5 };
            let point = cell[k][0] * (1. - fraction) + cell[k][1] * fraction;
            (point - domain[k][0]) / (domain[k][1] - domain[k][0])
        });
        // An unresolved interval can already be narrower than the noise in
        // the Newton step, especially in a rescaled product slab. Its center
        // is also a valid proposal; certification still uses the original
        // equations and may reject it.
        let x = polish(source, domain, seed, axis).unwrap_or(seed);
        let Some((_, jacobian)) = system(source, domain, x) else {
            continue;
        };
        let minor = |axis| {
            let cols: Vec<_> = (0..4).filter(|&k| k != axis).collect();
            det(std::array::from_fn(|i| {
                std::array::from_fn(|j| jacobian[i][cols[j]])
            }))
            .abs()
        };
        let free = (0..4)
            .max_by(|&a, &b| minor(a).total_cmp(&minor(b)))
            .unwrap();
        // A root that reaches a product shore can still be regular. With
        // that coordinate as clock the closed free interval includes the
        // shore; a dependent-coordinate enclosure can straddle the cut.
        let cell_width = cell[axis][1] - cell[axis][0];
        let shore_gap = (cell[axis][0] - domain[axis][0]).min(domain[axis][1] - cell[axis][1]);
        let free = if cell_width > 0. && shore_gap <= 4. * cell_width
            && minor(axis) > 0.
        { axis } else { free };
        // Include one scale derived from the actual unresolved interval when
        // the fixed ladder stops above the width of the repair target.
        let target_width = (cell[free][1] - cell[free][0]) / (domain[free][1] - domain[free][0]);
        // Bridge the scale gap before falling back to a cell-sized chart.
        // Otherwise a feasible intermediate chart may be split into dozens
        // of tiny charts, each requiring another complete census.
        let small = 2. * target_width;
        // After a redundant midpoint chart, aim to own the whole unresolved
        // cell. Widen around the proposed branch to leave room for a strict
        // interval image. Verify the *uncontracted* domain before using it.
        if seed_fraction != 0.5 && small > 0. && used < remaining {
            let mut window = proposal(source, domain, x, free, small.min(0.0625));
            for (range, target) in window.iter_mut().zip(cell) {
                range[0] = range[0].min(target[0]);
                range[1] = range[1].max(target[1]);
            }
            if window.iter().all(|r| r[0] < r[1]) {
                let result = source.certify(window, AXES[free], FiberLimits {
                    max_rectangles: (remaining - used).min(100000),
                    preconditioner: None,
                })?;
                used += result.report().rectangles;
                if let Some(chart) = result.into_fiber() {
                    return Ok((Some(chart), used));
                }
            }
        }
        let extra_scales = (8..16).map(|level| 0.0625 / (1usize << level) as f64)
            .take_while(|&h| small > 0. && h > small);
        for h in (0..8).map(|level| 0.0625 / (1usize << level) as f64)
            .chain(extra_scales)
            .chain(Some(small).filter(|&h| h > 0. && h < 0.0625 / 128.)) {
            if used == remaining {
                return Ok((None, used));
            }
            let proposal = proposal(source, domain, x, free, h);
            let attempt = source.certify_contracted(proposal, AXES[free], (remaining - used).min(100000))?;
            used += attempt.rectangles();
            if let Some(f) = attempt.into_fiber() {
                if (0..4).all(|k| f.domain()[k][0] <= cell[k][1] && cell[k][0] <= f.domain()[k][1]) {
                    return Ok((Some(f), used));
                }
            }
        }
    }
    Ok((None, used))
}

/// Propose overlapping neighbors in one repair round. All proposals share the
/// original remaining ledger; NONE is coverage authority until the fresh census.
pub(super) fn repair(
    source: &FiberSources,
    domain: [[f64; 2]; 4],
    cell: [[f64; 2]; 4],
    remaining: usize,
    max_charts: usize,
) -> crate::Result<(Vec<QualifiedFiber>, usize)> {

    repair_from_station(source, domain, cell, remaining, max_charts, 0.5)
}

pub(super) fn repair_from_station(
    source: &FiberSources,
    domain: [[f64; 2]; 4],
    cell: [[f64; 2]; 4],
    remaining: usize,
    max_charts: usize,
    station: f64,
) -> crate::Result<(Vec<QualifiedFiber>, usize)> {
    let (first, mut used) = repair_one(source, domain, cell, remaining, None, station)?;
    let Some(first) = first else {
        return Ok((vec![], used));
    };
    let axis = first.free_axis().index();
    let chart = first.domain();
    let mut charts = vec![first];
    for fraction in [0.125, 0.875] {
        if used == remaining || charts.len() == max_charts {
            break;
        }
        let mut neighbor = chart;
        let center = chart[axis][0] + fraction * (chart[axis][1] - chart[axis][0]);
        // A singleton proposal coordinate is allowed here; repair_one uses
        // only its center as a Newton seed and proves a fresh positive box.
        neighbor[axis] = [center, center];
        let (extra, work) = repair_one(source, domain, neighbor, remaining - used, Some(axis), 0.5)?;
        used += work;
        if let Some(extra) = extra {
            charts.push(extra);
        }
    }
    Ok((charts, used))
}

/// Discard only a chart whose WHOLE certified parameter root enclosure is
/// already inside another unique-root chart. No spatial distance or sampled
/// branch label participates. The independent full census remains mandatory.
/// Returns the number of surviving charts from the original prefix.
pub(super) fn prune(charts: &mut Vec<QualifiedFiber>, mut original: usize) -> usize {
    for i in (0..charts.len()).rev() {
        let Some(image) = charts[i].report().root_image else {
            continue;
        };
        let mut roots = charts[i].domain();
        let mut at = 0;
        for k in 0..4 {
            if k != charts[i].free_axis().index() {
                roots[k][0] = roots[k][0].max(image[at][0]);
                roots[k][1] = roots[k][1].min(image[at][1]);
                at += 1;
            }
        }
        if roots.iter().any(|d| d[0] > d[1]) {
            continue;
        }
        if (0..charts.len()).any(|j| {
            j != i
                && (0..4).all(|k| {
                    charts[j].domain()[k][0] <= roots[k][0]
                        && roots[k][1] <= charts[j].domain()[k][1]
                })
        }) {
            charts.remove(i);
            if i < original {
                original -= 1;
            }
        }
    }
    original
}

/// Compact overlap using fresh original operators on FOUR closed free slices.
/// Each slice must belong to another surviving chart. Work is charged to the
/// same proposal ledger, including unsuccessful attempts; no allowance reset.
pub(super) fn compact(
    charts: &mut Vec<QualifiedFiber>,
    used: &mut usize,
    max: usize,
) -> crate::Result<()> {
    for i in (0..charts.len()).rev() {
        if *used == max {
            break;
        }
        let f = &charts[i];
        let axis = f.free_axis().index();
        let [a, b] = f.domain()[axis];
        let cuts = [
            a,
            a + (b - a) * 0.25,
            a + (b - a) * 0.5,
            a + (b - a) * 0.75,
            b,
        ];
        if cuts.windows(2).any(|w| w[0] >= w[1]) {
            continue;
        }
        let mut covered = true;
        for cut in cuts.windows(2) {
            if *used == max {
                covered = false;
                break;
            }
            let mut domain = f.domain();
            domain[axis] = [cut[0], cut[1]];
            let result = f
                .source()
                .certify_contracted(domain, f.free_axis(), (max - *used).min(100000))?;
            *used += result.rectangles();
            let Some(part) = result.into_fiber() else {
                covered = false;
                break;
            };
            let Some(image) = part.report().root_image else {
                covered = false;
                break;
            };
            let mut roots = part.domain();
            let mut at = 0;
            for k in 0..4 {
                if k != axis {
                    roots[k][0] = roots[k][0].max(image[at][0]);
                    roots[k][1] = roots[k][1].min(image[at][1]);
                    at += 1;
                }
            }
            if roots.iter().any(|d| d[0] > d[1])
                || !(0..charts.len()).any(|j| {
                    j != i
                        && (0..4).all(|k| {
                            charts[j].domain()[k][0] <= roots[k][0]
                                && roots[k][1] <= charts[j].domain()[k][1]
                        })
                })
            {
                covered = false;
                break;
            }
        }
        if covered {
            charts.remove(i);
        }
    }
    Ok(())
}

#[cfg(test)]
mod repair_window_tests {
    use super::*;

    #[test]
    fn rational_stock_overlap_of_charts_66_and_80_has_no_common_root() {
        let source = crate::intersection::ss_intersection::rational_stock_fixture::sources();
        let proof = fiber_coverage::BilinearExclusion::new(&source).unwrap();
        assert_eq!(proof.boundary_counts(), Some([[0, 0], [1, 1], [0, 0], [0, 0]]));
        use std::cmp::Ordering::{Equal, Greater, Less};
        for (u, side) in [(0.125, Less), (0.375, Greater), (0.625, Less), (0.875, Greater)] {
            assert_eq!(proof.oriented_side(0, [u, 0.5]), Some(side));
        }
        assert_eq!(proof.oriented_side(0, [0.5, 0.]), Some(Equal));
        assert_eq!(proof.oriented_side(0, [1.25, 0.5]), None);
        for (u, count) in [(0.125, 0), (0.375, 1), (0.625, 2), (0.875, 3)] {
            assert_eq!(proof.segment_count(0, [0.,0.5], [u,0.5]), Some(count));
            assert_eq!(proof.segment_count(0, [u,0.5], [0.,0.5]), Some(count));
        }
        assert_eq!(proof.segment_count(0, [0.,0.], [0.5,0.]), None);
        let common = [
            [0.49822201485420503, 0.4990941726500873],
            [0.18582675467921791, 0.18611983452441652],
            [0.37492713076673, 0.37543664668030013],
            [0.39660699556673984, 0.3978615226713284],
        ];
        assert!(proof.excludes_by_gap(common));
        assert!(proof.excludes(common));
    }

    #[test]
    fn chart_owns_the_rational_stock_repair_cell() {
        let source = crate::intersection::ss_intersection::rational_stock_fixture::sources();
        let cell = [
            [0.5078119091984953, 0.5084828190800871],
            [0.18486407865012072, 0.18751457277582492],
            [0.37724899174260285, 0.3783498103865707],
            [0.3937140431948759, 0.39719270053351996],
        ];
        let (chart, _) = repair_one(&source, natural_product(&source), cell, 10000, None, 0.25).unwrap();
        let chart = chart.expect("a regular branch crosses the repair window");
        let proof = fiber_coverage::BilinearExclusion::new(&source).unwrap();
        assert!(proof.roots_inside(cell, chart.domain()), "{:?}", chart.domain());
        assert!(!proof.excludes_by_gap(cell));
        let mut partial = chart.domain();
        partial[0][1] = (cell[0][0] + cell[0][1]) * 0.5;
        assert!(!proof.roots_inside(cell, partial));
        // The coverage domain must contain the full source chart. Include the
        // padding used to certify it, then replay the single closed leaf.
        let domain = std::array::from_fn(|k| [
            cell[k][0].min(chart.domain()[k][0]),
            cell[k][1].max(chart.domain()[k][1]),
        ]);
        let result = cover_mixed_fiber_box(std::slice::from_ref(&chart), domain, CoverageLimits {
            max_cells: 1, max_depth: 0, max_rectangles: 10000,
        }).unwrap();
        let diagnostic = result.report().clone();
        let cover = result.into_coverage().unwrap_or_else(|| panic!("{diagnostic:?}"));
        cover.reverify().unwrap();
        chart.reverify().unwrap();
    }
}
