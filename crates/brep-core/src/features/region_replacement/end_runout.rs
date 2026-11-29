//! Full-field admission of finite G2 runout skins, prior to corner/body sewing.
use super::{ContactQualificationLimits, corner_patch_body::Build, refused};
use crate::{FaceUse, Model, Shell, face_curvature};
use nurbs_core::{
    Result,
    surface::{Axis, Surface},
    surface_blend::{self, Options, Trace},
};

/// Necessary path length for a regular cap to rotate between two support normals.
/// Either orientation is allowed. Zero alone does not certify tangency.
pub fn cap_normal_path_lower_mm(
    samples: [(
        &Surface,
        [f64; 2],
        [nurbs_core::curve_differential::Side; 2],
    ); 2],
    curvature_limit_per_mm: f64,
) -> Result<Option<f64>> {
    use nurbs_core::interval_eval::{Interval, box_distance};
    if !curvature_limit_per_mm.is_finite() || curvature_limit_per_mm <= 0. {
        return Err(refused("Cap curvature limit must be finite and positive"));
    }
    let mut normals = [[Interval::point(0.); 3]; 2];
    for (target, (surface, uv, sides)) in normals.iter_mut().zip(samples) {
        let Some(normal) = nurbs_core::surface_shape_operator::at(surface, uv, sides)?.normal
        else {
            return Ok(None);
        };
        for (axis, [lo, hi]) in target.iter_mut().zip(normal) {
            *axis = Interval::new(lo, hi)?;
        }
    }
    let opposite = normals[1].map(|n| Interval {
        lo: -n.hi,
        hi: -n.lo,
    });
    // Along a unit-speed surface path, |dN/ds| is bounded by max |k_i|.
    let chord = box_distance(&normals[0], &normals[1])?
        .0
        .min(box_distance(&normals[0], &opposite)?.0);
    Ok(Some(
        Interval::point(chord)
            .div(Interval::point(curvature_limit_per_mm))?
            .lo
            .max(0.),
    ))
}

pub struct QualifiedEndRunout {
    supports: [Surface; 2],
    traces: [Trace; 2],
    boundaries: [surface_blend::Boundary; 2],
    reverse_u: [bool; 2],
    transition: surface_blend::TraceReport,
    panels: Vec<Model>,
    fields: Vec<face_curvature::Report>,
    interiors: Vec<nurbs_core::surface_linear_monotonicity::Report>,
    work: (usize, u64, usize, usize),
}
impl QualifiedEndRunout {
    /// Cut an existing isoparametric contour of the original support at both
    /// ends of the qualified seam. The middle fragment owns that trace interval.
    pub fn partition_support_contour(
        &self,
        side: usize,
        region: &crate::source_contour_proposal::SourceRegion,
        loop_index: usize,
        edge_index: usize,
        mapping_cells: usize,
    ) -> Result<crate::source_contour_proposal::SourceRegion> {
        use crate::{source_boundary_fragment::Role, source_contact_point};
        use nurbs_core::{curve::Curve, surface_blend::Boundary};
        let support = self
            .supports
            .get(side)
            .ok_or_else(|| refused("Unknown runout support"))?;
        let edge = region
            .loops()
            .get(loop_index)
            .and_then(|wire| wire.get(edge_index))
            .ok_or_else(|| refused("Unknown retained contour edge"))?;
        let trace = self.traces[side];
        let fixed = match self.boundaries[side] {
            Boundary::UStart | Boundary::UEnd => 0,
            Boundary::VStart | Boundary::VEnd => 1,
        };
        let curve = edge.curve();
        if edge.surface() != support || curve.control_points.iter().any(|p| p[fixed] != trace.at) {
            return Err(refused(
                "Retained contour must follow the original runout isoparameter",
            ));
        }
        if !(1..=100000).contains(&mapping_cells)
            || !nurbs_core::curve_axis_driver::certify(curve, 1 - fixed, mapping_cells)?
                .monotonic_proven
        {
            return Err(refused(
                "Runout contour parameter ordering remains unproven",
            ));
        }
        let transverse = if fixed == 0 {
            [
                support.knots_u[support.degree_u],
                support.knots_u[support.control_points.len()],
            ]
        } else {
            [
                support.knots_v[support.degree_v],
                support.knots_v[support.control_points[0].len()],
            ]
        };
        let root_at = |along| -> Result<_> {
            let points = transverse.map(|value| {
                if fixed == 0 {
                    vec![value, along]
                } else {
                    vec![along, value]
                }
            });
            let cut = Curve::from_polyline(points.to_vec())?;
            let proof = source_contact_point::qualify(
                support,
                curve,
                &cut,
                [curve.domain(), cut.domain()],
                mapping_cells,
            )?;
            proof
                .point
                .ok_or_else(|| refused("Runout endpoint intersection remains unproven"))
        };
        let first = root_at(trace.along[0])?;
        let last = root_at(trace.along[1])?;
        region.split_boundary_roots(
            loop_index,
            edge_index,
            &[(&first, Role::Boundary), (&last, Role::Boundary)],
        )
    }
    /// Retain the rectangular part of an original natural support chart
    /// bounded by the two end stations, the support seam and the far isoparameter.
    pub fn retained_support_strip(
        &self,
        side: usize,
        context: &cad_predicates::ToleranceContext,
        tolerance_uv: f64,
        limits: crate::trimmed_face_recipe::Limits,
    ) -> Result<crate::source_contour_proposal::SourceRegion> {
        use surface_blend::Boundary;
        let s = self
            .supports
            .get(side)
            .ok_or_else(|| refused("Unknown runout support"))?;
        let trace = self.traces[side];
        let u = [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]];
        let v = [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]];
        let (u, v) = match self.boundaries[side] {
            Boundary::UStart => ([trace.at, u[1]], trace.along),
            Boundary::UEnd => ([u[0], trace.at], trace.along),
            Boundary::VStart => (trace.along, [trace.at, v[1]]),
            Boundary::VEnd => (trace.along, [v[0], trace.at]),
        };
        let corners = [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]];
        // Adjacent isocurves can round a common rational vertex differently
        // during trimming. Assign one original surface evaluation per vertex;
        // qualify_original_region still checks each entire curve against its lift.
        let vertices = corners
            .iter()
            .map(|&[u, v]| s.evaluate(u, v).map(|p| p.point.to_vec()))
            .collect::<Result<Vec<_>>>()?;
        let mut wire = Vec::new();
        for (i, (axis, at, span)) in [
            (Axis::V, v[0], u),
            (Axis::U, u[1], v),
            (Axis::V, v[1], u),
            (Axis::U, u[0], v),
        ]
        .into_iter()
        .enumerate()
        {
            let curve = s.iso(axis, at)?.trim(span[0], span[1])?;
            let mut curve = if i < 2 { curve } else { curve.reverse()? };
            let last = curve.control_points.len() - 1;
            curve.control_points[0].clone_from(&vertices[i]);
            curve.control_points[last].clone_from(&vertices[(i + 1) % 4]);
            wire.push(crate::trimmed_face_recipe::Boundary {
                curve,
                pcurve: nurbs_core::curve::Curve::from_polyline(vec![
                    corners[i].to_vec(),
                    corners[(i + 1) % 4].to_vec(),
                ])?,
                reversed: false,
            });
        }
        let proof = crate::source_contour_proposal::qualify_original_region(
            context,
            s,
            &[wire],
            tolerance_uv,
            limits,
        )?;
        proof.region.ok_or_else(|| {
            refused(if proof.audit.face.is_some() {
                proof.reason
            } else {
                proof.audit.reason
            })
        })
    }
    fn panel_boundary(
        &self,
        panel: usize,
        side: usize,
    ) -> Result<crate::source_boundary_fragment::Fragment> {
        use crate::source_boundary_fragment::{Endpoint, Fragment};
        let model = &self.panels[panel];
        let face = &model.faces[0];
        let curve = &model.loops[face.outer].coedges[side].pcurve;
        let [start, finish] = curve.domain();
        Fragment::new(
            &face.surface,
            curve,
            Endpoint::Parameter(start),
            Endpoint::Parameter(finish),
        )
    }
    /// Bind the retained middle fragment and the oriented single-panel seam
    /// to one original 3D isocurve. Candidate maps and endpoint parameters are
    /// accepted only after exact composition and root-identity checks.
    pub fn bind_support_seam(
        &self,
        side: usize,
        retained: &crate::source_boundary_fragment::Fragment,
        exact_work: u64,
    ) -> Result<crate::source_shared_edge::SharedEdge> {
        use crate::source_boundary_fragment::{Endpoint, Role};
        use nurbs_core::surface_blend::Boundary;
        let [_] = self.panels.as_slice() else {
            return Err(refused(
                "Split the retained contour at internal panel seams first",
            ));
        };
        let support = self
            .supports
            .get(side)
            .ok_or_else(|| refused("Unknown runout support"))?;
        let (fixed, axis) = match self.boundaries[side] {
            Boundary::UStart | Boundary::UEnd => (0, Axis::U),
            Boundary::VStart | Boundary::VEnd => (1, Axis::V),
        };
        let trace = self.traces[side];
        let curve = retained.curve();
        if retained.surface() != support
            || curve.control_points.iter().any(|p| p[fixed] != trace.at)
        {
            return Err(refused("Contour belongs to a different support trace"));
        }
        let world = support.iso(axis, trace.at)?;
        let [lo, hi] = world.domain();
        let range = |along: f64| [along - lo, hi - lo];
        let along = 1 - fixed;
        let start = curve.control_points[0][along];
        let end = curve
            .control_points
            .last()
            .ok_or_else(|| refused("Empty retained seam"))?[along];
        let panel = self.panel_boundary(0, 2 * side)?;
        let mut panel_range = trace.along.map(range);
        if self.reverse_u[side] ^ (side == 1) {
            panel_range.reverse();
        }
        let mut roots = [None; 2];
        for (i, endpoint) in retained.endpoints().iter().enumerate() {
            // Authored ends of clipped rectangular supports are rechecked by
            // the mapped-edge predicate directly in their original domains.
            if matches!(endpoint, Endpoint::Parameter(_)) {
                continue;
            }
            let Endpoint::Crossing {
                point,
                role: Role::Boundary,
            } = endpoint
            else {
                return Err(refused(
                    "Retained seam endpoints require original boundary roots",
                ));
            };
            let cut = point.contact();
            let a = &cut.control_points[0];
            let b = cut
                .control_points
                .last()
                .ok_or_else(|| refused("Empty runout endpoint contact"))?;
            if start == end || b[fixed] == a[fixed] {
                return Err(refused("Degenerate runout endpoint map"));
            }
            let [t0, t1] = curve.domain();
            let [s0, s1] = cut.domain();
            roots[i] = Some([
                t0 + (t1 - t0) * (a[along] - start) / (end - start),
                s0 + (s1 - s0) * (trace.at - a[fixed]) / (b[fixed] - a[fixed]),
            ]);
        }
        let report = crate::source_mapped_edge::qualify_with_candidates(
            &world,
            [retained, &panel],
            [[range(start), range(end)], panel_range],
            [None; 2],
            [roots, [None; 2]],
            exact_work,
            0,
        )?;
        report.edge.ok_or_else(|| refused(report.reason))
    }
    /// Homogeneous Bezier controls of the actual trimmed end in increasing V.
    /// Keeping weighted coordinates avoids rounding non-dyadic cap positions.
    pub fn exact_end_controls(&self, end: usize) -> Result<Vec<[num_rational::BigRational; 4]>> {
        let (index, boundary) = match end {
            0 => (0, 3),
            1 => (self.panels.len() - 1, 1),
            _ => return Err(refused("Unknown runout end")),
        };
        let patch = &self.transition.construction.patches[index];
        let edge = self.panel_boundary(index, boundary)?;
        let u = edge.curve().control_points[0][0];
        bezier_u_section(patch, u)
    }
    /// Verify a directed rational Bezier edge in the cap chart. The plane is
    /// ax+by+cz+d=0; UV uses the two remaining Cartesian axes in order.
    /// The cap traverses the panel boundary in the opposite direction.
    pub fn verify_planar_end_trace(
        &self,
        end: usize,
        plane: &[num_rational::BigRational; 4],
        omitted_axis: usize,
        cap: &[[num_rational::BigRational; 3]],
    ) -> Result<bool> {
        use num_rational::BigRational as Q;
        use num_traits::Zero;
        if omitted_axis >= 3
            || plane[omitted_axis].is_zero()
            || !(2..=33).contains(&cap.len())
            || cap.iter().any(|p| p[2] <= Q::zero())
        {
            return Err(refused(
                "Require an invertible planar chart and positive Bezier weights",
            ));
        }
        let mut source = self.exact_end_controls(end)?;
        if end == 1 {
            source.reverse();
        }
        if source.iter().any(|point| {
            !plane
                .iter()
                .zip(point)
                .map(|(a, b)| a * b)
                .sum::<Q>()
                .is_zero()
        }) {
            return Ok(false);
        }
        let axes: Vec<_> = (0..3).filter(|&axis| axis != omitted_axis).collect();
        // Each cross-multiplied coordinate has degree at most n+m. Its
        // Bernstein product coefficients must all vanish. The common positive
        // denominator binomial(n+m,k) can be omitted from the zero test.
        let binomials = |n: usize| {
            let mut row = vec![1_i64; n + 1];
            for i in 1..=n {
                row[i] = row[i - 1] * (n + 1 - i) as i64 / i as i64;
            }
            row
        };
        let a = binomials(source.len() - 1);
        let b = binomials(cap.len() - 1);
        for k in 0..source.len() + cap.len() - 1 {
            for (uv, &axis) in axes.iter().enumerate() {
                let mut residual = Q::zero();
                for i in k.saturating_sub(cap.len() - 1)..=k.min(source.len() - 1) {
                    let j = k - i;
                    let cross = &source[i][axis] * &cap[j][2] - &source[i][3] * &cap[j][uv];
                    residual += cross * num_bigint::BigInt::from(a[i] * b[j]);
                }
                if !residual.is_zero() {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }
    /// Verify the selected seam in its directed, endpoint-closed cap wire.
    /// Also require a simple boundary certified by monotonicity and separated control hulls.
    pub fn verify_planar_end_wire(
        &self,
        end: usize,
        plane: &[num_rational::BigRational; 4],
        omitted_axis: usize,
        wire: &[Vec<[num_rational::BigRational; 3]>],
        seam: usize,
    ) -> Result<bool> {
        use num_traits::Zero;
        if wire.is_empty() || wire.len() > 4096 || seam >= wire.len() {
            return Err(refused("Choose an existing edge of a bounded cap wire"));
        }
        for curve in wire {
            if !(2..=33).contains(&curve.len()) || curve.iter().any(|p| p[2] <= Zero::zero()) {
                return Err(refused(
                    "Cap edges require positive rational Bezier weights",
                ));
            }
        }
        for (i, curve) in wire.iter().enumerate() {
            let a = &curve[curve.len() - 1];
            let b = &wire[(i + 1) % wire.len()][0];
            if (0..2).any(|k| &a[k] * &b[2] != &b[k] * &a[2]) {
                return Ok(false);
            }
        }
        if !self.verify_planar_end_trace(end, plane, omitted_axis, &wire[seam])? {
            return Ok(false);
        }
        Ok(cap_wire::simple(wire))
    }
    /// Prove a cap's original contour and the outer panel isocurve share
    /// one oriented edge. Internal panel boundaries cannot serve as ends.
    pub fn bind_end_seam(
        &self,
        end: usize,
        cap: &crate::source_boundary_fragment::Fragment,
        exact_work: u64,
    ) -> Result<crate::source_shared_edge::SharedEdge> {
        let (index, boundary) = match end {
            0 => (0, 3),
            1 => (self.panels.len() - 1, 1),
            _ => return Err(refused("Unknown runout end")),
        };
        let patch = &self.transition.construction.patches[index];
        let panel = self.panel_boundary(index, boundary)?;
        let u = panel.curve().control_points[0][0];
        let world = patch.iso(Axis::U, u)?;
        let panel_reversed = end == 0;
        let cap_reversed = cap.reversed() == panel_reversed;
        let proof = crate::source_shared_edge::qualify(
            &world,
            [&panel, cap],
            [panel_reversed, cap_reversed],
            exact_work,
        )?;
        proof.edge.ok_or_else(|| refused(proof.reason))
    }
    pub fn transition(&self) -> &surface_blend::TraceReport {
        &self.transition
    }
    pub fn panels(&self) -> &[Model] {
        &self.panels
    }
    pub fn fields(&self) -> &[face_curvature::Report] {
        &self.fields
    }
    pub fn interiors(&self) -> &[nurbs_core::surface_linear_monotonicity::Report] {
        &self.interiors
    }
    pub fn work(&self) -> (usize, u64, usize, usize) {
        self.work
    }
}
fn bezier_u_section(patch: &Surface, u: f64) -> Result<Vec<[num_rational::BigRational; 4]>> {
    use num_rational::BigRational as Q;
    let exact = |value| Q::from_float(value).ok_or_else(|| refused("Unrepresentable surface data"));

    let domain = [
        patch.knots_u[patch.degree_u],
        patch.knots_u[patch.control_points.len()],
    ];
    let t = (exact(u)? - exact(domain[0])?) / (exact(domain[1])? - exact(domain[0])?);
    let mut result = Vec::with_capacity(patch.degree_v + 1);
    for j in 0..=patch.degree_v {
        let mut column: Vec<[Q; 4]> = patch
            .control_points
            .iter()
            .zip(&patch.weights)
            .map(|(points, weights)| -> Result<[Q; 4]> {
                let w = exact(weights[j])?;
                let [x, y, z] = [
                    exact(points[j][0])?,
                    exact(points[j][1])?,
                    exact(points[j][2])?,
                ];
                Ok([x * &w, y * &w, z * &w, w])
            })
            .collect::<Result<_>>()?;
        for remaining in (1..column.len()).rev() {
            for i in 0..remaining {
                column[i] = std::array::from_fn(|k| {
                    &column[i][k] + &t * (&column[i + 1][k] - &column[i][k])
                });
            }
        }
        result.push(column.swap_remove(0));
    }
    Ok(result)
}

fn panel(s: &Surface, tolerance: f64) -> Result<Model> {
    let u = [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]];
    trimmed_panel(s, u, tolerance)
}
fn trimmed_panel(s: &Surface, u: [f64; 2], tolerance: f64) -> Result<Model> {
    let v = [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]];
    let along = |v| -> Result<_> {
        let curve = s.iso(Axis::V, v)?;
        if curve.domain() == u {
            Ok(curve)
        } else {
            curve.trim(u[0], u[1])
        }
    };
    let uv = [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]];
    let curves = [
        along(v[0])?,
        s.iso(Axis::U, u[1])?,
        along(v[1])?.reverse()?,
        s.iso(Axis::U, u[0])?.reverse()?,
    ];
    let mut b = Build::empty(tolerance);
    let corners = curves
        .iter()
        .map(|c| {
            c.control_points[0]
                .clone()
                .try_into()
                .map_err(|_| refused("Panel corner is not spatial"))
        })
        .collect::<Result<Vec<_>>>()?;
    let nodes: [_; 4] = std::array::from_fn(|i| b.node(corners[i]));
    let mut segments = Vec::new();
    for (i, c) in curves.into_iter().enumerate() {
        segments.push((
            nodes[i],
            nodes[(i + 1) % 4],
            c,
            nurbs_core::curve::Curve::from_polyline(vec![
                uv[i].to_vec(),
                uv[(i + 1) % 4].to_vec(),
            ])?,
        ));
    }
    let f = b.face(s.clone(), segments)?;
    b.m.shells.push(Shell {
        faces: vec![FaceUse {
            face: f,
            reversed: false,
        }],
        closed: false,
    });
    b.m.rebuild_topology_ids();
    b.m.validate()?;
    Ok(b.m)
}
/// Construct a finite transition between immutable original support traces.
/// All original-support and internal G2 seams, each whole panel's regular
/// injectivity and |principal curvature| <=10/mm must pass before publication.
/// Traces/setbacks are explicit: no silent widening or changed source geometry.
/// Open panels are not retained-face membership, corner caps or a closed solid.
pub fn build_g2_end_runout(
    supports: [&Surface; 2],
    traces: [Trace; 2],
    options: Options,
    projection: [[i8; 3]; 2],
    tolerance_mm: f64,
    tolerance_uv: f64,
    limits: ContactQualificationLimits,
) -> Result<QualifiedEndRunout> {
    if !(8..=100_000).contains(&limits.cells)
        || limits.exact_work > 1_000_000
        || !(1..=1_000_000).contains(&limits.domain_cells)
        || !(1..=1_000_000).contains(&limits.shape_cells)
        || !tolerance_mm.is_finite()
        || tolerance_mm <= 0.
        || !tolerance_uv.is_finite()
        || tolerance_uv <= 0.
    {
        return Err(refused(
            "End runout requires positive tolerances and bounded work",
        ));
    }
    for support in supports {
        support.validate()?;
        if support.control_points[0][0].len() != 3 {
            return Err(refused(
                "End runout requires three-dimensional original supports",
            ));
        }
    }
    // Preserve the original single-span rational basis on aligned unit charts.
    // Extracting a clamped subpatch can round its endpoint control points.
    let along = traces[0].along;
    let parent_trim = options.reverse_u == [false; 2]
        && along == traces[1].along
        && along != [0., 1.]
        && 0. <= along[0]
        && along[0] < along[1]
        && along[1] <= 1.
        && supports
            .iter()
            .any(|s| s.weights.iter().flatten().any(|w| *w != s.weights[0][0]))
        && supports.iter().zip(options.boundaries).all(|(s, b)| {
            use surface_blend::Boundary;
            let (knots, degree, count) = match b {
                Boundary::VStart | Boundary::VEnd => {
                    (&s.knots_u, s.degree_u, s.control_points.len())
                }
                Boundary::UStart | Boundary::UEnd => {
                    (&s.knots_v, s.degree_v, s.control_points[0].len())
                }
            };
            count == degree + 1
                && knots[..count].iter().all(|x| *x == 0.)
                && knots[count..].iter().all(|x| *x == 1.)
        });
    let construction_traces = if parent_trim {
        traces.map(|trace| Trace {
            along: [0., 1.],
            ..trace
        })
    } else {
        traces
    };
    let transition = surface_blend::g2_traces(
        supports,
        construction_traces,
        options,
        [tolerance_mm, 1e-5, 1e-4],
        limits.cells,
        limits.exact_work,
    )?;
    if !transition.complete
        || !transition.within_tolerance
        || transition.construction.patches.is_empty()
    {
        return Err(refused(
            "Original-support or internal runout G2 remains unproven",
        ));
    }
    let mut cells = transition.cells;
    let exact = transition.exact_work;
    let mut domain = 0;
    let mut shape = 0;
    let mut panels = Vec::new();
    let mut fields = Vec::new();
    let mut interiors = Vec::new();
    for s in &transition.construction.patches {
        if cells >= limits.cells {
            return Err(refused("Runout interior work exhausted"));
        }
        let interior =
            nurbs_core::surface_linear_monotonicity::inspect(s, projection, limits.cells - cells)?;
        cells += interior.cells;
        if !interior.certified {
            return Err(refused("Whole runout regular injectivity remains unproven"));
        }
        if cells >= limits.cells || domain >= limits.domain_cells || shape >= limits.shape_cells {
            return Err(refused("Runout field work exhausted"));
        }
        let model = if parent_trim {
            trimmed_panel(s, along, tolerance_mm)?
        } else {
            panel(s, tolerance_mm)?
        };
        let field = face_curvature::inspect(
            &model,
            0,
            10.,
            tolerance_uv,
            face_curvature::Limits {
                cells: (limits.cells - cells).min(50_000),
                domain_cells: limits.domain_cells - domain,
                shape_cells: limits.shape_cells - shape,
            },
            &[],
        )?;
        cells += field.cells;
        domain += field.domain_cells;
        shape += field.shape_cells;
        if field.decision != face_curvature::Decision::Within
            || field
                .absolute_curvature_upper
                .is_none_or(|x| !x.is_finite() || x > 10.)
        {
            return Err(refused("Whole runout curvature <=10/mm remains unproven"));
        }
        panels.push(model);
        fields.push(field);
        interiors.push(interior);
    }
    Ok(QualifiedEndRunout {
        supports: supports.map(Clone::clone),
        traces,
        boundaries: options.boundaries,
        reverse_u: options.reverse_u,
        transition,
        panels,
        fields,
        interiors,
        work: (cells, exact, domain, shape),
    })
}

mod fields;
pub use fields::{RunoutPanelField, RunoutPanelFields, inspect_runout_panels};

mod cap_wire;
pub use cap_wire::RunoutCapFace;

mod capped_shell;
pub use capped_shell::CappedRunoutShell;

mod adjacent_wall;
mod body_model;
mod slice_contacts;
