//! Full ORIGINAL parameter-product forest. Quotient charts cover roots through
//! exact period membership, including both seam aliases. No fitted geometry,
//! component count, physical embedding or retained-region claim is inferred.
use super::*;
use crate::ss_intersection::{
    CoverageLimits, FiberCoverageReport, FiberCoverageStatus, QualifiedMixedFiberCoverage,
};
use std::sync::Arc;
mod discovery;
#[derive(Clone, Debug, PartialEq)]
pub enum QuotientCoverageKind {
    Chart(usize),
    RootImage {
        chart: usize,
        axis: FiberAxis,
        report: FiberReport,
    },
    Excluded(FiberReport),
    Split {
        axis: usize,
        parameter: f64,
        children: [usize; 2],
    },
}
#[derive(Clone, Debug, PartialEq)]
pub struct QuotientCoverageNode {
    domain: [[f64; 2]; 4],
    kind: Option<QuotientCoverageKind>,
}
impl QuotientCoverageNode {
    pub fn domain(&self) -> [[f64; 2]; 4] {
        self.domain
    }
    pub fn kind(&self) -> Option<&QuotientCoverageKind> {
        self.kind.as_ref()
    }
}
#[derive(Clone, Debug)]
pub struct QualifiedQuotientCoverage {
    fibers: Vec<QualifiedQuotientFiber>,
    domain: [[f64; 2]; 4],
    nodes: Vec<QuotientCoverageNode>,
    limits: CoverageLimits,
    report: FiberCoverageReport,
    nonperiodic: Option<Arc<QualifiedMixedFiberCoverage>>,
}
pub struct QuotientCoverageResult {
    report: FiberCoverageReport,
    coverage: Option<QualifiedQuotientCoverage>,
}
impl QuotientCoverageResult {
    pub fn report(&self) -> &FiberCoverageReport {
        &self.report
    }
    pub fn coverage(&self) -> Option<&QualifiedQuotientCoverage> {
        self.coverage.as_ref()
    }
    pub fn into_coverage(self) -> Option<QualifiedQuotientCoverage> {
        self.coverage
    }
}
impl QualifiedQuotientCoverage {
    /// Retain a complete original-product proof and its independently
    /// certified quotient charts. With no periodic axes the quotient
    /// identifies no parameters, so both proofs describe the same roots.
    pub fn from_nonperiodic_mixed(
        coverage: &QualifiedMixedFiberCoverage,
        fibers: Vec<QualifiedQuotientFiber>,
        limits: CoverageLimits,
    ) -> Result<Self> {
        let domain = coverage.domain();
        validate(&fibers, domain, limits)?;
        let sources = fibers[0].source();
        check(
            [sources.first(), sources.second()].into_iter().all(|s| !s.periodic_u && !s.periodic_v),
            "A periodic quotient requires its own original-product forest",
        )?;
        check(
            fibers.len() == coverage.fibers().len()
                && fibers.iter().zip(coverage.fibers()).all(|(fiber, native)| {
                    fiber.domain() == native.domain()
                        && fiber.free_axis() == native.free_axis()
                        && fiber.source().first() == native.source().first()
                        && fiber.source().second() == native.source().second()
                }),
            "Quotient charts differ from the nonperiodic coverage proof",
        )?;
        let mut report = coverage.report().clone();
        report.reason = "complete-nonperiodic-mixed-root-coverage";
        for fiber in &fibers {
            report.rectangles = report.rectangles.saturating_add(fiber.report().rectangles);
        }
        check(
            report.cells <= limits.max_cells
                && report.rectangles <= limits.max_rectangles
                && coverage.depth_limit() <= limits.max_depth,
            "Nonperiodic quotient coverage exceeds the requested work limits",
        )?;
        Ok(Self {
            fibers,
            domain,
            nodes: vec![],
            limits,
            report,
            nonperiodic: Some(Arc::new(coverage.clone())),
        })
    }
    pub fn fibers(&self) -> &[QualifiedQuotientFiber] {
        &self.fibers
    }
    /// Original quotient forest nodes. A retained nonperiodic mixed proof
    /// can certify complete coverage without materializing this forest.
    pub fn nodes(&self) -> &[QuotientCoverageNode] {
        &self.nodes
    }
    /// Closed original-coordinate enclosures of every root, paired with the
    /// index of the verified owning chart. An enclosure may contain no roots.
    pub fn root_enclosures(&self) -> Result<Vec<(usize, [[f64; 2]; 4])>> {
        if self.nonperiodic.is_some() {
            return Ok(self.fibers.iter().enumerate().map(|(i, fiber)| {
                (i, fiber.domain())
            }).collect());
        }
        let mut enclosures = Vec::new();
        for node in &self.nodes {
            let mut root = node.domain;
            let chart = match &node.kind {
                Some(QuotientCoverageKind::Chart(chart)) => *chart,
                Some(QuotientCoverageKind::RootImage { chart, axis, report }) => {
                    let image = report.root_image.ok_or_else(|| {
                        crate::input("Missing quotient census root enclosure")
                    })?;
                    let free = axis.index();
                    for (bounds, image) in root
                        .iter_mut()
                        .enumerate()
                        .filter_map(|(axis, bounds)| (axis != free).then_some(bounds))
                        .zip(image)
                    {
                        bounds[0] = bounds[0].max(image[0]);
                        bounds[1] = bounds[1].min(image[1]);
                    }
                    *chart
                }
                Some(QuotientCoverageKind::Excluded(_) | QuotientCoverageKind::Split { .. }) => continue,
                None => return Err(crate::input("Incomplete quotient census root enclosure")),
            };
            enclosures.push((chart, root));
        }
        Ok(enclosures)
    }
    /// Chart indices joined by certified shared roots. Separate entries
    /// require an independent separation proof before counting components.
    pub fn joined_chart_groups(&self, subdivisions: usize) -> Result<Vec<Vec<usize>>> {
        check((1..=64).contains(&subdivisions), "Invalid chart overlap sampling count")?;
        let natural = natural(self.fibers[0].source());
        let mut labels: Vec<_> = (0..self.fibers.len()).collect();
        for (i, chart) in self.fibers.iter().enumerate() {
            let axis = chart.free_axis().index();
            let [lo, hi] = chart.domain()[axis];
            let curve = crate::ss_intersection::OriginalSsRootCurve::from_quotient(chart.clone());
            for step in 0..=subdivisions {
                let t = step as f64 / subdivisions as f64;
                let station = ((1. - t) * lo + t * hi).clamp(lo, hi);
                let Ok(point) = curve.enclose([station; 2], Default::default()) else { continue };
                if (0..4).any(|k| point.uv[k][0] < natural[k][0] || point.uv[k][1] > natural[k][1]) {
                    continue;
                }
                for (j, other) in self.fibers.iter().enumerate() {
                    if labels[j] != labels[i] && other.contains_original_box(point.uv)? {
                        let (from, to) = (labels[j], labels[i]);
                        for label in &mut labels { if *label == from { *label = to; } }
                    }
                }
            }
        }
        let mut groups = std::collections::BTreeMap::new();
        for (i, label) in labels.into_iter().enumerate() {
            groups.entry(label).or_insert_with(Vec::new).push(i);
        }
        Ok(groups.into_values().collect())
    }

    /// Isolate all roots on a fixed nonperiodic parameter slice of this
    /// census. Each returned point has a unique-root proof on a disjoint box.
    /// A failed isolation leaves the slice unresolved.
    pub fn isolate_slice(&self, axis: FiberAxis, parameter: f64, limits: FiberLimits)
        -> Result<Option<Vec<QualifiedQuotientFiber>>> {
        let k = axis.index();
        let source = self.fibers[0].source();
        let surface = if k < 2 { source.first() } else { source.second() };
        let periodic = if k % 2 == 0 { surface.periodic_u } else { surface.periodic_v };
        check(!periodic && self.domain[k][0] <= parameter && parameter <= self.domain[k][1],
            "Slice needs a nonperiodic parameter in the certified domain")?;
        check((1..=100000).contains(&limits.max_rectangles), "Invalid slice isolation budget")?;
        let mut groups: Vec<[[f64; 2]; 4]> = Vec::new();
        for (_, mut cell) in self.root_enclosures()? {
            for (interval, scope) in cell.iter_mut().zip(self.domain) {
                interval[0] = interval[0].max(scope[0]);
                interval[1] = interval[1].min(scope[1]);
            }
            if cell.iter().any(|r| r[0] > r[1]) { continue; }
            if cell[k][0] > parameter || cell[k][1] < parameter { continue; }
            cell[k] = [parameter; 2];
            let mut i = 0;
            while i < groups.len() {
                if (0..4).all(|j| cell[j][0] <= groups[i][j][1] && groups[i][j][0] <= cell[j][1]) {
                    let other = groups.swap_remove(i);
                    for j in 0..4 {
                        cell[j] = [cell[j][0].min(other[j][0]), cell[j][1].max(other[j][1])];
                    }
                    i = 0;
                } else { i += 1; }
            }
            groups.push(cell);
        }
        let mut roots = Vec::new();
        let mut remaining = limits.max_rectangles;
        let natural = natural(source);
        for cell in groups {
            // Two disjoint native cells meeting at opposite periodic shores
            // could describe the same physical port. Defer seam ownership.
            for (j, flag) in [source.first().periodic_u, source.first().periodic_v,
                source.second().periodic_u, source.second().periodic_v].into_iter().enumerate() {
                if flag && (cell[j][0] <= natural[j][0] || cell[j][1] >= natural[j][1]) {
                    return Ok(None);
                }
            }
            if remaining == 0 { return Ok(None); }
            let attempt = source.certify_quotient(cell, axis, FiberLimits { max_rectangles: remaining, ..limits })?;
            remaining -= attempt.report().rectangles;
            if attempt.report().status == FiberStatus::Excluded { continue; }
            let Some(root) = attempt.into_fiber() else { return Ok(None); };
            roots.push(root);
        }
        Ok(Some(roots))
    }
    pub fn report(&self) -> &FiberCoverageReport {
        &self.report
    }
    pub fn domain(&self) -> [[f64; 2]; 4] {
        self.domain
    }
    pub fn covers_entire_surfaces(&self) -> bool {
        self.domain == natural(self.fibers[0].source())
    }
    /// Reconstruct the entire deterministic original-root forest, including
    /// failed probes, with the same shared allowance. No stored verdict enters
    /// the reconstruction and no unresolved cell becomes a qualified leaf.
    pub fn reverify(&self) -> Result<()> {
        if let Some(native) = &self.nonperiodic {
            native.reverify()?;
            for fiber in &self.fibers {
                fiber.reverify()?;
            }
            return Ok(());
        }
        let r = cover_quotient_fiber_box(&self.fibers, self.domain, self.limits)?;
        let fresh = r
            .into_coverage()
            .ok_or_else(|| crate::input("Original quotient census is no longer complete"))?;
        check(
            self.nodes == fresh.nodes && self.report == fresh.report,
            "Original quotient root census changed",
        )
    }
}
fn natural(source: &FiberSources) -> [[f64; 2]; 4] {
    [
        axes::natural(source.first(), 0),
        axes::natural(source.first(), 1),
        axes::natural(source.second(), 0),
        axes::natural(source.second(), 1),
    ]
}
fn validate(
    fibers: &[QualifiedQuotientFiber],
    d: [[f64; 2]; 4],
    limits: CoverageLimits,
) -> Result<()> {
    check(
        (1..=256).contains(&fibers.len())
            && (1..=65536).contains(&limits.max_cells)
            && (1..=1000000).contains(&limits.max_rectangles)
            && limits.max_depth <= 64,
        "Need bounded quotient census charts, cells, rectangles and depth",
    )?;
    let source = fibers[0].source();
    let n = natural(source);
    check(
        (0..4).all(|k| {
            d[k].iter().all(|v| v.is_finite())
                && n[k][0] <= d[k][0]
                && d[k][0] < d[k][1]
                && d[k][1] <= n[k][1]
        }),
        "Quotient census must be inside the complete original natural product",
    )?;
    for f in fibers {
        check(
            f.source().first() == source.first() && f.source().second() == source.second(),
            "Quotient census source carriers differ",
        )?;
    }
    Ok(())
}
pub fn cover_quotient_fiber_surfaces(
    fibers: &[QualifiedQuotientFiber],
    limits: CoverageLimits,
) -> Result<QuotientCoverageResult> {
    check(!fibers.is_empty(), "Quotient census has no original charts")?;
    cover_quotient_fiber_box(fibers, natural(fibers[0].source()), limits)
}
pub fn cover_quotient_fiber_box(
    fibers: &[QualifiedQuotientFiber],
    domain: [[f64; 2]; 4],
    limits: CoverageLimits,
) -> Result<QuotientCoverageResult> {
    validate(fibers, domain, limits)?;
    discovery::construct(fibers, domain, limits)
}
