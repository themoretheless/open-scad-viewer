use super::*;
use crate::analysis::surface_classify::classify_surface;
use nurbs_core::curve::{Curve, CurveSampler};
use nurbs_core::foundation::project_curve_report;
use nurbs_core::surface::{Surface, SurfaceRefSampler};

/// Proof that one re-authored edge and its target pcurve describe the same
/// geometry. Exact identities report their actual predicate work; bounded
/// certificates report the number of verified agreement cells.
#[derive(Clone, Debug)]
pub struct EdgeCorrespondenceCertificate {
    pub edge: usize,
    pub exact: bool,
    pub agreement_cells: usize,
    pub max_residual_mm: f64,
}

#[derive(Clone, Debug)]
pub struct ReplaceFaceReport {
    /// The staged, validated and audited result model.
    pub model: Model,
    /// Input-model index of the replaced face.
    pub face: usize,
    /// "plane" | "cylinder" | "cone" | "rechart".
    pub target_kind: &'static str,
    /// Loop vertices re-positioned onto the target (slide line ∩ target,
    /// nearest branch to the old position).
    pub retrimmed_vertices: usize,
    /// Edges re-authored: the replaced face's loop edges plus every edge
    /// incident to a moved vertex (neighbor/neighbor slide edges included).
    pub reauthored_edges: usize,
    /// Pcurves moved to the target chart, plus updated neighbor pcurves.
    pub recomputed_pcurves: usize,
    /// Count of UV poles requiring rounding, when transferring a chart.
    /// Absent when a new geometric trim was built instead.
    pub rounded_uv_poles: Option<usize>,
    /// Conservative seed + second-order + result-expanded source region.
    pub dirty_faces: usize,
    /// Faces whose surface or pcurves actually changed; all others are reused.
    pub rebuilt_faces: usize,
    pub reused_faces: usize,
    /// Complete curve/pcurve correspondence for every replaced-face edge.
    pub correspondences: Vec<EdgeCorrespondenceCertificate>,
    /// Max sampled |surface(pcurve(t)) − edge(t)| residual over the
    /// re-authored target-face coedges (authoring evidence, independently
    /// enforced by `Model::validate`).
    pub max_surface_residual_mm: f64,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    /// Measured delta from `mass_properties` (after − before).
    pub delta_volume_actual_mm3: f64,
    /// Post-operation solid audit certificate (acceptance gate).
    pub audit: SolidAuditCertificate,
}

/// Bilinear planar patch frame + knot domains (the rigid UV map of
/// [`curve_to_uv`], scaled from the unit square into the actual domain).
#[derive(Clone, Copy, Debug)]
pub(crate) struct PlaneFrame {
    origin: [f64; 3],
    u: [f64; 3],
    v: [f64; 3],
    pub(super) len_u: f64,
    pub(super) len_v: f64,
    domain_u: [f64; 2],
    domain_v: [f64; 2],
}

fn knot_domain(knots: &[f64], degree: usize) -> [f64; 2] {
    [knots[degree], knots[knots.len() - 1 - degree]]
}

pub(super) fn plane_frame(surface: &Surface) -> Option<PlaneFrame> {
    if surface.degree_u != 1
        || surface.degree_v != 1
        || surface.control_points.len() != 2
        || surface.control_points[0].len() != 2
    {
        return None;
    }
    let cp = |i: usize, j: usize| {
        let p = &surface.control_points[i][j];
        [p[0], p[1], p[2]]
    };
    let origin = cp(0, 0);
    let [du, dv] = [cp(1, 0), cp(0, 1)].map(|p| sub(p, origin));
    let (len_u, len_v) = (norm(du), norm(dv));
    if !(len_u.is_finite() && len_v.is_finite() && len_u > 0. && len_v > 0.) {
        return None;
    }
    // Four corners may span a twisted wall.
    let (normal, far) = (cross(du, dv), cp(1, 1));
    let rounding = 1e-15 * far.iter().chain(&origin).fold(0f64, |m, x| m.max(x.abs()));
    let least = (1e-9 * (len_u + len_v) + rounding) * norm(normal);
    if dot(normal, sub(far, origin)).abs() > least {
        return None;
    }
    Some(PlaneFrame {
        origin,
        u: mul(du, 1. / len_u),
        v: mul(dv, 1. / len_v),
        len_u,
        len_v,
        domain_u: knot_domain(&surface.knots_u, surface.degree_u),
        domain_v: knot_domain(&surface.knots_v, surface.degree_v),
    })
}

impl PlaneFrame {
    fn equation(&self) -> PlaneEq {
        let n = cross(self.u, self.v);
        let normal = mul(n, 1. / norm(n));
        PlaneEq {
            normal,
            offset: dot(normal, self.origin),
        }
    }
    fn scale_uv(&self, normalized: [f64; 2]) -> [f64; 2] {
        [
            self.domain_u[0] + normalized[0] * (self.domain_u[1] - self.domain_u[0]),
            self.domain_v[0] + normalized[1] * (self.domain_v[1] - self.domain_v[0]),
        ]
    }
    fn in_domain(&self, uv: [f64; 2], eps: f64) -> bool {
        uv[0] >= self.domain_u[0] - eps
            && uv[0] <= self.domain_u[1] + eps
            && uv[1] >= self.domain_v[0] - eps
            && uv[1] <= self.domain_v[1] + eps
    }
}

/// Exact UV line between the endpoints of an oriented 3D curve, on the same
/// parameter domain. Exact for the iso-curve segments (cylinder) and affine
/// images (plane) authored here; `Model::validate` independently enforces
/// the sampled agreement.
fn uv_line(start: [f64; 2], end: [f64; 2], domain: [f64; 2]) -> Curve {
    Curve {
        degree: 1,
        knots: vec![domain[0], domain[0], domain[1], domain[1]],
        control_points: vec![start.to_vec(), end.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    }
}

/// Closest-point projection onto a curve: certified candidate isolation
/// (`project_curve_report`, nearest branch wins) + Gauss–Newton refinement
/// to parameter precision.
pub(crate) fn project_parameter(curve: &Curve, point: [f64; 3]) -> Result<f64> {
    let report = project_curve_report(curve, point.as_ref(), None)?;
    let best = report
        .candidates
        .iter()
        .min_by(|a, b| a.distance_upper.total_cmp(&b.distance_upper))
        .ok_or_else(|| {
            error(
                REPLACE_UNSUPPORTED,
                "Curve projection produced no candidate",
            )
        })?;
    let sampler = CurveSampler::new(curve)?;
    let domain = sampler.domain();
    let mut t = (0.5 * (best.parameter_interval[0] + best.parameter_interval[1]))
        .clamp(domain[0], domain[1]);
    let evaluated = sampler.point3(t)?;
    let delta = sub(evaluated, point);
    let mut best_distance2 = dot(delta, delta);
    // The certified intervals isolate stationary roots, but an interval's
    // midpoint is not necessarily its closest point. Add deterministic seeds
    // and choose by measured distance before local refinement.
    for i in 0..=64 {
        let candidate = (domain[0] + (domain[1] - domain[0]) * i as f64 / 64.).min(domain[1]);
        let q = sampler.point3(candidate)?;
        let delta = sub(q, point);
        let distance2 = dot(delta, delta);
        if distance2 < best_distance2 {
            t = candidate;
            best_distance2 = distance2;
        }
    }
    for _ in 0..12 {
        let ev = sampler.evaluate(t)?;
        let q = [ev.point[0], ev.point[1], ev.point[2]];
        let d = sub(q, point);
        let distance2 = dot(d, d);
        if distance2 <= 1e-28 {
            break;
        }
        let deriv = match &ev.d1 {
            Some(d) if d.len() == 3 => [d[0], d[1], d[2]],
            _ => {
                let h = (domain[1] - domain[0]) * 1e-7;
                let ta = (t - h).max(domain[0]);
                let tb = (t + h).min(domain[1]);
                if tb - ta <= 0. {
                    break;
                }
                let a = sampler.point3(ta)?;
                let b = sampler.point3(tb)?;
                mul(sub(b, a), 1. / (tb - ta))
            }
        };
        let f = dot(d, deriv);
        let df = dot(deriv, deriv);
        if !df.is_finite() || df <= 1e-30 {
            break;
        }
        let step = f / df;
        // A full Newton step can overshoot on a rational arc. Backtrack and
        // accept only actual distance decreases, never a worse stationary end.
        let mut scale = 1.;
        let mut accepted = false;
        for _ in 0..16 {
            let candidate = (t - scale * step).clamp(domain[0], domain[1]);
            let q = sampler.point3(candidate)?;
            let delta = sub(q, point);
            if dot(delta, delta) <= distance2 {
                accepted = (candidate - t).abs() > 0.;
                t = candidate;
                break;
            }
            scale *= 0.5;
        }
        if !accepted || (scale * step).abs() <= 1e-14 * (domain[1] - domain[0]).abs().max(1.) {
            break;
        }
    }
    Ok(t)
}

/// Iso-v curve of a degree_v == 1 cylindrical patch at parameter v: control
/// points and weights are the exact rational blend of the two v rows, so the
/// curve shares the target's u parameterization (the key to exact pcurves).
fn iso_v_curve(surface: &Surface, v: f64) -> Result<Curve> {
    let dv = knot_domain(&surface.knots_v, surface.degree_v);
    let s = (v - dv[0]) / (dv[1] - dv[0]);
    let mut control_points = Vec::with_capacity(surface.control_points.len());
    let mut weights = Vec::with_capacity(surface.control_points.len());
    for (i, row) in surface.control_points.iter().enumerate() {
        if row.len() != 2 {
            return Err(error(
                REPLACE_UNSUPPORTED,
                "Cylinder target must be degree 1 in v",
            ));
        }
        let (w0, w1) = (surface.weights[i][0], surface.weights[i][1]);
        let w = (1. - s) * w0 + s * w1;
        let p = add(
            mul([row[0][0], row[0][1], row[0][2]], (1. - s) * w0 / w),
            mul([row[1][0], row[1][1], row[1][2]], s * w1 / w),
        );
        control_points.push(p.to_vec());
        weights.push(w);
    }
    Ok(Curve {
        degree: surface.degree_u,
        knots: surface.knots_u.clone(),
        control_points,
        weights,
        periodic: surface.periodic_u,
    })
}

/// Target geometry admitted in this iteration.
enum TargetGeom {
    Plane(PlaneFrame),
    Cylinder(CylinderTarget),
}

struct CylinderTarget {
    axis: Axis,
    radius: f64,
    /// Axial coordinate of the two v rows of the target patch.
    axial: [f64; 2],
    domain_u: [f64; 2],
    domain_v: [f64; 2],
}

impl CylinderTarget {
    fn v_of(&self, p: [f64; 3]) -> f64 {
        let z = dot(sub(p, self.axis.point), self.axis.direction);
        self.domain_v[0]
            + (z - self.axial[0]) / (self.axial[1] - self.axial[0])
                * (self.domain_v[1] - self.domain_v[0])
    }
    fn in_domain(&self, uv: [f64; 2], eps: f64) -> bool {
        uv[0] >= self.domain_u[0] - eps
            && uv[0] <= self.domain_u[1] + eps
            && uv[1] >= self.domain_v[0] - eps
            && uv[1] <= self.domain_v[1] + eps
    }
    /// Exact UV of a point on the cylinder, with an out-of-domain residual
    /// check (the nearest-candidate clamp must never smuggle an outside
    /// projection back into the patch).
    fn uv(&self, surface: &Surface, p: [f64; 3], linear: f64) -> Result<[f64; 2]> {
        let v = self.v_of(p);
        let master = iso_v_curve(surface, v)?;
        let u = project_parameter(&master, p)?;
        let uv = [u, v];
        let q = surface.evaluate(u, v)?.point;
        if dist([q[0], q[1], q[2]], p) > linear {
            return Err(error(
                REPLACE_OUT_OF_DOMAIN,
                format!(
                    "Projection residual {} leaves the target patch (uv {uv:?}, point {p:?}, projected {q:?})",
                    dist([q[0], q[1], q[2]], p)
                ),
            ));
        }
        Ok(uv)
    }
}

fn cylinder_target(
    surface: &Surface,
    class: &crate::analysis::surface_classify::SurfaceClassification,
) -> Result<CylinderTarget> {
    if surface.degree_v != 1
        || surface.control_points.first().map_or(0, Vec::len) != 2
        || surface
            .control_points
            .iter()
            .flatten()
            .any(|p| p.len() != 3)
    {
        return Err(error(
            REPLACE_UNSUPPORTED,
            "Cylinder target must have two degree-1 axial control-point rows",
        ));
    }
    let axis = class.axis.ok_or_else(|| {
        error(
            REPLACE_UNSUPPORTED,
            "Cylinder classification has no fitted axis",
        )
    })?;
    let radius = class
        .radius
        .filter(|r| r.is_finite() && *r > 0.)
        .ok_or_else(|| {
            error(
                REPLACE_UNSUPPORTED,
                "Cylinder classification has no positive radius",
            )
        })?;
    let axial = [0, 1].map(|column| {
        let (weighted, weight) = surface.control_points.iter().enumerate().fold(
            (0., 0.),
            |(weighted, weight), (row, points)| {
                let w = surface.weights[row][column];
                let p = &points[column];
                (
                    weighted + dot([p[0], p[1], p[2]], axis.direction) * w,
                    weight + w,
                )
            },
        );
        weighted / weight - dot(axis.point, axis.direction)
    });
    if axial.iter().any(|z| !z.is_finite()) || (axial[1] - axial[0]).abs() <= 1e-12 {
        return Err(error(
            REPLACE_UNSUPPORTED,
            "Cylinder target has a degenerate axial span",
        ));
    }
    Ok(CylinderTarget {
        axis,
        radius,
        axial,
        domain_u: knot_domain(&surface.knots_u, surface.degree_u),
        domain_v: knot_domain(&surface.knots_v, surface.degree_v),
    })
}

/// Line ∩ infinite cylinder; both roots, nearest-to-old selection happens
/// at the call site (branch by proximity to the old geometry).
fn line_cylinder(
    axis: &Axis,
    radius: f64,
    lp: [f64; 3],
    ld: [f64; 3],
) -> Option<([f64; 3], [f64; 3])> {
    let k = axis.direction;
    let d = sub(lp, axis.point);
    let d_perp = sub(d, mul(k, dot(d, k)));
    let l_perp = sub(ld, mul(k, dot(ld, k)));
    let a = dot(l_perp, l_perp);
    if a <= 1e-18 {
        return None;
    }
    let b = 2. * dot(d_perp, l_perp);
    let c = dot(d_perp, d_perp) - radius * radius;
    let mut disc = b * b - 4. * a * c;
    // A tangent can acquire a few negative ulps from the independently fitted
    // radius. Clamp only that rounding-scale band; a genuine miss still fails.
    let rounding =
        (64. * f64::EPSILON * (b * b + (4. * a * c).abs()).max(1.)).max(4. * a * radius * 1e-10);
    if disc < -rounding {
        return None;
    }
    if disc < 0. {
        disc = 0.;
    }
    let root = disc.sqrt();
    let t0 = (-b - root) / (2. * a);
    let t1 = (-b + root) / (2. * a);
    Some((add(lp, mul(ld, t0)), add(lp, mul(ld, t1))))
}

/// Pcurve control points may sit this far outside the patch domain (in UV
/// units) before the projection is refused; they are clamped back inside.
const PCURVE_DOMAIN_SLACK: f64 = 1e-7;
/// Work limit for the exact curve/pcurve identity predicate.
const EXACT_AGREEMENT_WORK: u64 = 100_000;
/// Cell limit for the bounded curve/pcurve agreement certificate.
const AGREEMENT_CELLS: usize = 4096;
/// Number of intervals sampled for the surface residual of one edge.
const RESIDUAL_SAMPLES: usize = 8;
/// Neighbor planes closer to parallel than this have no slide line.
const SLIDE_LINE_PARALLEL: f64 = 1e-9;
/// Slide lines closer to parallel to the target plane are refused.
const SLIDE_PLANE_PARALLEL: f64 = 1e-12;
/// `|cos|` band classifying a neighbor plane as ⟂ or ∥ to the cylinder axis.
const AXIS_ALIGNMENT: f64 = 1e-9;
/// Relative slack for the old-edge midpoint lying on the new arc.
const ARC_CONTAINMENT_SLACK: f64 = 1e-6;

/// Replace `face`'s geometry by `target` while preserving topology
/// (checklist 874). See the module-level notes in `direct_edit.rs` for the
/// supported subset and the honest refusals.
pub fn replace_face(
    model: &Model,
    face: usize,
    target: &Surface,
    budget: &Budget,
) -> Result<ReplaceFaceReport> {
    let snapshot = ModelSnapshot::new(model.clone())?;
    let source = snapshot.model();
    if face >= source.faces.len() {
        return Err(error(
            REPLACE_INVALID,
            format!("Face {face} is out of range"),
        ));
    }
    target.validate()?;
    let mut guard = budget.guard("replace-face");
    guard.check()?;
    let result = match registered::replace(source, face, target, budget, &mut guard)? {
        Some(fixed) => fixed,
        None => match slide(source, face, target, budget, &mut guard) {
            // Plane neighbours and a plane or a straight cylinder keep their
            // exact constructions; anything else takes the general way.
            Err(e) if e.code == REPLACE_UNSUPPORTED || e.code == REPLACE_OUT_OF_DOMAIN => {
                reproject::reproject(source, face, target, budget, &mut guard)?
            }
            done => done?,
        },
    };
    finish(source, &[face], result, budget, &mut guard)
}

/// The two endpoint pairs are in output order. For example, after a
/// transpose, [3, 1] in the first pair sends old V-min to U=3 and V-max to U=1.
#[derive(Clone, Copy, Debug)]
pub struct RechartOptions {
    pub endpoints: [[f64; 2]; 2],
    pub transpose: bool,
    pub require_exact_uv: bool,
}

/// Change the UV coordinates of a single face in a closed solid.
/// Neither edges nor adjacent surfaces are re-fitted. Knot mapping must
/// be exact, including extension knots on unclamped or periodic axes.
pub fn rechart_face(
    model: &Model,
    face: usize,
    options: RechartOptions,
    budget: &Budget,
) -> Result<ReplaceFaceReport> {
    let snapshot = ModelSnapshot::new(model.clone())?;
    let source = snapshot.model();
    if face >= source.faces.len() {
        return Err(error(
            REPLACE_INVALID,
            format!("Face {face} is out of range"),
        ));
    }
    let mut guard = budget.guard("rechart-face");
    guard.check()?;
    let result = registered::rechart(source, face, options, &mut guard)?;
    finish(source, &[face], result, budget, &mut guard)
}

fn finish(
    source: &Model,
    faces: &[usize],
    replacement: Replacement,
    budget: &Budget,
    guard: &mut BudgetGuard,
) -> Result<ReplaceFaceReport> {
    let Replacement {
        staged,
        target_kind,
        retrimmed_vertices,
        reauthored_edges,
        tally,
    } = replacement;
    guard.check()?;
    staged.validate()?;
    // The incremental rebuild below tests the pairs next to the face within a
    // limit of its own; the rest of the body is as it was.
    let audit = crate::solid_audit::audit_measured_solid(&staged)?;
    let (volume_before, volume_after) = (volume_of(source)?, volume_of(&staged)?);
    let incremental = if source.shells == staged.shells {
        complete_incremental_rebuild(source, staged, faces, budget)?
    } else {
        super::audit::complete_recharted_face(source, staged, faces[0], budget)?
    };
    let (dirty_faces, rebuilt_faces, reused_faces) = (
        incremental.dirty.len(),
        incremental.rebuilt_faces,
        incremental.reused_faces,
    );
    guard.check()?;
    Ok(ReplaceFaceReport {
        model: incremental.model,
        face: faces[0],
        target_kind,
        retrimmed_vertices,
        reauthored_edges,
        recomputed_pcurves: tally.recomputed,
        rounded_uv_poles: tally.rounded_uv_poles,
        dirty_faces,
        rebuilt_faces,
        reused_faces,
        correspondences: tally.correspondences,
        max_surface_residual_mm: tally.max_residual,
        volume_before_mm3: volume_before,
        volume_after_mm3: volume_after,
        delta_volume_actual_mm3: volume_after - volume_before,
        audit,
    })
}

#[path = "replace/registered.rs"]
mod registered;

struct Replacement {
    staged: Model,
    target_kind: &'static str,
    retrimmed_vertices: usize,
    reauthored_edges: usize,
    tally: PcurveTally,
}

fn slide(
    source: &Model,
    face: usize,
    target: &Surface,
    budget: &Budget,
    guard: &mut BudgetGuard,
) -> Result<Replacement> {
    let geom = replace_target_geom(source, face, target, budget)?;
    let mut replacement = FaceReplacement {
        source,
        face,
        target,
        geom: &geom,
        linear: source.tolerance_mm * 8.,
        guard,
    };
    let mut neighbors = replacement.neighbors()?;
    let substitute = replacement.retrim_vertices(&mut neighbors)?;
    let (affected, new_curves) = replacement.reauthor_edges(&neighbors, &substitute)?;

    // Staged mutation; the input model is never touched.
    let mut staged = source.clone();
    for (&v, &p) in &substitute {
        staged.vertices[v].point = p;
    }
    for (&e, curve) in &new_curves {
        staged.edges[e].curve = curve.clone();
    }
    staged.faces[face].surface = target.clone();
    let tally = replacement.recompute_pcurves(&neighbors, &affected, &new_curves, &mut staged)?;

    Ok(Replacement {
        staged,
        target_kind: geom.kind(),
        retrimmed_vertices: substitute.len(),
        reauthored_edges: new_curves.len(),
        tally,
    })
}

impl TargetGeom {
    fn kind(&self) -> &'static str {
        match self {
            TargetGeom::Plane(_) => "plane",
            TargetGeom::Cylinder(_) => "cylinder",
        }
    }
}

/// Admit the source face class and classify the target into its exact
/// geometry.
fn replace_target_geom(
    source: &Model,
    face: usize,
    target: &Surface,
    budget: &Budget,
) -> Result<TargetGeom> {
    let source_class = classify_surface(
        &source.faces[face].surface,
        source.tolerance_mm.max(1e-7),
        budget,
    )?;
    if !matches!(
        source_class.class,
        SurfaceClass::Plane | SurfaceClass::Freeform
    ) {
        return Err(error(
            REPLACE_UNSUPPORTED,
            format!(
                "Face {face} is {:?}; replace-face/1 accepts planar source faces and freeform source faces",
                source_class.class
            ),
        ));
    }
    let class = classify_surface(target, source.tolerance_mm.max(1e-7), budget)?;
    match class.class {
        SurfaceClass::Plane => {
            let frame = plane_frame(target).ok_or_else(|| {
                error(
                    REPLACE_UNSUPPORTED,
                    "Plane target must be a bilinear patch with an explicit UV frame",
                )
            })?;
            Ok(TargetGeom::Plane(frame))
        }
        SurfaceClass::Cylinder => Ok(TargetGeom::Cylinder(cylinder_target(target, &class)?)),
        other => Err(error(
            REPLACE_UNSUPPORTED,
            format!("Target is {other:?}; replace-face/1 admits plane and cylinder targets"),
        )),
    }
}

/// Loop structure of the replaced face and the (single, planar) neighbor
/// per loop edge.
struct ReplaceNeighbors {
    face_edges: BTreeSet<usize>,
    face_vertices: BTreeSet<usize>,
    /// Plane cache of every neighbor face consulted so far.
    planes: BTreeMap<usize, PlaneEq>,
    neighbor_of: BTreeMap<usize, usize>,
    frames: BTreeMap<usize, PlaneFrame>,
}

impl ReplaceNeighbors {
    fn plane(&mut self, model: &Model, f: usize) -> Result<PlaneEq> {
        if let Some(p) = self.planes.get(&f) {
            return Ok(*p);
        }
        let p = face_plane_fit(model, f).map_err(|_| {
            error(
                REPLACE_UNSUPPORTED,
                format!("Neighbor face {f} is not planar; replace-face/1 needs planar neighbors"),
            )
        })?;
        self.planes.insert(f, p);
        Ok(p)
    }

    fn cached_plane(&self, f: usize) -> Result<PlaneEq> {
        self.planes.get(&f).copied().ok_or_else(|| {
            error(
                REPLACE_INVALID,
                format!("Neighbor face {f} has no fitted plane"),
            )
        })
    }
}

/// Pcurve bookkeeping accumulated over every re-mapped coedge.
pub(crate) struct PcurveTally {
    rounded_uv_poles: Option<usize>,
    recomputed: usize,
    correspondences: Vec<EdgeCorrespondenceCertificate>,
    max_residual: f64,
}

/// One face replacement in flight: the source model, the replaced face, the
/// target and its classified geometry.
struct FaceReplacement<'a> {
    source: &'a Model,
    face: usize,
    target: &'a Surface,
    geom: &'a TargetGeom,
    linear: f64,
    guard: &'a mut BudgetGuard,
}

#[path = "replace/carry.rs"]
mod carry;
#[cfg(feature = "codec")]
#[path = "replace/gap.rs"]
pub(super) mod gap;
#[path = "replace/heal.rs"]
pub(super) mod heal;
#[path = "replace/together.rs"]
mod together;
pub use together::{FaceShift, ShiftFacesReport, bore_wall, shift_faces};
#[path = "replace/reproject.rs"]
pub(crate) mod reproject;
#[path = "replace/retrim.rs"]
mod retrim;
#[path = "replace/section.rs"]
pub(crate) mod section;
#[path = "replace/spline.rs"]
pub(crate) mod spline;

/// Certify the curve/pcurve correspondence of one use of an edge (exact
/// identity first, bounded agreement otherwise) and measure its sampled
/// surface residual.
fn certify_edge(
    staged: &[crate::Edge],
    coedge: &crate::Coedge,
    (surface, sampler): (&Surface, &SurfaceRefSampler),
    linear: f64,
) -> Result<EdgeCorrespondenceCertificate> {
    use nurbs_core::curve_surface_agreement::{Status, verify, verify_exact};
    let (e, reversed, pcurve) = (coedge.edge, coedge.reversed, &coedge.pcurve);
    let curve = &staged[e].curve;
    let exact = verify_exact(curve, pcurve, surface, reversed, EXACT_AGREEMENT_WORK)?
        .filter(|d| matches!(d.outcome, cad_predicates::BezierIdentity::Equal));
    let cells = if let Some(proof) = &exact {
        proof.work_used as usize
    } else {
        let agreement = verify(curve, pcurve, surface, reversed, linear, AGREEMENT_CELLS)?;
        if agreement.status != Status::WithinTolerance {
            return Err(error(
                REPLACE_UNSUPPORTED,
                format!(
                    "Edge {e} has no certified curve/pcurve correspondence ({:?}, witness {:?})",
                    agreement.status, agreement.witness
                ),
            ));
        }
        agreement.cells
    };
    let point_at = CurveSampler::new(pcurve)?;
    let edge_at = CurveSampler::new(curve)?;
    let ([a, b], [c, d]) = (pcurve.domain(), curve.domain());
    let mut residual = 0f64;
    for i in 0..=RESIDUAL_SAMPLES {
        let share = i as f64 / RESIDUAL_SAMPLES as f64;
        // The sum can round past the end of the domain.
        let uv = point_at.point2((a + share * (b - a)).min(b))?;
        let along = if reversed { 1. - share } else { share };
        let point = edge_at.point3((c + along * (d - c)).min(d))?;
        residual = residual.max(dist(sampler.point(uv[0], uv[1])?, point));
    }
    Ok(EdgeCorrespondenceCertificate {
        edge: e,
        exact: exact.is_some(),
        agreement_cells: cells,
        max_residual_mm: residual,
    })
}

/// Map a 3D curve into a bilinear plane patch's UV frame, refusing control
/// points outside the patch domain (with the caller's message) and clamping
/// the rest into it.
pub(super) fn frame_pcurve(
    curve: &Curve,
    frame: &PlaneFrame,
    out_of_domain: impl Fn([f64; 2]) -> String,
) -> Result<Curve> {
    let mut mapped = curve_to_uv(
        curve,
        frame.origin,
        frame.u,
        frame.v,
        frame.len_u,
        frame.len_v,
    )?;
    for p in &mut mapped.control_points {
        let uv = frame.scale_uv([p[0], p[1]]);
        if !frame.in_domain(uv, PCURVE_DOMAIN_SLACK) {
            return Err(error(REPLACE_OUT_OF_DOMAIN, out_of_domain(uv)));
        }
        *p = [
            uv[0].clamp(frame.domain_u[0], frame.domain_u[1]),
            uv[1].clamp(frame.domain_v[0], frame.domain_v[1]),
        ]
        .to_vec();
    }
    Ok(mapped)
}
