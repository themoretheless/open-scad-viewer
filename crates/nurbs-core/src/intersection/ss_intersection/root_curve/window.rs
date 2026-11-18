use super::*;

/// Source-relative uniqueness on a closed original UV4 window. This proves
/// membership of any original SS root in the window, not existence of a root
/// at every point of the window, nor simplicity of a wire.
#[derive(Clone, Debug)]
pub struct QualifiedOriginalSsGraphWindow {
    curve: Arc<OriginalSsRootCurve>,
    original: [[Q; 2]; 4],
    local: [[Q; 2]; 4],
    subarc: Option<(OriginalSsRootCurve, [f64; 2], OriginalSsCurveLimits)>,
}
impl QualifiedOriginalSsGraphWindow {
    pub fn curve(&self) -> &Arc<OriginalSsRootCurve> {
        &self.curve
    }
    pub fn original_window(&self) -> &[[Q; 2]; 4] {
        &self.original
    }
    pub fn local_window(&self) -> &[[Q; 2]; 4] {
        &self.local
    }
    pub fn reverify(&self) -> Result<()> {
        self.curve.reverify()?;
        if let Some((source, parameter, limits)) = &self.subarc {
            source.reverify()?;
            let fresh = self
                .curve
                .qualify_subarc_window(source, *parameter, *limits)?;
            check(
                fresh.original == self.original,
                "Source subarc window changed",
            )?;
        }
        let fresh = self.curve.qualify_graph_window(self.original.clone())?;
        check(fresh.local == self.local, "Original graph window changed")
    }
}
impl OriginalSsRootCurve {
    /// Prove that a complete source subarc lies in this graph. The source
    /// carrier supplies root existence; a box alone makes no such assertion.
    pub fn qualify_subarc_window(
        self: &Arc<Self>,
        source: &OriginalSsRootCurve,
        parameter: [f64; 2],
        limits: OriginalSsCurveLimits,
    ) -> Result<QualifiedOriginalSsGraphWindow> {
        check(
            self.source().first() == source.source().first()
                && self.source().second() == source.source().second(),
            "Graph-window subarc has different ordered original carriers",
        )?;
        let bounds = source.enclose(parameter, limits)?;
        let original = bounds.uv.map(|d| d.map(|x| Q::from_float(x).unwrap()));
        let mut proof = self.qualify_graph_window(original)?;
        proof.subarc = Some((source.clone(), parameter, limits));
        Ok(proof)
    }

    /// Recover the original free coordinate from this chart's exact clock.
    pub fn original_clock_bounds(&self, clock: &[Q; 2]) -> Result<[Q; 2]> {
        let [offset, scale] = &frames::frame(self)?[self.free_axis().index()];
        Ok(clock.each_ref().map(|value| offset + scale * value))
    }

    /// Find the original knot spans and qualify the algebraic graph needed
    /// for a complete third-surface census over this chart.
    pub fn qualify_third_surface_chart(
        self: &Arc<Self>,
        algebra: ExactSsGroebnerLimits,
        fiber: DeflatedSsFiberLimits,
    ) -> Result<Arc<Self>> {
        if self.original_deflated_span_ideal().is_some() {
            return Ok(self.clone());
        }
        let original = self.original_graph_domain()?;
        let surfaces = [self.source().first(), self.source().second()];
        let mut spans = [0; 4];
        for (axis, span) in spans.iter_mut().enumerate() {
            let surface = surfaces[axis / 2];
            let (knots, degree, count) = if axis % 2 == 0 {
                (&surface.knots_u, surface.degree_u, surface.control_points.len())
            } else {
                (&surface.knots_v, surface.degree_v, surface.control_points[0].len())
            };
            *span = (degree..count).find(|&k| {
                knots[k] < knots[k + 1]
                    && Q::from_float(knots[k]).unwrap() <= original[axis][0]
                    && original[axis][1] <= Q::from_float(knots[k + 1]).unwrap()
            }).ok_or_else(|| crate::input("Third-surface chart crosses an original knot"))?;
        }
        let ideal = qualify_original_ss_ideal(self.source(), spans, algebra.algebra)?;
        let basis = qualify_ss_groebner_basis(&ideal, algebra)?;
        let system = qualify_ss_deflated_system(&basis, algebra.algebra)?;
        Ok(self.qualify_deflated_graph_window(&system, fiber)?.curve().clone())
    }

    /// Transfer a bounded native graph to source-equivalent algebraic graph
    /// authority on one original knot span per coordinate. The returned
    /// window covers the complete original UV4 domain of the source chart.
    pub fn qualify_deflated_graph_window(
        &self,
        system: &QualifiedSsDeflatedSystem,
        limits: DeflatedSsFiberLimits,
    ) -> Result<QualifiedOriginalSsGraphWindow> {
        use num_traits::ToPrimitive;

        check(
            matches!(&self.carrier, Carrier::Native(_) | Carrier::Quotient(_))
                && [self.source().first(), self.source().second()]
                    .iter().all(|surface| !surface.periodic_u && !surface.periodic_v),
            "Algebraic graph transfer requires a nonperiodic native chart",
        )?;
        let original = system.original().original();
        check(
            self.source().first() == original.source().first()
                && self.source().second() == original.source().second(),
            "Algebraic graph transfer has different ordered original carriers",
        )?;
        let domain = self.original_graph_domain()?;
        let surfaces = [self.source().first(), self.source().second()];
        let mut local = [[0.; 2]; 4];
        for (axis, interval) in domain.iter().enumerate() {
            let surface = surfaces[axis / 2];
            let knots = if axis % 2 == 0 { &surface.knots_u } else { &surface.knots_v };
            let span = original.spans()[axis];
            let lo = Q::from_float(knots[span]).unwrap();
            let hi = Q::from_float(knots[span + 1]).unwrap();
            check(
                lo <= interval[0] && interval[1] <= hi,
                "Algebraic graph transfer leaves its original knot span",
            )?;
            let width = hi - &lo;
            for (end, value) in interval.iter().enumerate() {
                let bound = (value - &lo) / &width;
                let rounded = bound.to_f64().ok_or_else(|| crate::input("Invalid local graph bound"))?;
                let exact = Q::from_float(rounded).unwrap();
                local[axis][end] = match end {
                    0 if exact > bound => rounded.next_down(),
                    1 if exact < bound => rounded.next_up(),
                    _ => rounded,
                };
            }
        }
        let fiber = qualify_deflated_ss_fiber(system, local, self.free_axis(), limits)?
            .into_fiber()
            .ok_or_else(|| crate::input("Original chart lacks a uniform deflated graph on the span"))?;
        Arc::new(Self::from_deflated(fiber)).qualify_graph_window(domain)
    }

    /// Exact original-coordinate domain of an affine graph chart.
    pub fn original_graph_domain(&self) -> Result<[[Q; 2]; 4]> {
        let frame = frames::frame(self)?;
        let domain = self.coordinate_domain();
        Ok(std::array::from_fn(|axis| {
            domain[axis].map(|bound| {
                &frame[axis][0] + &frame[axis][1] * Q::from_float(bound).unwrap()
            })
        }))
    }

    /// The sealed carrier supplies source-equivalent graph uniqueness. Exact
    /// rational frame containment transfers that authority to original UV4.
    /// No periodic shift or nonlinear blowdown is silently identified here.
    pub fn qualify_graph_window(
        self: &Arc<Self>,
        original: [[Q; 2]; 4],
    ) -> Result<QualifiedOriginalSsGraphWindow> {
        let frame = frames::frame(self)?;
        let domain = self.coordinate_domain();
        let mut local = original.clone();
        for k in 0..4 {
            check(
                original[k][0] <= original[k][1] && frame[k][1] > Q::zero(),
                "Invalid original graph window or affine frame",
            )?;
            for j in 0..2 {
                local[k][j] = (&original[k][j] - &frame[k][0]) / &frame[k][1];
            }
            let lo = Q::from_float(domain[k][0])
                .ok_or_else(|| crate::input("Nonfinite graph domain"))?;
            let hi = Q::from_float(domain[k][1])
                .ok_or_else(|| crate::input("Nonfinite graph domain"))?;
            check(
                lo <= local[k][0] && local[k][1] <= hi,
                "Original window leaves the qualified SS graph",
            )?;
        }
        if let Carrier::Pole(f) = &self.carrier {
            let coordinate = 2 * f.source().pole().support() + f.source().pole().axis();
            let shore = Q::from_integer(f.source().pole().shore().into());
            check(
                local[coordinate][1] < shore || shore < local[coordinate][0],
                "Original graph window touches an excluded pole stratum",
            )?;
        }
        Ok(QualifiedOriginalSsGraphWindow {
            curve: self.clone(),
            original,
            local,
            subarc: None,
        })
    }
}
