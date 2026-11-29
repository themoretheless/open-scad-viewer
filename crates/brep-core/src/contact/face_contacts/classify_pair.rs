use super::*;

struct PairWork {
    faces: [usize; 2],
    boundary: Option<SharedBoundary>,
    boundary_cells: usize,
    source_chart_cells: usize,
    volume_separation: Option<source_volume_contact::Certificate>,
    hull_disjoint: bool,
    hull_cells: usize,
    periodic: bool,
    pair_allowance: usize,
}

impl PairWork {
    fn unresolved(&self) -> bool {
        self.boundary.is_none() && !self.hull_disjoint && self.volume_separation.is_none()
    }
    fn disjoint(&self) -> bool {
        self.hull_disjoint || self.volume_separation.is_some()
    }
    fn spent(&self) -> usize {
        self.boundary_cells + self.source_chart_cells + self.hull_cells
    }
}

impl PairContext<'_> {
    pub(super) fn classify(&self, faces: [usize; 2], out: &mut Report) -> Result<Pair> {
        let [a, b] = faces;
        let sa = self.surface(a)?;
        let sb = self.surface(b)?;
        let mut work = PairWork {
            faces,
            boundary: self.listed_boundary(faces)?,
            boundary_cells: 0,
            source_chart_cells: 0,
            volume_separation: None,
            hull_disjoint: false,
            hull_cells: 0,
            periodic: sa.periodic_u || sa.periodic_v || sb.periodic_u || sb.periodic_v,
            pair_allowance: 0,
        };
        self.budgeted_opposite_sides(&mut work, out);
        work.pair_allowance = self.limits.cells_per_pair.saturating_sub(work.boundary_cells);
        // Quintic polygon corner charts need a source-volume proof: their
        // piecewise profile weights need not have one global chart map.
        // Try the exact four-wall cell before spending the pair budget on
        // a stitched surface. Other chart families keep their ordering.
        let volume_first =
            sa.degree_u == 1 && sa.degree_v == 5 && sb.degree_u == 1 && sb.degree_v == 5;
        if volume_first && !work.periodic && self.chart_open(&work, out) {
            self.source_volume_chart(&mut work, out)?;
        }
        self.control_hull_separation(&mut work, sa, sb, out);
        if work.periodic && self.chart_open(&work, out) {
            work.hull_disjoint = crate::boundary_hull_contact::periodic_cap_disjoint(self.model, faces);
            work.hull_cells = 1;
            work.pair_allowance -= 1;
            out.cells += 1;
        }
        self.chart_partitions(&mut work, out)?;
        self.jordan_partition(&mut work, out)?;
        if !volume_first && !work.periodic && self.chart_open(&work, out) {
            self.source_volume_chart(&mut work, out)?;
        }
        self.closed_graph(&mut work, out);
        self.trimmed_search(work, sa, sb, out)
    }
    fn surface(&self, face: usize) -> Result<&crate::Surface> {
        self.model
            .faces
            .get(face)
            .map(|f| &f.surface)
            .ok_or_else(face_error)
    }
    /// Boundary certificates that need no shared work ledger.
    fn listed_boundary(&self, faces: [usize; 2]) -> Result<Option<SharedBoundary>> {
        let [a, b] = faces;
        let model = self.model;
        let joint = self.joint_exact_domain;
        if let Some(c) = self
            .caps
            .iter()
            .find(|c| [c[0].min(c[1]), c[0].max(c[1])] == [a, b])
        {
            return Ok(Some(SharedBoundary::SweepCap {
                cap: c[0],
                wall: c[1],
                edge: c[2],
            }));
        }
        if let Some(c) = self.hulls.iter().find(|c| c.faces == [a, b]) {
            return Ok(Some(SharedBoundary::ExactHull(c.clone())));
        }
        if let Some(c) = joint
            .then(|| crate::boundary_hull_contact::certify(model, [a, b]))
            .flatten()
        {
            // Only the joint embedding audit authorizes this recomputation.
            // The same individual-pair limit bounds all such attempts,
            // including pairs beyond the old lexicographic prefix.
            return Ok(Some(SharedBoundary::ExactHull(c)));
        }
        if let Some(c) = crate::shared_boundary::certify(model, [a, b]) {
            return Ok(Some(SharedBoundary::PlanarFace(c)));
        }
        if let Some(c) = joint
            .then(|| {
                crate::shared_boundary::bilinear_graph::certify(model, [a, b], BILINEAR_GRAPH_CELLS)
            })
            .flatten()
        {
            return Ok(Some(SharedBoundary::BilinearGraph(c)));
        }
        Ok(crate::shared_boundary::certify_opposite(model, [a, b])?
            .map(SharedBoundary::OppositeSides))
    }
    fn budgeted_opposite_sides(&self, work: &mut PairWork, out: &mut Report) {
        if work.boundary.is_some() || !self.sweep_hulls || !self.joint_exact_domain {
            return;
        }
        let allowance = (self.limits.cells - out.cells)
            .min(self.limits.cells_per_pair.saturating_sub(work.boundary_cells))
            .min(CHART_ATTEMPT_CELLS);
        let (certificate, used) =
            crate::shared_boundary::certify_opposite_with_budget(self.model, work.faces, allowance);
        work.boundary_cells += used;
        out.cells += used;
        if let Some(c) = certificate {
            work.boundary = Some(SharedBoundary::OppositeSides(c));
        }
    }
    /// A source-chart stage may run only while the pair and shared budgets remain open.
    fn chart_open(&self, work: &PairWork, out: &Report) -> bool {
        work.unresolved()
            && self.joint_exact_domain
            && work.source_chart_cells < work.pair_allowance
            && out.cells < self.limits.cells
    }
    fn chart_budget(&self, work: &PairWork, out: &Report, cap: usize) -> usize {
        (self.limits.cells - out.cells)
            .min(work.pair_allowance - work.source_chart_cells)
            .min(cap)
    }
    fn source_volume_chart(&self, work: &mut PairWork, out: &mut Report) -> Result<()> {
        let volume = self.source_volume.ok_or_else(|| {
            Error::new(
                "BREP_CONTACT_SOURCE_VOLUME",
                "Prepare source volumes before joint exact-domain certification",
            )
        })?;
        let separated = volume.certify(work.faces, self.chart_budget(work, out, usize::MAX))?;
        work.source_chart_cells += separated.cells;
        out.cells += separated.cells;
        if let Some(c) = separated.certificate {
            if c.shared_edge.is_some() {
                work.boundary = Some(SharedBoundary::SourceVolumeBoundary(c));
            } else {
                work.volume_separation = Some(c);
            }
        }
        Ok(())
    }
    /// Exact control-hull separation is the fast path only for sweep
    /// certification, including closed no-cap bodies: the plain face-contact
    /// API keeps the frozen trim-search work accounting byte-for-byte.
    fn control_hull_separation(
        &self,
        work: &mut PairWork,
        sa: &crate::Surface,
        sb: &crate::Surface,
        out: &mut Report,
    ) {
        if work.boundary.is_none()
            && work.volume_separation.is_none()
            && !work.periodic
            && (self.sweep_hulls || self.joint_exact_domain)
        {
            let [a, b] = work.faces;
            let allowance = (self.limits.cells - out.cells)
                .min(
                    self.limits
                        .cells_per_pair
                        .saturating_sub(work.boundary_cells + work.source_chart_cells)
                        / 2,
                )
                .min(HULL_SEPARATION_CELLS);
            let cached = if allowance > 0 {
                self.cover.and_then(|c| c.pair_separated(a, b))
            } else {
                None
            };
            (work.hull_disjoint, work.hull_cells) = match cached {
                Some(true) => (true, 1),
                Some(false) => {
                    let (separated, used) =
                        crate::control_hull_separation::inspect(sa, sb, allowance - 1);
                    (separated, used + 1)
                }
                None => crate::control_hull_separation::inspect(sa, sb, allowance),
            };
        }
        out.cells += work.hull_cells;
        work.pair_allowance = work.pair_allowance.saturating_sub(work.hull_cells);
    }
    /// Runs one source-chart attempt and charges its work to the pair and the report.
    fn chart_attempt(
        &self,
        work: &mut PairWork,
        out: &mut Report,
        cap: usize,
        attempt: impl FnOnce(&Model, [usize; 2], usize) -> Result<(usize, Option<SharedBoundary>)>,
    ) -> Result<()> {
        let budget = self.chart_budget(work, out, cap);
        let (cells, boundary) = attempt(self.model, work.faces, budget)?;
        work.source_chart_cells += cells;
        out.cells += cells;
        work.boundary = boundary;
        Ok(())
    }
    fn chart_partitions(&self, work: &mut PairWork, out: &mut Report) -> Result<()> {
        use crate::shared_boundary::opposite_rows;
        let shared_edges = |work: &PairWork| {
            projected_trim_network::multiple_shared_edges(self.model, work.faces)
        };
        if self.chart_open(work, out) && shared_edges(work) {
            self.chart_attempt(work, out, usize::MAX, |model, faces, budget| {
                let attempt = opposite_rows::certify(model, faces, budget);
                Ok((attempt.cells, attempt.certificate.map(SharedBoundary::ExactHull)))
            })?;
        }
        if self.chart_open(work, out) {
            self.chart_attempt(work, out, RESTRICTED_ROWS_CELLS, |model, faces, budget| {
                let attempt = opposite_rows::certify_restricted(model, faces, budget);
                Ok((attempt.cells, attempt.certificate.map(SharedBoundary::ExactHull)))
            })?;
        }
        if self.chart_open(work, out) && shared_edges(work) {
            self.chart_attempt(work, out, CHART_ATTEMPT_CELLS, |model, faces, budget| {
                let attempt = projected_trim_network::certify(model, faces, budget)?;
                Ok((
                    attempt.cells,
                    attempt.certificate.map(SharedBoundary::ProjectedTrimNetwork),
                ))
            })?;
        }
        if self.chart_open(work, out) {
            self.chart_attempt(work, out, CHART_ATTEMPT_CELLS, |model, faces, budget| {
                let attempt = same_support_contact::certify(model, faces, budget)?;
                Ok((
                    attempt.cells,
                    attempt.certificate.map(SharedBoundary::SameSupportPartition),
                ))
            })?;
        }
        if self.chart_open(work, out) {
            self.chart_attempt(work, out, CHART_ATTEMPT_CELLS, |model, faces, budget| {
                let attempt = projected_trim_contact::certify(model, faces, budget)?;
                Ok((
                    attempt.cells,
                    attempt.certificate.map(SharedBoundary::ProjectedTrimPartition),
                ))
            })?;
        }
        if !work.periodic && self.chart_open(work, out) {
            self.chart_attempt(work, out, usize::MAX, |model, faces, budget| {
                let joined = boundary_stitched_contact::certify(model, faces, budget)?;
                Ok((
                    joined.cells,
                    joined.certificate.map(SharedBoundary::JoinedSourceCharts),
                ))
            })?;
        }
        Ok(())
    }
    fn jordan_partition(&self, work: &mut PairWork, out: &mut Report) -> Result<()> {
        if self.chart_open(work, out) {
            self.chart_attempt(work, out, usize::MAX, |model, faces, budget| {
                let (certificate, cells) = crate::shared_boundary::jordan_partition::certify_audited(model, faces, budget);
                Ok((cells, certificate.map(SharedBoundary::ExactHull)))
            })?;
        }
        Ok(())
    }
    fn closed_graph(&self, work: &mut PairWork, out: &mut Report) {
        if !work.unresolved() || !self.joint_exact_domain {
            return;
        }
        let allowance = (self.limits.cells - out.cells)
            .min(self.limits.cells_per_pair.saturating_sub(work.spent()));
        let (certificate, used) =
            crate::shared_boundary::closed_graph::certify(self.model, work.faces, allowance);
        work.boundary_cells += used;
        out.cells += used;
        work.boundary = certificate.map(SharedBoundary::ClosedGraph);
    }
    /// Falls back to the trimmed search and records the pair's final classification.
    fn trimmed_search(
        &self,
        work: PairWork,
        sa: &crate::Surface,
        sb: &crate::Surface,
        out: &mut Report,
    ) -> Result<Pair> {
        let [a, b] = work.faces;
        let limits = self.limits;
        let result = if work.boundary.is_some()
            || work.disjoint()
            || work.periodic
            || out.cells == limits.cells
            || work.spent() == limits.cells_per_pair
        {
            None
        } else {
            let search = if self.sweep_hulls {
                surface_contact_search::search_trimmed_with_control_hulls
            } else {
                surface_contact_search::search_trimmed
            };
            let domain_a = self.domains.get(a).ok_or_else(face_error)?;
            let domain_b = self.domains.get(b).ok_or_else(face_error)?;
            Some(search(
                sa,
                sb,
                [&domain_a.region, &domain_b.region],
                (limits.cells - out.cells).min(limits.cells_per_pair - work.spent()),
                (limits.domain_cells - out.domain_cells).min(limits.domain_cells_per_pair),
            )?)
        };
        let reason = match &result {
            None if work.disjoint() => "pair-disjoint",
            None if work.boundary.is_some() => "shared-boundary",
            None if work.periodic => "periodic-trim-not-supported",
            None => "pair-unresolved",
            Some(r) if r.absence_proven => "pair-disjoint",
            Some(r) if r.contact.is_some() => "interior-contact",
            Some(_) => "pair-unresolved",
        };
        let proven_absent = result.as_ref().is_some_and(|r| r.absence_proven);
        out.all_pairs_classified &= work.boundary.is_some() || work.disjoint() || proven_absent;
        out.all_pairs_disjoint &= work.disjoint() || proven_absent;
        if let Some(r) = &result {
            out.cells += r.cells;
            out.domain_cells += r.domain_cells;
        }
        Ok(Pair {
            faces: work.faces,
            result,
            boundary: work.boundary,
            hull_disjoint: work.hull_disjoint,
            radial_disjoint: false,
            hull_cells: work.hull_cells,
            boundary_cells: work.boundary_cells,
            source_chart_cells: work.source_chart_cells,
            volume_separation: work.volume_separation,
            reason,
        })
    }
}
