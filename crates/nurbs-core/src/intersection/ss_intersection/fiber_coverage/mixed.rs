//! Closed original-product coverage by overlapping fibers with different free
//! axes. Parameter-root coverage does not identify physical branches or trims.
use super::*;
mod graph_reduction;
pub(in crate::intersection::ss_intersection) use graph_reduction::{
    AffineGraphExclusion, GraphStripArc, equivalent_multispan_affine_surface, outward_scalar,
};
pub use graph_reduction::{exclude_shared_frame_graph_contact, shared_frame_graph_contact_corners};
#[derive(Clone, Debug, PartialEq)]
pub enum MixedCoverageKind {
    Fiber {
        index: usize,
    },
    /// A fresh original Krawczyk image encloses EVERY root of this closed cell
    /// inside the named chart. This does not assert that the cell is nonempty.
    RootImage {
        index: usize,
        attempt: FiberReport,
    },
    CombinedRootImage { index: usize },
    Excluded(FiberReport),
    AffineGraphExcluded,
    BilinearExcluded,
    BilinearRootImage { index: usize },
    Split {
        axis: usize,
        parameter: f64,
        children: [usize; 2],
        attempt: FiberReport,
    },
}
#[derive(Clone, Debug, PartialEq)]
pub struct MixedCoverageNode {
    domain: Box4,
    probes: Vec<(FiberAxis, FiberReport)>,
    kind: Option<MixedCoverageKind>,
}
impl MixedCoverageNode {
    pub fn probes(&self) -> &[(FiberAxis, FiberReport)] {
        &self.probes
    }
    pub fn domain(&self) -> Box4 {
        self.domain
    }
    pub fn kind(&self) -> Option<&MixedCoverageKind> {
        self.kind.as_ref()
    }
}
pub struct MixedFiberCoverageResult {
    report: FiberCoverageReport,
    coverage: Option<QualifiedMixedFiberCoverage>,
}
impl MixedFiberCoverageResult {
    pub fn report(&self) -> &FiberCoverageReport {
        &self.report
    }
    pub fn coverage(&self) -> Option<&QualifiedMixedFiberCoverage> {
        self.coverage.as_ref()
    }
    pub fn into_coverage(self) -> Option<QualifiedMixedFiberCoverage> {
        self.coverage
    }
}
#[derive(Clone, Debug)]
pub struct QualifiedMixedFiberCoverage {
    reduction: Option<graph_reduction::Proof>,
    fibers: Vec<QualifiedFiber>,
    domain: Box4,
    nodes: Vec<MixedCoverageNode>,
    limits: CoverageLimits,
    report: FiberCoverageReport,
}
impl QualifiedMixedFiberCoverage {
    pub(in crate::intersection::ss_intersection) fn depth_limit(&self) -> usize {
        self.limits.max_depth
    }
    pub fn fibers(&self) -> &[QualifiedFiber] {
        &self.fibers
    }
    pub fn domain(&self) -> Box4 {
        self.domain
    }
    pub fn nodes(&self) -> &[MixedCoverageNode] {
        &self.nodes
    }
    pub fn report(&self) -> &FiberCoverageReport {
        &self.report
    }
    pub fn covers_entire_surfaces(&self) -> bool {
        self.domain == natural(self.fibers[0].source())
    }
    /// Replay every actual source fiber and every closed cell in the stored
    /// product partition. Neither overlapping charts nor shared cell faces
    /// are discarded. No branch-bijection or transition claim is implied.
    pub fn reverify(&self) -> Result<()> {
        let mut work = Work {
            used: 0,
            max: self.limits.max_rectangles,
        };
        self.replay(&mut work)
    }
    // Shared caller work is charged even when independent replay refuses.
    pub(super) fn replay(&self, work: &mut Work) -> Result<()> {
        check(
            work.used <= work.max,
            "Invalid shared original coverage work ledger",
        )?;
        let mut local = Work {
            used: 0,
            max: self.limits.max_rectangles.min(work.max - work.used),
        };
        let result = self.verify_with(&mut local);
        work.used += local.used;
        result
    }
    fn verify_with(&self, work: &mut Work) -> Result<()> {
        self.limits.validate()?;
        validate(&self.fibers, self.domain)?;
        if let Some(p) = &self.reduction {
            return p.verify(self, work);
        }
        check(
            !self.nodes.is_empty()
                && self.nodes.len() <= self.limits.max_cells
                && self.nodes[0].domain == self.domain,
            "Mixed coverage root census changed",
        )?;
        for f in &self.fibers {
            replay_fiber(f, work)?;
        }
        let affine = AffineGraphExclusion::new(self.fibers[0].source()).ok();
        let bilinear = std::cell::OnceCell::new();
        let mut seen = vec![false; self.nodes.len()];
        let mut pending = vec![(0, 0)];
        let mut excluded = 0;
        let mut covered = 0;
        while let Some((id, depth)) = pending.pop() {
            check(
                id < self.nodes.len() && !seen[id] && depth <= self.limits.max_depth,
                "Mixed coverage tree has omitted, cyclic or excessive nodes",
            )?;
            seen[id] = true;
            let node = &self.nodes[id];
            let affine_excluded = !matches!(node.kind, Some(MixedCoverageKind::Fiber { .. }))
                && affine_excludes(affine.as_ref(), node.domain, work)?;
            check(
                affine_excluded == matches!(node.kind, Some(MixedCoverageKind::AffineGraphExcluded)),
                "Mixed affine graph exclusion changed",
            )?;
            check(
                node.probes.len() <= 4,
                "Too many original mixed-axis queries",
            )?;
            let mut axes = [false; 4];
            for (axis, report) in &node.probes {
                check(!axes[axis.index()], "Duplicate mixed-axis original query")?;
                axes[axis.index()] = true;
                let fresh = probe(self.fibers[0].source(), node.domain, *axis, work)?;
                check(
                    fresh.as_ref() == Some(report),
                    "Mixed-axis original source query changed",
                )?;
            }
            let last = node.probes.last();
            match node
                .kind
                .as_ref()
                .ok_or_else(|| crate::input("Unproven mixed coverage leaf"))?
            {
                MixedCoverageKind::Fiber { index } => {
                    check(
                        *index < self.fibers.len()
                            && node.probes.is_empty()
                            && contains(self.fibers[*index].domain(), node.domain),
                        "Mixed coverage cell is outside its actual root fiber",
                    )?;
                    covered += 1;
                }
                MixedCoverageKind::RootImage { index, attempt } => {
                    check(
                        *index < self.fibers.len()
                            && last.is_some_and(|(axis, r)| {
                                r == attempt
                                    && contains_root_image(
                                        node.domain,
                                        r,
                                        axis.index(),
                                        self.fibers[*index].domain(),
                                    )
                            }),
                        "Mixed original root-image containment receipt changed",
                    )?;
                    covered += 1;
                }
                MixedCoverageKind::CombinedRootImage { index } => {
                    let roots = combined_root_image(node.domain, &node.probes);
                    check(
                        *index < self.fibers.len()
                            && roots.is_some_and(|bounds| contains(self.fibers[*index].domain(), bounds)),
                        "Mixed original combined root-image containment changed",
                    )?;
                    covered += 1;
                }
                MixedCoverageKind::Excluded(report) => {
                    check(
                        last.is_some_and(|(_, r)| {
                            r == report && report.status == FiberStatus::Excluded
                        }),
                        "Mixed original exclusion receipt changed",
                    )?;
                    excluded += 1;
                }
                MixedCoverageKind::BilinearExcluded => {
                    check(work.used < work.max, "Bilinear exclusion replay budget exhausted")?;
                    work.used += 1;
                    check(bilinear.get_or_init(|| graph_reduction::BilinearExclusion::new(self.fibers[0].source()))
                        .as_ref().is_some_and(|proof|proof.excludes(node.domain)), "Bilinear exclusion changed")?;
                    excluded += 1;
                }
                MixedCoverageKind::BilinearRootImage { index } => {
                    check(work.used < work.max, "Bilinear exclusion replay budget exhausted")?;
                    work.used += 1;
                    let proof = bilinear.get_or_init(|| graph_reduction::BilinearExclusion::new(self.fibers[0].source()));
                    check(bilinear_chart(proof.as_ref(), node.domain, &self.fibers, work) == Some(*index),
                        "Bilinear chart containment changed")?;
                    covered += 1;
                }
                MixedCoverageKind::AffineGraphExcluded => {
                    check(node.probes.is_empty(), "Unexpected probes on affine graph exclusion")?;
                    excluded += 1;
                }
                MixedCoverageKind::Split {
                    axis,
                    parameter,
                    children,
                    attempt,
                } => {
                    check(
                        last.is_some_and(|(_, r)| r == attempt)
                            && *axis < 4
                            && node.domain[*axis][0] < *parameter
                            && *parameter < node.domain[*axis][1]
                            && children[0] != children[1]
                            && children.iter().all(|&i| i < self.nodes.len()),
                        "Mixed coverage split/original attempt changed",
                    )?;
                    let mut a = node.domain;
                    let mut b = node.domain;
                    a[*axis][1] = *parameter;
                    b[*axis][0] = *parameter;
                    check(
                        self.nodes[children[0]].domain == a && self.nodes[children[1]].domain == b,
                        "Mixed coverage split omits a closed original product face",
                    )?;
                    pending.push((children[1], depth + 1));
                    pending.push((children[0], depth + 1));
                }
            }
        }
        check(
            seen.iter().all(|&s| s)
                && covered > 0
                && self.report.status == FiberCoverageStatus::Complete
                && self.report.reason == "complete-original-mixed-fiber-cover"
                && self.report.cells == self.nodes.len()
                && self.report.excluded_cells == excluded
                && self.report.rectangles == work.used
                && self.report.requested_entire_surfaces == self.covers_entire_surfaces()
                && self.report.unresolved_box.is_none(),
            "Mixed coverage report/census changed",
        )
    }
}
fn probe(
    source: &FiberSources,
    domain: Box4,
    axis: FiberAxis,
    work: &mut Work,
) -> Result<Option<FiberReport>> {
    if work.used == work.max {
        return Ok(None);
    }
    let r = source.certify(
        domain,
        axis,
        FiberLimits {
            max_rectangles: work.max - work.used,
            preconditioner: None,
        },
    )?;
    work.used += r.report().rectangles;
    Ok(Some(r.report().clone()))
}
fn bilinear_chart(
    proof: Option<&graph_reduction::BilinearExclusion>, cell: Box4, fibers: &[QualifiedFiber], work: &mut Work,
) -> Option<usize> {
    let proof = proof?;
    for (index, fiber) in fibers.iter().enumerate() {
        let chart = fiber.domain();
        if !overlaps(cell, chart) { continue; }
        // At most two closed slabs per dimension. Reserve the full cost so
        // proof construction and independent replay charge identically.
        if work.max - work.used < 8 { break; }
        work.used += 8;
        if proof.roots_inside(cell, chart) { return Some(index); }
    }
    None
}
fn contains(outer: Box4, inner: Box4) -> bool {
    (0..4).all(|a| outer[a][0] <= inner[a][0] && inner[a][1] <= outer[a][1])
}
fn overlaps(a: Box4, b: Box4) -> bool {
    (0..4).all(|k| a[k][0] <= b[k][1] && b[k][0] <= a[k][1])
}
fn contains_root_image(cell: Box4, report: &FiberReport, free: usize, chart: Box4) -> bool {
    if report.status == FiberStatus::Excluded {
        return false;
    }
    let Some(image) = report.root_image else {
        return false;
    };
    let mut roots = cell;
    let mut index = 0;
    for k in 0..4 {
        if k != free {
            roots[k] = [
                cell[k][0].max(image[index][0]),
                cell[k][1].min(image[index][1]),
            ];
            index += 1;
        }
    }
    roots
        .iter()
        .all(|d| d.iter().all(|v| v.is_finite()) && d[0] <= d[1])
        && contains(chart, roots)
}
// Each probe bounds every root of the same closed product cell. Its free
// coordinate is unconstrained, but a probe from a different axis may bound it.
fn combined_root_image(cell: Box4, probes: &[(FiberAxis, FiberReport)]) -> Option<Box4> {
    let mut bounds = cell;
    let mut images = 0;
    for (free, report) in probes {
        let Some(image) = report.root_image else { continue };
        if report.status == FiberStatus::Excluded {
            return None;
        }
        let constrained = bounds.iter_mut().enumerate().filter(|(i, _)| *i != free.index());
        for ((_, range), [lo, hi]) in constrained.zip(image) {
            if !lo.is_finite() || !hi.is_finite() || lo > hi {
                return None;
            }
            range[0] = range[0].max(lo);
            range[1] = range[1].min(hi);
            if range[0] > range[1] {
                return None;
            }
        }
        images += 1;
    }
    (images >= 2).then_some(bounds)
}
fn validate(fibers: &[QualifiedFiber], domain: Box4) -> Result<()> {
    check(
        (1..=MAX_MIXED_FIBERS).contains(&fibers.len()),
        "Mixed coverage needs a bounded number of actual fibers",
    )?;
    let first = &fibers[0];
    let all = natural(first.source());
    check(
        (0..4).all(|a| domain[a].iter().all(|v| v.is_finite()) && domain[a][0] < domain[a][1])
            && contains(all, domain),
        "Invalid mixed coverage original product domain",
    )?;
    for f in fibers {
        check(
            f.source().first() == first.source().first()
                && f.source().second() == first.source().second()
                && contains(domain, f.domain()),
            "Mixed fibers must share actual ordered original surfaces and lie in the requested product",
        )?;
    }
    Ok(())
}
fn split_at(cell: Box4, domain: Box4, fibers: &[QualifiedFiber]) -> Option<(usize, f64)> {
    // Align with actual fiber boundaries, but balance the partition instead
    // of peeling boundaries in input order. A dense curved atlas otherwise
    // exhausts depth along a long chain of tiny slabs before it can cover the
    // roots. This chooses proposals only; every closed child still needs its
    // own unchanged original exclusion or full chart-containment proof.
    let mut best: Option<(f64, usize, f64)> = None;
    for f in fibers.iter().filter(|f| overlaps(cell, f.domain())) {
        let tube = f.domain();
        for a in 0..4 {
            for t in tube[a] {
                if cell[a][0] < t && t < cell[a][1] {
                    let score =
                        (t - cell[a][0]).min(cell[a][1] - t) / (domain[a][1] - domain[a][0]);
                    if best.is_none_or(|(old, axis, parameter)| {
                        score > old || (score == old && (a < axis || (a == axis && t < parameter)))
                    }) {
                        best = Some((score, a, t));
                    }
                }
            }
        }
    }
    let widest = (0..4)
        .map(|a| (cell[a][1] - cell[a][0]) / (domain[a][1] - domain[a][0]))
        .fold(0., f64::max);
    // A chart boundary only a few ulps from a cell wall must not win over a
    // balanced split on another coordinate. Closed children are still checked
    // identically; this is only a proposal heuristic, not a coverage shortcut.
    if let Some((score, a, t)) = best {
        if score >= 0.125 * widest {
            return Some((a, t));
        }
    }
    let a = (0..4).max_by(|&a, &b| {
        let width = |k: usize| (cell[k][1] - cell[k][0]) / (domain[k][1] - domain[k][0]);
        width(a).total_cmp(&width(b)).then_with(|| b.cmp(&a))
    })?;
    let t = 0.5 * cell[a][0] + 0.5 * cell[a][1];
    (cell[a][0] < t && t < cell[a][1]).then_some((a, t))
}
fn affine_excludes(
    affine: Option<&AffineGraphExclusion>,
    cell: Box4,
    work: &mut Work,
) -> Result<bool> {
    if let Some(affine) = affine
        && work.used < work.max
    {
        work.used += 1;
        return affine.excludes(cell);
    }
    Ok(false)
}

/// Cover a complete closed original parameter product by freshly verified
/// uniform root fibers and complete original exclusions. Fibers may overlap
/// and use different free axes/intervals. Missing roots, uncovered chart ends,
/// exhausted work and unresolved boundaries never become complete coverage.
/// This is a root-set cover, not transition ownership or a physical trim graph.
pub fn cover_mixed_fiber_box(
    fibers: &[QualifiedFiber],
    domain: Box4,
    limits: CoverageLimits,
) -> Result<MixedFiberCoverageResult> {
    limits.validate()?;
    validate(fibers, domain)?;
    let mut result = MixedFiberCoverageResult {
        coverage: None,
        report: FiberCoverageReport {
            status: FiberCoverageStatus::Unresolved,
            reason: "fiber-replay-unproven",
            cells: 0,
            excluded_cells: 0,
            rectangles: 0,
            requested_entire_surfaces: domain == natural(fibers[0].source()),
            unresolved_box: None,
        },
    };
    let mut work = Work {
        used: 0,
        max: limits.max_rectangles,
    };
    if fibers.iter().any(|f| replay_fiber(f, &mut work).is_err()) {
        result.report.rectangles = work.used;
        return Ok(result);
    }
    let affine = AffineGraphExclusion::new(fibers[0].source()).ok();
    let bilinear = std::cell::OnceCell::new();
    let mut nodes = vec![MixedCoverageNode {
        domain,
        kind: None,
        probes: vec![],
    }];
    let mut pending = vec![(0, 0)];
    let mut excluded = 0;
    let mut covered = 0;
    'cells: while let Some((id, depth)) = pending.pop() {
        let cell = nodes[id].domain;
        if let Some(index) = fibers.iter().position(|f| contains(f.domain(), cell)) {
            nodes[id].kind = Some(MixedCoverageKind::Fiber { index });
            covered += 1;
            continue;
        }
        if affine_excludes(affine.as_ref(), cell, &mut work)? {
            nodes[id].kind = Some(MixedCoverageKind::AffineGraphExcluded);
            excluded += 1;
            continue;
        }
        let mut axes = [false; 4];
        for axis in [
            fibers[0].free_axis(),
            FiberAxis::FirstU,
            FiberAxis::FirstV,
            FiberAxis::SecondU,
            FiberAxis::SecondV,
        ] {
            if axes[axis.index()] {
                continue;
            }
            axes[axis.index()] = true;
            let Some(r) = probe(fibers[0].source(), cell, axis, &mut work)? else {
                result.report.reason = "rectangle-budget";
                result.report.unresolved_box = Some(cell);
                break 'cells;
            };
            nodes[id].probes.push((axis, r.clone()));
            if r.status == FiberStatus::Excluded {
                nodes[id].kind = Some(MixedCoverageKind::Excluded(r));
                excluded += 1;
                continue 'cells;
            }
            if let Some(index) = fibers
                .iter()
                .position(|f| contains_root_image(cell, &r, axis.index(), f.domain()))
            {
                nodes[id].kind = Some(MixedCoverageKind::RootImage { index, attempt: r });
                covered += 1;
                continue 'cells;
            }
        }
        if let Some(bounds) = combined_root_image(cell, &nodes[id].probes) {
            if let Some(index) = fibers.iter().position(|fiber| contains(fiber.domain(), bounds)) {
                nodes[id].kind = Some(MixedCoverageKind::CombinedRootImage { index });
                covered += 1;
                continue;
            }
        }
        let attempt = nodes[id].probes.last().unwrap().1.clone();
        let split = split_at(cell, domain, fibers);
        if depth == limits.max_depth || nodes.len() + 2 > limits.max_cells || split.is_none() {
            if work.used < work.max {
                work.used += 1;
                if bilinear.get_or_init(|| graph_reduction::BilinearExclusion::new(fibers[0].source()))
                    .as_ref().is_some_and(|proof| proof.excludes(cell)) {
                    nodes[id].kind=Some(MixedCoverageKind::BilinearExcluded);
                    excluded+=1;
                    continue;
                }
            }
            if let Some(index) = bilinear_chart(bilinear.get().and_then(Option::as_ref), cell, fibers, &mut work) {
                nodes[id].kind = Some(MixedCoverageKind::BilinearRootImage { index });
                covered += 1;
                continue;
            }
            result.report.reason = if depth == limits.max_depth {
                "depth-limit"
            } else if split.is_none() {
                "subdivision-unrepresentable"
            } else {
                "cell-budget"
            };
            result.report.unresolved_box = Some(cell);
            break;
        }
        let (axis, parameter) = split.unwrap();
        let mut a = cell;
        let mut b = cell;
        a[axis][1] = parameter;
        b[axis][0] = parameter;
        let children = [nodes.len(), nodes.len() + 1];
        nodes.push(MixedCoverageNode {
            domain: a,
            kind: None,
            probes: vec![],
        });
        nodes.push(MixedCoverageNode {
            domain: b,
            kind: None,
            probes: vec![],
        });
        nodes[id].kind = Some(MixedCoverageKind::Split {
            axis,
            parameter,
            children,
            attempt,
        });
        pending.push((children[1], depth + 1));
        pending.push((children[0], depth + 1));
    }
    result.report.cells = nodes.len();
    result.report.excluded_cells = excluded;
    result.report.rectangles = work.used;
    if pending.is_empty() && nodes.iter().all(|n| n.kind.is_some()) && covered > 0 {
        result.report.status = FiberCoverageStatus::Complete;
        result.report.reason = "complete-original-mixed-fiber-cover";
        result.report.unresolved_box = None;
        result.coverage = Some(QualifiedMixedFiberCoverage {
            reduction: None,
            fibers: fibers.to_vec(),
            domain,
            nodes,
            limits,
            report: result.report.clone(),
        });
    }
    Ok(result)
}
pub fn cover_mixed_fiber_surfaces(
    fibers: &[QualifiedFiber],
    limits: CoverageLimits,
) -> Result<MixedFiberCoverageResult> {
    check(!fibers.is_empty(), "Missing mixed root fiber sources")?;
    cover_mixed_fiber_box(fibers, natural(fibers[0].source()), limits)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complementary_images_bound_all_four_parameters() {
        let cell = [[0., 1.]; 4];
        let report = |image| FiberReport {
            status: FiberStatus::Unresolved,
            reason: "test",
            rectangles: 1,
            residual_box: None,
            root_image: Some(image),
            contraction_upper: None,
            operator: None,
            support_regularity_proven: [false; 2],
        };
        let a = (FiberAxis::FirstU, report([[0.2, 0.4], [0., 1.], [0.5, 0.9]]));
        let b = (FiberAxis::SecondV, report([[0.1, 0.3], [0.3, 0.6], [0.4, 0.8]]));
        let chart = [[0.1, 0.3], [0.3, 0.4], [0.4, 0.8], [0.5, 0.9]];
        assert!(!contains_root_image(cell, &a.1, a.0.index(), chart));
        assert!(!contains_root_image(cell, &b.1, b.0.index(), chart));
        assert_eq!(combined_root_image(cell, &[a.clone(), b.clone()]), Some(chart));
        let mut disjoint = b;
        disjoint.1.root_image.as_mut().unwrap()[1] = [0.7, 1.];
        assert!(combined_root_image(cell, &[a, disjoint]).is_none());
    }

    #[test]
    fn closed_partition_and_cached_census_damage_cannot_replay() {
        let a = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0.25, 0., 0.], vec![0.25, 1., 0.]],
                vec![vec![0.5, 0., 0.], vec![0.5, 1., 0.]],
            ],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let b = Surface {
            control_points: vec![
                vec![vec![0., 0.5, -1.], vec![0., 0.5, 1.]],
                vec![vec![1., 0.5, -1.], vec![1., 0.5, 1.]],
            ],
            ..a.clone()
        };
        let sources = FiberSources::new(&a, &b).unwrap();
        let fiber = sources
            .certify(
                [[0., 1.], [0.25, 0.75], [0.125, 0.625], [0.25, 0.75]],
                FiberAxis::FirstU,
                FiberLimits::default(),
            )
            .unwrap()
            .into_fiber()
            .unwrap();
        let padded = fiber
            .domain()
            .map(|[lo, hi]| [lo - 2f64.powi(-40), hi + 2f64.powi(-40)]);
        assert_eq!(
            split_at(padded, [[-1., 2.]; 4], std::slice::from_ref(&fiber)),
            Some((0, 0.5))
        );
        let owner = cover_mixed_fiber_surfaces(&[fiber], CoverageLimits::default())
            .unwrap()
            .into_coverage()
            .unwrap();
        owner.reverify().unwrap();
        // The whole product is wider than the chart, but EVERY original root
        // is enclosed inside it. No sampled point or candidate lift proves this.
        assert_eq!(owner.nodes.len(), 1);
        assert!(!contains(owner.fibers[0].domain(), owner.domain));
        assert!(matches!(
            owner.nodes[0].kind,
            Some(MixedCoverageKind::RootImage { .. })
        ));
        let mut bad = owner.clone();
        bad.nodes[0].probes[0].0 = FiberAxis::FirstV;
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        let duplicate = bad.nodes[0].probes[0].clone();
        bad.nodes[0].probes.push(duplicate);
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        bad.report.rectangles -= 1;
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        bad.report.excluded_cells += 1;
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        bad.nodes.pop();
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        bad.nodes[0].domain[0][0] = 0.125;
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        let n = bad
            .nodes
            .iter_mut()
            .find(|n| matches!(n.kind, Some(MixedCoverageKind::RootImage { .. })))
            .unwrap();
        if let Some(MixedCoverageKind::RootImage { index, .. }) = &mut n.kind {
            *index = 999;
        }
        assert!(bad.reverify().is_err());
        let mut bad = owner.clone();
        if let Some(MixedCoverageKind::RootImage { attempt, .. }) = &mut bad.nodes[0].kind {
            attempt.root_image.as_mut().unwrap()[0] = [0., 0.1];
        }
        assert!(bad.reverify().is_err());
        let mut bad = owner;
        let attempt = match bad.nodes[0].kind.as_ref().unwrap() {
            MixedCoverageKind::RootImage { attempt, .. } => attempt.clone(),
            _ => unreachable!(),
        };
        bad.nodes[0].kind = Some(MixedCoverageKind::Split {
            axis: 0,
            parameter: 0.5,
            children: [0, 0],
            attempt,
        });
        assert!(bad.reverify().is_err());
    }
}

/// Exact same-XY polynomial reduction; None means the family does not apply.
/// The returned root census still needs independent component/embedding proofs.
pub fn cover_graph_fiber_surfaces(
    fibers: &[QualifiedFiber],
    limits: CoverageLimits,
) -> Result<Option<MixedFiberCoverageResult>> {
    graph_reduction::construct(fibers, None, limits)
}

pub(in crate::intersection::ss_intersection) fn cover_graph_fiber_box(
    fibers: &[QualifiedFiber],
    domain: Box4,
    limits: CoverageLimits,
) -> Result<Option<MixedFiberCoverageResult>> {
    graph_reduction::construct(fibers, Some(domain), limits)
}

pub(in crate::intersection::ss_intersection) use graph_reduction::BilinearExclusion;
