use super::*;

impl FaceReplacement<'_> {
    pub(super) fn neighbors(&mut self) -> Result<ReplaceNeighbors> {
        let source = self.source;
        let face = self.face;
        let adjacency = edge_face_adjacency(source, self.guard)?;
        let mut neighbors = ReplaceNeighbors {
            face_edges: BTreeSet::new(),
            face_vertices: BTreeSet::new(),
            planes: BTreeMap::new(),
            neighbor_of: BTreeMap::new(),
            frames: BTreeMap::new(),
        };
        for &ring in std::iter::once(&source.faces[face].outer).chain(&source.faces[face].holes) {
            for coedge in &source.loops[ring].coedges {
                neighbors.face_edges.insert(coedge.edge);
                neighbors
                    .face_vertices
                    .extend(source.edges[coedge.edge].vertices);
            }
        }
        let face_edges = neighbors.face_edges.clone();
        for e in face_edges {
            self.guard.tick()?;
            let mut other_iter = adjacency[e].iter().copied().filter(|&f| f != face);
            let (Some(n), None) = (other_iter.next(), other_iter.next()) else {
                let count = adjacency[e].iter().filter(|&&f| f != face).count();
                return Err(error(
                    REPLACE_UNSUPPORTED,
                    format!("Edge {e} has {count} neighboring faces; exactly one is supported"),
                ));
            };
            neighbors.neighbor_of.insert(e, n);
            neighbors.plane(source, n)?;
            let Some(frame) = plane_frame(&source.faces[n].surface) else {
                return Err(error(
                    REPLACE_UNSUPPORTED,
                    format!(
                        "Neighbor face {n} is not a bilinear planar patch; pcurve re-map is out of scope"
                    ),
                ));
            };
            neighbors.frames.insert(n, frame);
        }
        Ok(neighbors)
    }

    /// Re-trim vertices: slide line (the two neighbor planes) ∩ target,
    /// nearest branch to the old position.
    pub(super) fn retrim_vertices(
        &mut self,
        neighbors: &mut ReplaceNeighbors,
    ) -> Result<BTreeMap<usize, [f64; 3]>> {
        let source = self.source;
        let face = self.face;
        let incidence = vertex_face_incidence(source);
        let mut substitute: BTreeMap<usize, [f64; 3]> = BTreeMap::new();
        let face_vertices = neighbors.face_vertices.clone();
        for v in face_vertices {
            self.guard.tick()?;
            let mut non_iter = incidence[v].iter().copied().filter(|&f| f != face);
            let (Some(n1), Some(n2), None) = (non_iter.next(), non_iter.next(), non_iter.next())
            else {
                let count = incidence[v].iter().filter(|&&f| f != face).count();
                return Err(error(
                    REPLACE_UNSUPPORTED,
                    format!("Vertex {v} touches {count} other faces; exactly two are supported"),
                ));
            };
            let p1 = neighbors.plane(source, n1)?;
            let p2 = neighbors.plane(source, n2)?;
            let Some((lp, ld)) = intersect_planes(p1, p2, SLIDE_LINE_PARALLEL) else {
                return Err(error(
                    REPLACE_UNSUPPORTED,
                    format!(
                        "Vertex {v}: neighbor planes are parallel; the slide line is undefined"
                    ),
                ));
            };
            let moved = self.slide_onto_target(v, lp, ld)?;
            if moved.iter().any(|c| !c.is_finite()) {
                return Err(error(
                    REPLACE_UNSUPPORTED,
                    format!("Vertex {v} re-trim produced a non-finite point"),
                ));
            }
            substitute.insert(v, moved);
        }
        Ok(substitute)
    }

    fn slide_onto_target(&self, v: usize, lp: [f64; 3], ld: [f64; 3]) -> Result<[f64; 3]> {
        let old = self.source.vertices[v].point;
        match self.geom {
            TargetGeom::Plane(frame) => line_plane(lp, ld, frame.equation(), SLIDE_PLANE_PARALLEL)
                .ok_or_else(|| {
                    error(
                        REPLACE_UNSUPPORTED,
                        format!("Vertex {v}: the slide line is parallel to the target plane"),
                    )
                }),
            TargetGeom::Cylinder(cyl) => {
                let Some((a, b)) = line_cylinder(&cyl.axis, cyl.radius, lp, ld) else {
                    return Err(error(
                        REPLACE_UNSUPPORTED,
                        format!("Vertex {v}: the slide line misses the target cylinder"),
                    ));
                };
                Ok(if dist(a, old) <= dist(b, old) { a } else { b })
            }
        }
    }

    /// Re-author every edge touched by a moved vertex: loop edges become
    /// target ∩ neighbor-plane sections, slide edges become lines between
    /// their (possibly moved) endpoints.
    pub(super) fn reauthor_edges(
        &mut self,
        neighbors: &ReplaceNeighbors,
        substitute: &BTreeMap<usize, [f64; 3]>,
    ) -> Result<(BTreeSet<usize>, BTreeMap<usize, Curve>)> {
        let source = self.source;
        let affected: BTreeSet<usize> = source
            .edges
            .iter()
            .enumerate()
            .filter(|(_, edge)| edge.vertices.iter().any(|v| substitute.contains_key(v)))
            .map(|(e, _)| e)
            .collect();
        let mut new_curves: BTreeMap<usize, Curve> = BTreeMap::new();
        for &e in &affected {
            self.guard.tick()?;
            let edge = &source.edges[e];
            if edge.degenerate {
                return Err(error(
                    REPLACE_UNSUPPORTED,
                    format!("Edge {e} is degenerate; replace-face/1 does not re-trim pole edges"),
                ));
            }
            let at = |i: usize| {
                let v = edge.vertices[i];
                substitute
                    .get(&v)
                    .copied()
                    .unwrap_or(source.vertices[v].point)
            };
            let (a, b) = (at(0), at(1));
            let curve = if neighbors.face_edges.contains(&e) {
                self.loop_edge_curve(neighbors, e, a, b)?
            } else {
                if edge.curve.degree != 1 {
                    return Err(error(
                        REPLACE_UNSUPPORTED,
                        format!(
                            "Edge {e} is a curved slide edge; only straight slide edges are supported"
                        ),
                    ));
                }
                crate::line(a.to_vec(), b.to_vec())
            };
            new_curves.insert(e, curve);
        }
        Ok((affected, new_curves))
    }

    fn loop_edge_curve(
        &self,
        neighbors: &ReplaceNeighbors,
        e: usize,
        a: [f64; 3],
        b: [f64; 3],
    ) -> Result<Curve> {
        let n = *neighbors.neighbor_of.get(&e).ok_or_else(|| {
            error(
                REPLACE_INVALID,
                format!("Edge {e} has no recorded neighbor face"),
            )
        })?;
        match self.geom {
            TargetGeom::Plane(_) => Ok(crate::line(a.to_vec(), b.to_vec())),
            TargetGeom::Cylinder(cyl) => {
                let n_plane = neighbors.cached_plane(n)?;
                let align = dot(cyl.axis.direction, n_plane.normal).abs();
                if align >= 1. - AXIS_ALIGNMENT {
                    self.iso_arc(cyl, e, a, b)
                } else if align <= AXIS_ALIGNMENT {
                    // Plane ∥ axis: exact ruling.
                    Ok(crate::line(a.to_vec(), b.to_vec()))
                } else {
                    Err(error(
                        REPLACE_UNSUPPORTED,
                        format!(
                            "Edge {e}: oblique plane/cylinder section has no exact low-degree UV lift (see intersections::plane_cylinder); refused"
                        ),
                    ))
                }
            }
        }
    }

    /// Plane ⟂ axis: exact iso-v circle arc, trimmed out of the target's own
    /// iso-curve (exact pcurves follow).
    fn iso_arc(&self, cyl: &CylinderTarget, e: usize, a: [f64; 3], b: [f64; 3]) -> Result<Curve> {
        let edge = &self.source.edges[e];
        let v = cyl.v_of(a);
        let master = iso_v_curve(self.target, v)?;
        let ta = project_parameter(&master, a)?;
        let tb = project_parameter(&master, b)?;
        // Branch continuity with the old edge: the arc must contain the
        // projection of the old edge midpoint.
        let domain = edge.curve.domain();
        let mid = edge.curve.evaluate(0.5 * (domain[0] + domain[1]))?.point;
        let tm = project_parameter(&master, [mid[0], mid[1], mid[2]])?;
        let (lo, hi) = (ta.min(tb), ta.max(tb));
        let span = (master.domain()[1] - master.domain()[0]).abs().max(1.);
        if tm < lo - ARC_CONTAINMENT_SLACK * span || tm > hi + ARC_CONTAINMENT_SLACK * span {
            return Err(error(
                REPLACE_OUT_OF_DOMAIN,
                format!(
                    "Edge {e}: the required arc leaves the target patch (seam wrap is out of scope)"
                ),
            ));
        }
        let mut curve = master.trim(lo, hi)?;
        if ta > tb {
            curve = curve.reverse()?;
        }
        Ok(curve)
    }

    /// Pcurves on the target and on the planar neighbors; out-of-domain
    /// projections fail with the edge id before any validation attempt.
    pub(super) fn recompute_pcurves(
        &mut self,
        neighbors: &ReplaceNeighbors,
        affected: &BTreeSet<usize>,
        new_curves: &BTreeMap<usize, Curve>,
        staged: &mut Model,
    ) -> Result<PcurveTally> {
        let source = self.source;
        let mut tally = PcurveTally {
            rounded_uv_poles: None,
            recomputed: 0,
            correspondences: Vec::new(),
            max_residual: 0.,
        };
        let target_sampler = SurfaceRefSampler::new(self.target)?;
        for (f, mface) in source.faces.iter().enumerate() {
            for &ring in std::iter::once(&mface.outer).chain(&mface.holes) {
                for (ci, coedge) in source.loops[ring].coedges.iter().enumerate() {
                    if !affected.contains(&coedge.edge) {
                        continue;
                    }
                    self.guard.tick()?;
                    let e = coedge.edge;
                    let mut curve = new_curves.get(&e).cloned().ok_or_else(|| {
                        error(
                            REPLACE_INVALID,
                            format!("Edge {e} has no re-authored curve"),
                        )
                    })?;
                    if coedge.reversed {
                        curve = curve.reverse()?;
                    }
                    let pcurve = if f == self.face {
                        self.target_pcurve(&curve, e)?
                    } else {
                        let frame = neighbors.frames.get(&f).ok_or_else(|| {
                            error(
                                REPLACE_UNSUPPORTED,
                                format!(
                                    "Face {f} shares a moved edge but has no bilinear UV frame"
                                ),
                            )
                        })?;
                        frame_pcurve(&curve, frame, |uv| {
                            format!(
                                "Edge {e} projection leaves neighbor face {f} patch domain (uv {uv:?})"
                            )
                        })?
                    };
                    let edited = &mut staged.loops[ring].coedges[ci];
                    *edited =
                        brep_topology::Coedge::new(edited.edge, edited.reversed, pcurve.clone());
                    tally.recomputed += 1;
                    if f == self.face {
                        let certificate = self.certify_edge(
                            staged,
                            e,
                            &pcurve,
                            coedge.reversed,
                            curve.domain(),
                            &target_sampler,
                        )?;
                        tally.max_residual = tally.max_residual.max(certificate.max_residual_mm);
                        tally.correspondences.push(certificate);
                    }
                }
            }
        }
        Ok(tally)
    }

    /// Pcurve of a re-authored edge on the target surface.
    fn target_pcurve(&self, curve: &Curve, e: usize) -> Result<Curve> {
        match self.geom {
            TargetGeom::Plane(frame) => frame_pcurve(curve, frame, |uv| {
                format!("Edge {e} projection leaves the target plane patch domain (uv {uv:?})")
            }),
            TargetGeom::Cylinder(cyl) => {
                let domain = curve.domain();
                let (p0, p1) = (
                    curve.evaluate(domain[0])?.point,
                    curve.evaluate(domain[1])?.point,
                );
                let lift = |p: &[f64]| {
                    cyl.uv(self.target, [p[0], p[1], p[2]], self.linear)
                        .map_err(|pr| {
                            error(
                                REPLACE_OUT_OF_DOMAIN,
                                format!(
                                    "Edge {e} projection leaves the target cylinder patch domain: {}",
                                    pr.message
                                ),
                            )
                        })
                };
                let uv0 = lift(&p0)?;
                let uv1 = lift(&p1)?;
                if !cyl.in_domain(uv0, PCURVE_DOMAIN_SLACK)
                    || !cyl.in_domain(uv1, PCURVE_DOMAIN_SLACK)
                {
                    return Err(error(
                        REPLACE_OUT_OF_DOMAIN,
                        format!(
                            "Edge {e} projection leaves the target cylinder patch domain (uv {uv0:?}..{uv1:?})"
                        ),
                    ));
                }
                let clamp = |uv: [f64; 2]| {
                    [
                        uv[0].clamp(cyl.domain_u[0], cyl.domain_u[1]),
                        uv[1].clamp(cyl.domain_v[0], cyl.domain_v[1]),
                    ]
                };
                Ok(uv_line(clamp(uv0), clamp(uv1), domain))
            }
        }
    }

    /// Certify the curve/pcurve correspondence of one replaced-face edge
    /// (exact identity first, bounded agreement otherwise) and measure its
    /// sampled surface residual.
    fn certify_edge(
        &self,
        staged: &Model,
        e: usize,
        pcurve: &Curve,
        reversed: bool,
        domain: [f64; 2],
        target_sampler: &SurfaceRefSampler,
    ) -> Result<EdgeCorrespondenceCertificate> {
        let edge_curve = &staged.edges[e].curve;
        let exact = nurbs_core::curve_surface_agreement::verify_exact(
            edge_curve,
            pcurve,
            self.target,
            reversed,
            EXACT_AGREEMENT_WORK,
        )?;
        let exact_equal = exact
            .as_ref()
            .is_some_and(|d| matches!(d.outcome, cad_predicates::BezierIdentity::Equal));
        let (is_exact, cells) = if exact_equal {
            (true, exact.as_ref().map_or(0, |d| d.work_used as usize))
        } else {
            let agreement = nurbs_core::curve_surface_agreement::verify(
                edge_curve,
                pcurve,
                self.target,
                reversed,
                self.linear,
                AGREEMENT_CELLS,
            )?;
            if agreement.status != nurbs_core::curve_surface_agreement::Status::WithinTolerance {
                return Err(error(
                    REPLACE_UNSUPPORTED,
                    format!(
                        "Edge {e} has no certified curve/pcurve correspondence ({:?}, witness {:?})",
                        agreement.status, agreement.witness
                    ),
                ));
            }
            (false, agreement.cells)
        };
        let pcurve_sampler = CurveSampler::new(pcurve)?;
        let edge_sampler = CurveSampler::new(edge_curve)?;
        let mut edge_residual = 0f64;
        for i in 0..=RESIDUAL_SAMPLES {
            let frac = i as f64 / RESIDUAL_SAMPLES as f64;
            let t = domain[0] + frac * (domain[1] - domain[0]);
            let uv = pcurve_sampler.point2(t)?;
            let sp = target_sampler.point(uv[0], uv[1])?;
            let te =
                domain[0] + (if reversed { 1. - frac } else { frac }) * (domain[1] - domain[0]);
            let q = edge_sampler.point3(te)?;
            edge_residual = edge_residual.max(dist(sp, q));
        }
        Ok(EdgeCorrespondenceCertificate {
            edge: e,
            exact: is_exact,
            agreement_cells: cells,
            max_residual_mm: edge_residual,
        })
    }
}
