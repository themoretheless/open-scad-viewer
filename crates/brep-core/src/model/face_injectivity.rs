//! Sufficient absence-of-self-intersection checks within individual faces.
//! Pairwise contacts between different faces are deliberately not classified.
use crate::Model;
use nurbs_core::{
    Error, Result,
    surface_injectivity::{self, Report as FaceReport},
    surface_quotient_injectivity,
};
#[derive(Clone, Debug)]
pub struct Face {
    pub face: usize,
    pub result: Option<FaceReport>,
    pub linear: Option<nurbs_core::surface_linear_monotonicity::Report>,
    pub quotient: Option<Quotient>,
    /// Actual retained periodic chart with certified seam ownership.
    pub periodic_quotient: bool,
    /// A monotone projection distinguishes rulings away from the owned pole.
    pub monotone_pole: bool,
}
#[derive(Clone, Debug)]
pub struct Quotient {
    pub collapsed_axis: usize,
    pub collapsed_end: usize,
    pub pole_edge: usize,
    pub pole_vertex: usize,
    pub result: surface_quotient_injectivity::Report,
    pub polar: Option<surface_quotient_injectivity::PolarReport>,
}
impl Quotient {
    pub fn proven(&self) -> bool { self.result.proven || self.polar.as_ref().is_some_and(|r|r.proven) }
}
impl Face {
    pub fn absence_proven(&self) -> bool {
        self.result.as_ref().is_some_and(|r| r.proven)
            || self.linear.as_ref().is_some_and(|r| r.certified)
            || self.quotient.as_ref().is_some_and(|q| q.proven())
            || self.monotone_pole
            || self.periodic_quotient
    }
}
#[derive(Clone, Debug)]
pub struct Report {
    pub all_faces_injective: bool,
    pub spans: usize,
    pub linear_cells: usize,
    pub faces: Vec<Face>,
}
pub fn inspect(model: &Model, max_spans: usize) -> Result<Report> {
    inspect_impl(model, max_spans, 0, true, &[], false)
}
/// Independent shared budgets for contraction spans and oblique refinement.
/// A successful alternative proves the same whole-chart injectivity property.
pub fn inspect_with_linear(
    model: &Model,
    max_spans: usize,
    max_linear_cells: usize,
) -> Result<Report> {
    inspect_impl(model, max_spans, max_linear_cells, false, &[], false)
}
pub(crate) fn inspect_active(model: &Model, max_spans: usize) -> Result<Report> {
    inspect_impl(model, max_spans, 0, true, &[], true)
}
fn inspect_impl(
    model: &Model,
    max_spans: usize,
    max_linear_cells: usize,
    legacy: bool,
    proposals: &[Option<[[i8; 3]; 2]>],
    active_intervals: bool,
) -> Result<Report> {
    if active_intervals {
        model.validate_active_edge_geometry()?;
    } else {
        model.validate_boundary_diagnostic_inputs()?;
    }
    if max_spans == 0 || max_spans > 100_000 || max_linear_cells > 100_000 {
        return Err(Error::new(
            "BREP_INJECTIVITY_BUDGET",
            "Face injectivity budget must be in 1..100000",
        ));
    }
    let mut report = Report {
        all_faces_injective: true,
        spans: 0,
        linear_cells: 0,
        faces: Vec::new(),
    };
    for (face, f) in model.faces.iter().enumerate() {
        let result = if report.spans < max_spans {
            Some(if legacy {
                surface_injectivity::certify(&f.surface, max_spans - report.spans)?
            } else {
                surface_injectivity::certify_chart(&f.surface, max_spans - report.spans)?
            })
        } else {
            None
        };
        let linear = if !result.as_ref().is_some_and(|r| r.proven)
            && report.linear_cells < max_linear_cells
        {
            let proof = nurbs_core::surface_linear_monotonicity::inspect_candidate_with_hint(
                &f.surface,
                proposals.get(face).copied().flatten(),
                max_linear_cells - report.linear_cells,
            )?;
            Some(proof)
        } else {
            None
        };
        report.linear_cells += linear.as_ref().map_or(0, |r| r.cells);
        report.spans += result.as_ref().map_or(0, |r| r.spans);
        let quotient = if result
            .as_ref()
            .is_some_and(|r| r.reason == "collapsed-boundary-requires-quotient-proof")
            && max_spans - report.spans >= 256
        {
            if let Some((axis, end, edge, vertex)) = declared_pole_chart(model, face) {
                let canonical = canonical_pole_surface(&f.surface,axis);
                let proof = surface_quotient_injectivity::certify_source_frame(
                    &canonical,
                    end,
                    16,
                    max_spans - report.spans,
                )?;
                report.spans += proof.cells;
                let polar = if !proof.proven && max_spans-report.spans >= 64 {
                    let r=surface_quotient_injectivity::certify_polar_source_frame(
                        &canonical,end,8,max_spans-report.spans)?;
                    report.spans+=r.cells;
                    Some(r)
                } else { None };
                Some(Quotient {
                    collapsed_axis: axis,
                    collapsed_end: end,
                    pole_edge: edge,
                    pole_vertex: vertex,
                    result: proof,
                    polar,
                })
            } else {
                None
            }
        } else {
            None
        };
        let (monotone_pole, cells) = if quotient.as_ref().is_some_and(Quotient::proven) {
            (false, 0)
        } else {
            inspect_monotone_pole(model, face, max_spans - report.spans)
        };
        report.spans += cells;
        // This projection compares control rows. It can also use the linear
        // proof budget when the span audit ended before it reached this face.
        let monotone_pole = if !monotone_pole && cells == 0
            && !result.as_ref().is_some_and(|r| r.proven)
            && !linear.as_ref().is_some_and(|r| r.certified)
            && !quotient.as_ref().is_some_and(Quotient::proven)
        {
            let (proved, used) = inspect_monotone_pole(model, face, max_linear_cells - report.linear_cells);
            report.linear_cells += used;
            proved
        } else {
            monotone_pole
        };
        let face = Face {
            face,
            result,
            linear,
            quotient,
            periodic_quotient: false,
            monotone_pole,
        };
        report.all_faces_injective &= face.absence_proven();
        report.faces.push(face);
    }
    Ok(report)
}

pub fn inspect_with_projections(
    model: &Model,
    max_spans: usize,
    max_linear_cells: usize,
    proposals: &[Option<[[i8; 3]; 2]>],
) -> Result<Report> {
    inspect_impl(model, max_spans, max_linear_cells, false, proposals, false)
}

fn inspect_monotone_pole(model: &Model, face: usize, remaining: usize) -> (bool, usize) {
    let Some((axis, end, _, _)) = declared_pole_chart(model, face) else { return (false, 0); };
    let s = &model.faces[face].surface;
    let total = s.control_points.len() * s.control_points[0].len();
    if remaining < total || s.periodic_u || s.periodic_v { return (false, 0); }
    let s = canonical_pole_surface(s, axis);
    let rows = &s.control_points;
    let single = |knots: &[f64], degree: usize| knots.len() == 2*(degree+1)
        && knots[..=degree].iter().all(|v| *v == knots[0])
        && knots[degree+1..].iter().all(|v| *v == knots[degree+1]);
    if s.degree_v != 1 || !single(&s.knots_u,s.degree_u) || !single(&s.knots_v,1)
        || s.weights.iter().any(|w| w[0] <= 0. || w[0] != w[1]) {
        return (false,total);
    }
    let monotone = (0..3).any(|k| rows.iter().all(|r| r[0][k]==r[1][k])
        && rows.first().unwrap()[0][k] != rows.last().unwrap()[0][k]
        && (rows.windows(2).all(|r| r[0][0][k]<=r[1][0][k])
            || rows.windows(2).all(|r| r[0][0][k]>=r[1][0][k])));
    let opposite = &rows[if end==0 {rows.len()-1} else {0}];
    // The rational Bernstein weights are positive. With a common row gauge
    // a one-sided difference stays strict inside and at the opposite end.
    let regular = (0..3).any(|k| opposite[0][k]!=opposite[1][k]
        && (rows.iter().all(|r| r[0][k]<=r[1][k]) || rows.iter().all(|r| r[0][k]>=r[1][k])));
    (monotone && regular,total)
}

pub(crate) fn declared_pole(model:&Model,face:usize)->Option<(usize,usize,usize)> {
    let (axis,end,edge,vertex)=declared_pole_chart(model,face)?;
    (axis==0).then_some((end,edge,vertex))
}
/// Exact parameter exchange, not a fitted/rounded proxy surface.
pub(crate) fn canonical_pole_surface(s:&nurbs_core::surface::Surface,axis:usize)->nurbs_core::surface::Surface {
    if axis==0 {return s.clone();}
    nurbs_core::surface::Surface {degree_u:s.degree_v,degree_v:s.degree_u,knots_u:s.knots_v.clone(),knots_v:s.knots_u.clone(),
        control_points:(0..s.control_points[0].len()).map(|v|s.control_points.iter().map(|r|r[v].clone()).collect()).collect(),
        weights:(0..s.weights[0].len()).map(|v|s.weights.iter().map(|r|r[v]).collect()).collect(),periodic_u:s.periodic_v,periodic_v:s.periodic_u}
}
pub(crate) fn declared_pole_chart(model:&Model,face:usize)->Option<(usize,usize,usize,usize)> {
    let f = &model.faces[face];
    let s = &f.surface;
    let u = [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]];
    let v = [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]];
    for loop_index in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
        for ce in &model.loops[loop_index].coedges {
            let edge = &model.edges[ce.edge];
            if !edge.degenerate || edge.vertices[0] != edge.vertices[1] {
                continue;
            }
            let pole = model.vertices[edge.vertices[0]].point;
            if !edge
                .curve
                .control_points
                .iter()
                .all(|p| p.as_slice() == pole.as_slice())
                || crate::validate_pole_boundary(s, &ce.pcurve, pole).is_err()
            {
                continue;
            }
            let a = &ce.pcurve.control_points[0];
            let b = &ce.pcurve.control_points[1];
            if a[0] == b[0] && ((a[1] == v[0] && b[1] == v[1]) || (a[1] == v[1] && b[1] == v[0])) {
                if let Some(end) = u.iter().position(|value| *value == a[0]) {
                    return Some((0,end, ce.edge, edge.vertices[0]));
                }
            }
            if a[1]==b[1] && ((a[0]==u[0] && b[0]==u[1]) || (a[0]==u[1] && b[0]==u[0])) {
                if let Some(end)=v.iter().position(|value|*value==a[1]) {return Some((1,end,ce.edge,edge.vertices[0]));}
            }
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unequal_annular_radii_cover_regular_middle_and_owned_pole_quotients() {
        for radii in [[0.5,1.25],[1.25,0.5]] {
            let model=crate::circular_blend::partial_annular_variable_arc(20.,5.,6.,radii,[0.3,0.7,0.4],1e-7).unwrap();
            let before=value_codec::to_string(&model).unwrap();
            let r=inspect(&model,10000).unwrap();
            assert!(r.all_faces_injective);
            assert_eq!(r.faces.len(),31);
            assert!(r.faces.iter().all(Face::absence_proven));
            for face in [0,10] {assert!(r.faces[face].quotient.as_ref().unwrap().result.proven);}
            let middle=r.faces[5].result.as_ref().unwrap();
            assert_eq!(middle.reason,"global-polar-p-matrix");
            assert!(middle.polar_p_matrix.as_ref().unwrap().determinant_lower>0.);
            let short=inspect(&model,1).unwrap();assert!(!short.all_faces_injective);
            assert!(short.faces.iter().any(|f|!f.absence_proven()));
            assert_eq!(value_codec::to_string(&model).unwrap(),before);
        }
    }
    #[test]
    #[cfg(feature = "codec")]
    #[ignore = "requires an explicitly supplied retained-model diagnostic fixture"]
    fn diagnose_retained_model_shared_injectivity_work() {
        let path = std::env::var("OSV_INJECTIVITY_MODEL").expect("OSV_INJECTIVITY_MODEL");
        let model: Model = value_codec::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let report = inspect_with_linear(&model, 100000, 100000).unwrap();
        for face in &report.faces {
            if let Some(linear) = &face.linear {
                if linear.cells > 100 || !linear.certified {
                    eprintln!(
                        "face={} contraction={:?} linear={linear:?}",
                        face.face, face.result
                    );
                }
            }
        }
        eprintln!(
            "all={} spans={} linear_cells={}",
            report.all_faces_injective, report.spans, report.linear_cells
        );
        assert!(report.all_faces_injective);
    }
    #[test]
    fn retained_hollow_walls_use_shared_oblique_budget_without_overwriting_contraction() {
        let section = |z| {
            vec![
                vec![nurbs_core::primitives::circle([0., 0., z], [0., 0., 1.], 0.5).unwrap()],
                vec![
                    nurbs_core::primitives::circle([0., 0., z], [0., 0., 1.], 0.2)
                        .unwrap()
                        .reverse()
                        .unwrap(),
                ],
            ]
        };
        let model =
            crate::rational_section_loft(&[section(0.), section(5.), section(10.)]).unwrap();
        let before = model.clone();
        let original = inspect_with_linear(&model, 1000, 0).unwrap();
        assert!(!original.all_faces_injective);
        let proven = inspect_with_linear(&model, 1000, 10000).unwrap();
        assert!(proven.all_faces_injective, "{proven:?}");
        assert!(proven.linear_cells > 0 && proven.linear_cells <= 10000);
        assert_eq!(proven.faces.len(), model.faces.len());
        for (a, b) in original.faces.iter().zip(&proven.faces) {
            assert_eq!(format!("{:?}", a.result), format!("{:?}", b.result));
        }
        let partial = inspect_with_linear(&model, 1000, 1).unwrap();
        assert!(!partial.all_faces_injective);
        assert!(partial.linear_cells <= 1);
        assert_eq!(partial.faces.len(), model.faces.len());
        assert!(
            partial
                .faces
                .iter()
                .any(|f| f.linear.is_none() && !f.result.as_ref().is_some_and(|r| r.proven))
        );
        assert!(inspect_with_linear(&model, 1000, 100001).is_err());
        assert_eq!(model, before);
    }
    #[test]
    fn actual_spatial_miter_walls_have_bounded_injectivity_proofs() {
        let profiles = vec![
            nurbs_core::primitives::circle([0.; 3], [0., 0., 1.], 0.5).unwrap(),
            nurbs_core::primitives::circle([0.; 3], [0., 0., 1.], 0.2)
                .unwrap()
                .reverse()
                .unwrap(),
        ];
        let points = [[0., 0., 0.], [0., 0., 10.], [10., 0., 10.], [10., 10., 15.]];
        let mut sections =
            nurbs_core::paths::miter_sections(&profiles, &points, [1., 0., 0.], 2.).unwrap();
        let last = sections.len() - 1;
        let correction = nurbs_core::section_projection::project(
            &sections[last],
            1,
            [0., -0.5],
            17.5,
            2_f64.powi(-40),
            1e-9,
            1000000,
        )
        .unwrap();
        sections[last] = correction.curves.unwrap();
        let sections = sections
            .into_iter()
            .map(|row| row.into_iter().map(|c| vec![c]).collect())
            .collect::<Vec<_>>();
        let model = crate::rational_section_loft(&sections).unwrap();
        let limited = inspect_with_linear(&model, 1000, 1).unwrap();
        assert!(!limited.all_faces_injective);
        assert!(limited.linear_cells <= 1);
        let report = inspect_with_linear(&model, 1000, 20000).unwrap();
        println!("spatial injectivity shared cells: {}", report.linear_cells);
        assert!(report.all_faces_injective, "{report:?}");
        assert!(report.linear_cells <= 20000);
    }
    #[test]
    fn cube_faces_pass_and_budget_keeps_unvisited_faces_explicit() {
        let model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let r = inspect(&model, 6).unwrap();
        assert!(r.all_faces_injective);
        assert_eq!(r.spans, 6);
        assert_eq!(r.faces.len(), 6);
        let r = inspect(&model, 1).unwrap();
        assert!(!r.all_faces_injective);
        assert_eq!(r.faces.len(), 6);
        assert_eq!(r.faces.iter().filter(|f| f.result.is_none()).count(), 5);
    }
    #[test]
    fn collapsing_one_face_does_not_hide_behind_topological_validity() {
        let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        for row in &mut model.faces[0].surface.control_points {
            for p in row {
                *p = vec![0.; 3];
            }
        }
        let r = inspect(&model, 6).unwrap();
        assert!(!r.all_faces_injective);
        assert!(!r.faces[0].result.as_ref().unwrap().proven);
        assert!(
            r.faces[1..]
                .iter()
                .all(|f| f.result.as_ref().unwrap().proven)
        );
    }

    #[test]
    fn regular_and_quotient_proofs_survive_rigid_placement() {
        let base =
            crate::circular_blend::partial_annular_quarter(20., 5., 6., 1.25, 1., 1e-7).unwrap();
        let (sa, ca) = 0.37_f64.sin_cos();
        let (sb, cb) = (-0.61_f64).sin_cos();
        let placed = crate::transform::affine(
            &base,
            [
                [ca * cb, -sa, ca * sb, 17.],
                [sa * cb, ca, sa * sb, -9.],
                [-sb, 0., cb, 23.],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap();
        let before = format!("{placed:?}");
        for (face, end) in [(0, 0), (10, 1)] {
            let proof = nurbs_core::surface_quotient_injectivity::certify_source_frame(
                &placed.faces[face].surface,
                end,
                16,
                256,
            )
            .unwrap();
            assert!(proof.proven, "placed pole: {proof:?}");
        }
        let r = inspect(&placed, 4096).unwrap();
        assert!(r.all_faces_injective);
        assert_eq!(
            r.faces
                .iter()
                .filter(|f| f.result.as_ref().is_some_and(|r| r.proven))
                .count(),
            25
        );
        assert_eq!(
            r.faces
                .iter()
                .filter(|f| f.quotient.as_ref().is_some_and(|q| q.proven()))
                .count(),
            2
        );
        let torus = r.faces[5].result.as_ref().unwrap();
        assert!(torus.proven);
        assert_eq!(torus.reason, "global-polar-projection-contraction");
        assert!(torus.polar_projection.is_some());
        assert!(torus.contraction_upper.unwrap() < 1.);
        for i in [0, 10] {
            assert_eq!(
                r.faces[i].result.as_ref().unwrap().reason,
                "collapsed-boundary-requires-quotient-proof"
            );
        }
        assert_eq!(format!("{placed:?}"), before);
    }
    #[test]
    fn quotient_budget_and_pole_ownership_are_required() {
        let base =
            crate::circular_blend::partial_annular_quarter(20., 5., 6., 1.25, 1., 1e-7).unwrap();
        let before = format!("{base:?}");
        let short = inspect(&base, 255).unwrap();
        assert!(short.faces[0].quotient.is_none());
        assert!(!short.all_faces_injective);
        assert!(short.spans <= 255);
        let exact = inspect(&base, 256).unwrap();
        assert!(exact.faces[0].quotient.as_ref().unwrap().result.proven);
        assert_eq!(exact.spans, 256);
        assert!(!exact.all_faces_injective);
        assert!(
            exact
                .faces
                .iter()
                .skip(1)
                .all(|f| f.result.is_none() && f.quotient.is_none())
        );
        let (_, edge, _) = declared_pole(&base, 0).unwrap();
        let mut missing = base.clone();
        missing.loops[base.faces[0].outer]
            .coedges
            .retain(|ce| ce.edge != edge);
        assert!(declared_pole(&missing, 0).is_none());
        let mut partial = base.clone();
        let ce = partial.loops[base.faces[0].outer]
            .coedges
            .iter_mut()
            .find(|ce| ce.edge == edge)
            .unwrap();
        ce.pcurve.control_points[1][1] =
            (ce.pcurve.control_points[0][1] + ce.pcurve.control_points[1][1]) * 0.5;
        assert!(declared_pole(&partial, 0).is_none());
        assert_eq!(format!("{base:?}"), before);
    }
    #[test]
    fn perspective_projection_certifies_every_sphere_chart_with_shared_budget() {
        let model = crate::analytic::sphere(3.).unwrap();
        let before = format!("{model:?}");
        let r = inspect(&model, 1000).unwrap();
        assert!(r.all_faces_injective);
        let required = r.spans;
        assert!(required > 0 && required <= 1000);
        for f in &r.faces {
            let x = f.result.as_ref().unwrap();
            assert_eq!(x.reason, "global-projective-projection-contraction");
            assert!(x.projective_projection.is_some());
        }
        let r = inspect(&model, required-1).unwrap();
        assert!(!r.all_faces_injective);
        assert_eq!(r.spans, required-1);
        assert_eq!(
            r.faces.last().unwrap().result.as_ref().unwrap().reason,
            "work-limit"
        );
        assert_eq!(format!("{model:?}"), before);
    }
    #[test]
    fn linear_projection_certifies_every_authored_cylinder_side() {
        let model = crate::analytic::cylinder(2., 4.).unwrap();
        assert!(inspect(&model, 1000).unwrap().all_faces_injective);
        let partial = inspect(&model, 16).unwrap();
        assert!(!partial.all_faces_injective);
        assert!(partial.spans <= 16);
        for (i, direction) in [[-1., 1., 0.], [-1., -1., 0.], [1., -1., 0.], [1., 1., 0.]]
            .into_iter()
            .enumerate()
        {
            let q = surface_injectivity::certify_linear_projection(
                &model.faces[i].surface,
                [direction, [0., 0., 1.]],
                16,
            )
            .unwrap();
            assert!(q.is_some(), "face {i}: {q:?}");
        }
    }
}

pub(crate) struct Inspector {
    model: std::sync::Arc<Model>,
    max_spans: usize,
    max_linear_cells: usize,
    proposals: Vec<Option<[[i8;3];2]>>,
    report: Report,
}
impl Inspector {
    pub(crate) fn new(model: std::sync::Arc<Model>, max_spans: usize, max_linear_cells: usize,
        proposals: Vec<Option<[[i8;3];2]>>) -> Result<Self> {
        model.validate_boundary_diagnostic_inputs()?;
        if max_spans == 0 || max_spans > 100_000 || max_linear_cells > 100_000 {
            return Err(Error::new("BREP_INJECTIVITY_BUDGET", "Face injectivity budget must be in 1..100000"));
        }
        let face_count = model.faces.len();
        Ok(Self {model, max_spans, max_linear_cells, proposals,
            report: Report {all_faces_injective:true,spans:0,linear_cells:0,faces:Vec::with_capacity(face_count)}})
    }
    pub(crate) fn completed_faces(&self) -> usize { self.report.faces.len() }
    pub(crate) fn finished(&self) -> bool { self.completed_faces() == self.model.faces.len() }
    pub(crate) fn advance(&mut self, max_faces: usize) -> Result<usize> {
        if !(1..=100_000).contains(&max_faces) {
            return Err(Error::new("BREP_INJECTIVITY_STEP", "Injectivity step requires 1..100000 faces"));
        }
        let start=self.completed_faces();
        let stop=start.saturating_add(max_faces).min(self.model.faces.len());
        while self.completed_faces()<stop {
            let face=self.completed_faces();
            let f=&self.model.faces[face];
        let result = if self.report.spans < self.max_spans {
            Some(if false {
                surface_injectivity::certify(&f.surface, self.max_spans - self.report.spans)?
            } else {
                surface_injectivity::certify_chart(&f.surface, self.max_spans - self.report.spans)?
            })
        } else {
            None
        };
        let linear = if !result.as_ref().is_some_and(|r| r.proven)
            && self.report.linear_cells < self.max_linear_cells
        {
            let proof = nurbs_core::surface_linear_monotonicity::inspect_candidate_with_hint(
                &f.surface,
                self.proposals.get(face).copied().flatten(),
                self.max_linear_cells - self.report.linear_cells,
            )?;
            Some(proof)
        } else {
            None
        };
        self.report.linear_cells += linear.as_ref().map_or(0, |r| r.cells);
        self.report.spans += result.as_ref().map_or(0, |r| r.spans);
        let quotient = if result
            .as_ref()
            .is_some_and(|r| r.reason == "collapsed-boundary-requires-quotient-proof")
            && self.max_spans - self.report.spans >= 256
        {
            if let Some((axis, end, edge, vertex)) = declared_pole_chart(self.model.as_ref(), face) {
                let canonical = canonical_pole_surface(&f.surface,axis);
                let proof = surface_quotient_injectivity::certify_source_frame(
                    &canonical,
                    end,
                    16,
                    self.max_spans - self.report.spans,
                )?;
                self.report.spans += proof.cells;
                let polar = if !proof.proven && self.max_spans-self.report.spans >= 64 {
                    let r=surface_quotient_injectivity::certify_polar_source_frame(
                        &canonical,end,8,self.max_spans-self.report.spans)?;
                    self.report.spans+=r.cells;
                    Some(r)
                } else { None };
                Some(Quotient {
                    collapsed_axis: axis,
                    collapsed_end: end,
                    pole_edge: edge,
                    pole_vertex: vertex,
                    result: proof,
                    polar,
                })
            } else {
                None
            }
        } else {
            None
        };
        let (monotone_pole, cells) = if quotient.as_ref().is_some_and(Quotient::proven) {
            (false, 0)
        } else {
            inspect_monotone_pole(self.model.as_ref(), face, self.max_spans - self.report.spans)
        };
        self.report.spans += cells;
        // This projection compares control rows. It can also use the linear
        // proof budget when the span audit ended before it reached this face.
        let monotone_pole = if !monotone_pole && cells == 0
            && !result.as_ref().is_some_and(|r| r.proven)
            && !linear.as_ref().is_some_and(|r| r.certified)
            && !quotient.as_ref().is_some_and(Quotient::proven)
        {
            let (proved, used) = inspect_monotone_pole(self.model.as_ref(), face, self.max_linear_cells - self.report.linear_cells);
            self.report.linear_cells += used;
            proved
        } else {
            monotone_pole
        };
        let face = Face {
            face,
            result,
            linear,
            quotient,
            periodic_quotient: false,
            monotone_pole,
        };
        self.report.all_faces_injective &= face.absence_proven();
        self.report.faces.push(face);
        }
        Ok(self.completed_faces()-start)
    }
    pub(crate) fn finish(self) -> Result<Report> {
        if !self.finished() {
            return Err(Error::new("BREP_INJECTIVITY_PENDING", "Incomplete native injectivity audit has no final report"));
        }
        Ok(self.report)
    }
}

