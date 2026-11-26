//! Uniform roots of source-equivalent deflated equations. Original rank may
//! be two at a multiple/tangent contact; exact zero-set equivalence, not a
//! proxy surface or a sampled derivative, binds this operator to original SS.
use super::*;
use crate::{
    distance_bounds::Interval as I,
    ss_intersection::{FiberAxis, FiberStatus},
};
mod interval;
mod operator;
#[derive(Clone, Copy, Debug)]
pub struct DeflatedSsFiberLimits {
    pub max_interval_operations: usize,
    pub projection: ExactSsAlgebraLimits,
    pub preconditioner: Option<[[f64; 3]; 3]>,
}
impl Default for DeflatedSsFiberLimits {
    fn default() -> Self {
        Self {
            max_interval_operations: 100000,
            projection: Default::default(),
            preconditioner: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct DeflatedSsFiberReport {
    pub status: FiberStatus,
    pub reason: &'static str,
    pub interval_operations: usize,
    pub projection_work: usize,
    pub root_image: Option<[[f64; 2]; 3]>,
    pub contraction_upper: Option<f64>,
    pub preconditioner: Option<[[f64; 3]; 3]>,
    pub scales: Option<[f64; 3]>,
}
#[derive(Clone, Debug)]
pub struct QualifiedDeflatedSsFiber {
    source: QualifiedSsDeflatedSystem,
    domain: [[f64; 2]; 4],
    axis: FiberAxis,
    limits: DeflatedSsFiberLimits,
    report: DeflatedSsFiberReport,
}
pub struct DeflatedSsFiberResult {
    report: DeflatedSsFiberReport,
    fiber: Option<QualifiedDeflatedSsFiber>,
}
impl DeflatedSsFiberResult {
    pub fn report(&self) -> &DeflatedSsFiberReport {
        &self.report
    }
    pub fn into_fiber(self) -> Option<QualifiedDeflatedSsFiber> {
        self.fiber
    }
    pub fn fiber(&self) -> Option<&QualifiedDeflatedSsFiber> {
        self.fiber.as_ref()
    }
}
impl QualifiedDeflatedSsFiber {
    pub(crate) fn certify_restriction(
        &self,
        domain: [[f64; 2]; 4],
        limits: DeflatedSsFiberLimits,
    ) -> Result<DeflatedSsFiberReport> {
        check(
            (0..4).all(|k| self.domain[k][0] <= domain[k][0] && domain[k][1] <= self.domain[k][1]),
            "Deflated query leaves its owned root chart",
        )?;
        operator::certify(self.source.equations(), domain, self.axis, limits)
    }

    pub fn source(&self) -> &QualifiedSsDeflatedSystem {
        &self.source
    }
    pub fn domain(&self) -> [[f64; 2]; 4] {
        self.domain
    }
    pub fn free_axis(&self) -> FiberAxis {
        self.axis
    }
    pub fn report(&self) -> &DeflatedSsFiberReport {
        &self.report
    }
    pub fn reverify(&self) -> Result<()> {
        self.source.reverify()?;
        let fresh =
            operator::certify(self.source.equations(), self.domain, self.axis, self.limits)?;
        check(
            fresh.status == FiberStatus::UniformUniqueRoot && fresh == self.report,
            "Original source-equivalent tangent SS fiber changed",
        )
    }
    pub fn at(
        &self,
        parameter: f64,
        limits: DeflatedSsFiberLimits,
    ) -> Result<DeflatedSsFiberResult> {
        let k = self.axis.index();
        check(
            parameter.is_finite()
                && self.domain[k][0] <= parameter
                && parameter <= self.domain[k][1],
            "Deflated SS specialization leaves its original span clock",
        )?;
        let mut d = self.domain;
        d[k] = [parameter; 2];
        qualify_deflated_ss_fiber(&self.source, d, self.axis, limits)
    }
}
/// Normalized clocks belong to the original four knot spans. A positive result
/// owns one original parameter-root graph, not a full census or a world curve.
pub fn qualify_deflated_ss_fiber(
    source: &QualifiedSsDeflatedSystem,
    domain: [[f64; 2]; 4],
    axis: FiberAxis,
    limits: DeflatedSsFiberLimits,
) -> Result<DeflatedSsFiberResult> {
    let report = operator::certify(source.equations(), domain, axis, limits)?;
    let fiber =
        (report.status == FiberStatus::UniformUniqueRoot).then(|| QualifiedDeflatedSsFiber {
            source: source.clone(),
            domain,
            axis,
            limits,
            report: report.clone(),
        });
    Ok(DeflatedSsFiberResult { report, fiber })
}
/// Prove that every strict-transform root in a closed box lies in a
/// certified arc window. Translate once to keep cancellation near the
/// exceptional divisor out of interval arithmetic.
pub(crate) fn covers_blowup_box(
    chart: &QualifiedSsBlowupChart, domain: [[f64; 2]; 4],
    windows: &[[[f64; 2]; 4]], limits: DeflatedSsFiberLimits,
) -> Result<bool> {
    let mut algebra = Work { used: 0, limits: limits.projection };
    let mut interval_work = IntervalWork { used: 0, max: limits.max_interval_operations };
    let mut map = std::array::from_fn(|_| division::constant(Q::new(1.into(), 2.into())));
    for (k, coordinate) in map.iter_mut().enumerate() {
        let mut power = [0; 4];
        power[k] = 1;
        coordinate.insert(power, Q::one(), &mut algebra)?;
    }
    let equations = chart.equations().iter().map(|p| localization::substitute(p, &map, &mut algebra))
        .collect::<Result<Vec<_>>>()?;
    let mut pending = vec![domain];
    while let Some(cell) = pending.pop() {
        interval_work.charge()?;
        if windows.iter().any(|w| (0..4).all(|k| w[k][0] <= cell[k][0] && cell[k][1] <= w[k][1])) {
            continue;
        }
        let translated = cell.map(|[a,b]| [(a - 0.5).next_down(), (b - 0.5).next_up()]);
        let mut excluded = false;
        for p in &equations {
            let value = interval::evaluate(p, translated, &mut interval_work)?;
            if value.lo > 0. || value.hi < 0. {
                excluded = true;
                break;
            }
        }
        if excluded { continue; }
        // All windows span the radial interval. Bisect the direction axes
        // first, allowing a root to be admitted over the whole radial slab.
        let axis = (0..4).filter(|&k| k != chart.radial_axis()).max_by(|&a,&b|
            (cell[a][1]-cell[a][0]).total_cmp(&(cell[b][1]-cell[b][0]))).unwrap();
        let [lo, hi] = cell[axis];
        let mid = (lo + hi) * 0.5;
        if mid <= lo || mid >= hi { return Ok(false); }
        let mut left = cell;
        left[axis][1] = mid;
        let mut right = cell;
        right[axis][0] = mid;
        pending.extend([left, right]);
    }
    Ok(true)
}

struct IntervalWork {
    used: usize,
    max: usize,
}
impl IntervalWork {
    fn charge(&mut self) -> Result<()> {
        if self.used == self.max {
            return Err(crate::resource(
                "Source-equivalent SS interval work exhausted",
            ));
        }
        self.used += 1;
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct QualifiedPoleSsRootArc {
    source: QualifiedSsPoleSaturation,
    square_basis: Option<Vec<ExactSsPolynomial>>,
    domain: [[f64; 2]; 4],
    axis: FiberAxis,
    limits: DeflatedSsFiberLimits,
    report: DeflatedSsFiberReport,
}
impl QualifiedPoleSsRootArc {
    pub(crate) fn certify_restriction(
        &self,
        domain: [[f64; 2]; 4],
        limits: DeflatedSsFiberLimits,
    ) -> Result<DeflatedSsFiberReport> {
        check(
            (0..4).all(|k| self.domain[k][0] <= domain[k][0] && domain[k][1] <= self.domain[k][1]),
            "Pole query leaves its owned root chart",
        )?;
        operator::certify(self.square_basis.as_deref().unwrap_or(self.source.equations()), domain, self.axis, limits)
    }

    pub fn source(&self) -> &QualifiedSsPoleSaturation {
        &self.source
    }
    pub fn domain(&self) -> [[f64; 2]; 4] {
        self.domain
    }
    pub fn report(&self) -> &DeflatedSsFiberReport {
        &self.report
    }
    pub fn free_axis(&self) -> FiberAxis {
        self.axis
    }
    pub fn pole_world_point(&self) -> &[Q; 3] {
        self.source.pole().point()
    }
    pub fn reverify(&self) -> Result<()> {
        self.source.reverify()?;
        let fresh = qualify_pole_ss_root_arc(&self.source, self.domain, self.limits)?;
        check(
            fresh.report == self.report && fresh.square_basis == self.square_basis,
            "Original pole root arc or endpoint presence changed",
        )
    }
}
/// Uniform original off-pole roots and a genuine original SS endpoint at the
/// collapsed shore. The radial source clock is free; exceptional angular
/// aliases are identified by the proved constant source world-point stratum.
/// No full branch census, speed, orientation or trim topology is inferred.
pub fn qualify_pole_ss_root_arc(
    source: &QualifiedSsPoleSaturation,
    domain: [[f64; 2]; 4],
    limits: DeflatedSsFiberLimits,
) -> Result<QualifiedPoleSsRootArc> {
    let k = 2 * source.pole().support() + source.pole().axis();
    let shore = source.pole().shore();
    check(
        domain[k][0] < domain[k][1] && domain[k][shore] == shore as f64,
        "Pole SS root arc must reach the proved original radial shore",
    )?;
    let axis = [
        FiberAxis::FirstU,
        FiberAxis::FirstV,
        FiberAxis::SecondU,
        FiberAxis::SecondV,
    ][k];
    let mut operator_limits = limits;
    let mut work = Work { used: 0, limits: limits.projection };
    let square_basis = if source.equations().len() > 3 {
        validate_limits(limits.projection)?;
        // Eliminate the other surface coordinates first. A different reduced
        // basis can expose the two graph relations and the angular equation.
        // All saturated generators participate, preserving the entire ideal.
        let other = 2 * (1 - source.pole().support());
        let angular = 2 * source.pole().support() + 1 - source.pole().axis();
        let order = [other, other + 1, angular, k];
        let gb = ExactSsGroebnerLimits::default();
        let (basis, _) = groebner::basis_for(source.equations(), order, gb.max_pairs, gb.max_basis, &mut work)?;
        check(basis.len() == 3, "Pole ideal has no square basis in radial chart order")?;
        operator_limits.projection.max_work -= work.used;
        Some(basis)
    } else { None };
    let mut report = operator::certify(square_basis.as_deref().unwrap_or(source.equations()), domain, axis, operator_limits)?;
    report.projection_work += work.used;
    check(
        report.status == FiberStatus::UniformUniqueRoot,
        "Original saturated pole root arc remains unproved",
    )?;
    Ok(QualifiedPoleSsRootArc {
        source: source.clone(),
        square_basis,
        domain,
        axis,
        limits,
        report,
    })
}
impl QualifiedSsPoleSaturation {
    /// Certify one uniform radial arc for every certified isolated shore point.
    /// The output covers the branch germs reaching this shore; closed components
    /// away from it require a separate span census. Limits apply per proof.
    pub fn discover_shore_arcs(&self, limits: DeflatedSsFiberLimits) -> Result<Vec<QualifiedPoleSsRootArc>> {
        use num_traits::ToPrimitive;
        let points = self.shore_boxes(limits.projection)?;
        let radial = 2 * self.pole().support() + self.pole().axis();
        let mut arcs = Vec::with_capacity(points.len());
        for (index, point) in points.iter().enumerate() {
            let mut width = 0.0625_f64;
            for (j, other) in points.iter().enumerate() {
                if index == j { continue; }
                let distance = (0..4).filter(|&k| k != radial)
                    .map(|k| (&point[k][0] - &other[k][1]).max(&other[k][0] - &point[k][1])).max().unwrap();
                width = width.min(distance.to_f64().unwrap() * 0.25);
            }
            let mut domain = point.each_ref().map(|v| {
                let center = (v[0].to_f64().unwrap() + v[1].to_f64().unwrap()) * 0.5;
                [(center - width).max(0.), (center + width).min(1.)]
            });
            let depth = width * 0.5;
            domain[radial] = if self.pole().shore() == 0 { [0., depth] } else { [1. - depth, 1.] };
            // Exact membership of the proposed shore point binds the unique
            // fiber to this selector, including for non-binary rational roots.
            for (k, [lo, hi]) in domain.iter().enumerate() {
                check(Q::from_float(*lo).unwrap() <= point[k][0] && point[k][1] <= Q::from_float(*hi).unwrap(),
                    "Rounded pole window misses its exact shore selector")?;
            }
            for (j, other) in points.iter().enumerate() {
                if j != index {
                    check((0..4).any(|k| other[k][1] < Q::from_float(domain[k][0]).unwrap()
                        || other[k][0] > Q::from_float(domain[k][1]).unwrap()),
                        "Pole window does not isolate its shore selector")?;
                }
            }
            arcs.push(qualify_pole_ss_root_arc(self, domain, limits)?);
        }
        Ok(arcs)
    }
}

pub(super) fn certify_equations(equations:&[ExactSsPolynomial],d:[[f64;2];4],axis:FiberAxis,limits:DeflatedSsFiberLimits)->Result<DeflatedSsFiberReport> {
    operator::certify(equations,d,axis,limits)
}
