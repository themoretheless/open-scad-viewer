//! Full-field admission of finite G2 runout skins, prior to corner/body sewing.
use super::{ContactQualificationLimits, corner_patch_body::Build, refused};
use crate::{FaceUse, Model, Shell, face_curvature};
use nurbs_core::{
    Result,
    surface::{Axis, Surface},
    surface_blend::{self, Options, Trace},
};

/// Propose a traversal for the second open rim. Both endpoints must prefer the
/// same correspondence with a margin larger than the supplied length tolerance.
/// Subsequent sewing still verifies the entire boundary and its derivatives.
pub fn runout_rim_reversed(
    rims: [&nurbs_core::curve::Curve; 2],
    tolerance_mm: f64,
) -> Result<bool> {
    if !tolerance_mm.is_finite() || tolerance_mm <= 0. {
        return Err(refused("Invalid rim correspondence tolerance"));
    }
    let endpoints = |rim: &nurbs_core::curve::Curve| -> Result<[[f64; 3]; 2]> {
        rim.validate()?;
        let point = |t| -> Result<[f64; 3]> {
            rim.evaluate(t)?
                .point
                .try_into()
                .map_err(|_| refused("Runout rims must be spatial"))
        };
        let [lo, hi] = rim.domain();
        Ok([point(lo)?, point(hi)?])
    };
    let [a, b] = [endpoints(rims[0])?, endpoints(rims[1])?];
    let distances = a.map(|p| b.map(|q| (p[0] - q[0]).hypot(p[1] - q[1]).hypot(p[2] - q[2])));
    let [[aa, ab], [ba, bb]] = distances;
    if aa + tolerance_mm < ab && bb + tolerance_mm < ba {
        Ok(false)
    } else if ab + tolerance_mm < aa && ba + tolerance_mm < bb {
        Ok(true)
    } else {
        Err(refused(
            "Ambiguous endpoint correspondence between runout rims",
        ))
    }
}

/// Move the two lateral midpoints of a clamped quintic Bezier runout by
/// world-space displacements. The elevated middle Bernstein coefficient
/// vanishes through order two at both V boundaries.
pub fn correct_runout_midpoints(patch: &Surface, shifts: [[f64; 3]; 2]) -> Result<Surface> {
    patch.validate()?;
    let bezier = |k: &[f64], n: usize| {
        k.len() == 2 * (n + 1)
            && k[..=n].iter().all(|x| *x == k[0])
            && k[n + 1..].iter().all(|x| *x == k[n + 1])
    };
    if patch.periodic_u
        || patch.periodic_v
        || patch.degree_v != 5
        || patch.degree_u == 0
        || !bezier(&patch.knots_v, 5)
        || !bezier(&patch.knots_u, patch.degree_u)
        || !shifts.iter().flatten().all(|x| x.is_finite())
    {
        return Err(refused(
            "Midpoint correction requires a clamped quintic Bezier span and finite displacements",
        ));
    }
    let offsets = [0, patch.degree_u].map(|row| {
        let denominator = patch.weights[row]
            .iter()
            .zip([1., 5., 10., 10., 5., 1.])
            .map(|(w, b)| w * b / 32.)
            .sum::<f64>();
        shifts[usize::from(row != 0)].map(|d| d * denominator * 64. / 20.)
    });
    let mut corrected = patch.clone();
    for (row, poles) in patch.control_points.iter().enumerate() {
        let t = row as f64 / patch.degree_u as f64;
        corrected.weights[row].clear();
        corrected.control_points[row] = (0..=6usize)
            .map(|j| {
                let a = j as f64 / 6.;
                let left = j.saturating_sub(1);
                let right = j.min(5);
                let wl = a * patch.weights[row][left];
                let wr = (1. - a) * patch.weights[row][right];
                let w = wl + wr;
                corrected.weights[row].push(w);
                (0..3)
                    .map(|k| {
                        let delta = if j == 3 {
                            offsets[0][k] * (1. - t) + offsets[1][k] * t
                        } else {
                            0.
                        };
                        (wl * poles[left][k] + wr * poles[right][k] + delta) / w
                    })
                    .collect()
            })
            .collect();
    }
    corrected.degree_v = 6;
    corrected.knots_v = [vec![patch.knots_v[0]; 7], vec![patch.knots_v[6]; 7]].concat();
    corrected.validate()?;
    Ok(corrected)
}

/// Fit the lateral midpoints to two specified support-chart locations.
/// The caller supplies chart ownership and verifies trim membership and G2.
pub fn fit_runout_midpoints(
    patch: &Surface,
    supports: [(&Surface, [f64; 2]); 2],
    tolerance_mm: f64,
) -> Result<Surface> {
    patch.validate()?;
    if !tolerance_mm.is_finite() || tolerance_mm <= 0. {
        return Err(refused("Invalid runout midpoint fit tolerance"));
    }
    let u = [
        patch.knots_u[patch.degree_u],
        patch.knots_u[patch.control_points.len()],
    ];
    let v = patch.knots_v[patch.degree_v].midpoint(patch.knots_v[patch.control_points[0].len()]);
    let mut targets = [[0.; 3]; 2];
    let mut shifts = [[0.; 3]; 2];
    for (i, (support, uv)) in supports.into_iter().enumerate() {
        support.validate()?;
        let inside = |x: f64, k: &[f64], degree: usize, n: usize| (k[degree]..=k[n]).contains(&x);
        if !inside(
            uv[0],
            &support.knots_u,
            support.degree_u,
            support.control_points.len(),
        ) || !inside(
            uv[1],
            &support.knots_v,
            support.degree_v,
            support.control_points[0].len(),
        ) {
            return Err(refused("Runout midpoint target outside support chart"));
        }
        targets[i] = support.evaluate(uv[0], uv[1])?.point;
        let point = patch.evaluate(u[i], v)?.point;
        shifts[i] = std::array::from_fn(|k| targets[i][k] - point[k]);
    }
    let corrected = correct_runout_midpoints(patch, shifts)?;
    for (parameter, target) in u.into_iter().zip(targets) {
        let point = corrected.evaluate(parameter, v)?.point;
        let residual = (point[0] - target[0])
            .hypot(point[1] - target[1])
            .hypot(point[2] - target[2]);
        if !residual.is_finite() || residual > tolerance_mm {
            return Err(refused("Runout midpoint fit exceeds model tolerance"));
        }
    }
    Ok(corrected)
}

/// Find a runout target on the two trimmed supports of a selected edge
/// when both charts have an invertible common affine coordinate projection.
pub fn locate_affine_runout_target(
    model: &Model,
    edge: &super::RadiusEdge,
    point: [f64; 3],
    tolerance_uv: f64,
    max_cells: usize,
) -> Result<(usize, [f64; 2])> {
    if model.1.edges.get(edge.edge) != Some(&edge.identity)
        || edge.supports.into_iter().zip(edge.support_identities)
            .any(|(face, id)| model.1.faces.get(face) != Some(&id))
    {
        return Err(refused("Selected runout edge or support identity has changed"));
    }
    let support = |face: usize| {
        model
            .faces
            .get(face)
            .map(|f| &f.surface)
            .ok_or_else(|| refused("Runout support face is missing"))
    };
    let [a, b] = edge.supports;
    let [ua, ub] = nurbs_core::surface_injectivity::paired_runout_chart_points(
        [support(a)?, support(b)?],
        point,
    )
    .ok_or_else(|| refused("No supported common projection for runout supports"))?;
    locate_runout_support(model, [(a, ua), (b, ub)], tolerance_uv, max_cells)
}

/// Choose the unique trimmed support containing its proposed chart point.
pub fn locate_runout_support(
    model: &Model,
    candidates: [(usize, [f64; 2]); 2],
    tolerance_uv: f64,
    max_cells: usize,
) -> Result<(usize, [f64; 2])> {
    use crate::face_domain::FaceDomain;
    use nurbs_core::trim_domain::Location;
    if candidates[0].0 == candidates[1].0 || !(1..=100_000).contains(&max_cells) {
        return Err(refused(
            "Runout support selection requires two distinct faces and a cell budget",
        ));
    }
    let mut found = None;
    let mut remaining = max_cells;
    for (face, uv) in candidates {
        let domain = FaceDomain::new(model, face, tolerance_uv)?;
        if !uv.iter().all(|x| x.is_finite()) {
            return Err(refused("Invalid runout chart point"));
        }
        let point = uv.map(|v| [v, v]);
        if !domain.contains_natural_rectangle(point) {
            continue;
        }
        let hit = domain.classify(point, remaining)?;
        remaining -= hit.cells;
        match hit.location {
            Location::Outside => (),
            Location::Inside if found.is_none() => found = Some((face, uv)),
            Location::Inside => {
                return Err(refused("Runout point has ambiguous support ownership"));
            }
            Location::Unresolved => return Err(refused("Runout point membership is unresolved")),
        }
    }
    found.ok_or_else(|| refused("Runout point is outside both trimmed supports"))
}

pub struct QualifiedEndRunout {
    transition: surface_blend::TraceReport,
    panels: Vec<Model>,
    fields: Vec<face_curvature::Report>,
    interiors: Vec<nurbs_core::surface_linear_monotonicity::Report>,
    work: (usize, u64, usize, usize),
}
impl QualifiedEndRunout {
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
fn panel(s: &Surface, tolerance: f64) -> Result<Model> {
    let u = [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]];
    let v = [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]];
    let uv = [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]];
    let curves = [
        s.iso(Axis::V, v[0])?,
        s.iso(Axis::U, u[1])?,
        s.iso(Axis::V, v[1])?.reverse()?,
        s.iso(Axis::U, u[0])?.reverse()?,
    ];
    let mut b = Build::empty(tolerance);
    let nodes = curves
        .each_ref()
        .map(|c| b.node(c.control_points[0].clone().try_into().unwrap()));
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
    let transition = surface_blend::g2_traces(
        supports,
        traces,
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
    for (index, s) in transition.construction.patches.iter().enumerate() {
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
        let model = panel(s, tolerance_mm)?;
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
        if field.decision == face_curvature::Decision::Exceeds {
            return Err(refused(&format!(
                "Runout panel {} curvature exceeds 10/mm: UV {:?}, absolute curvature bounds {:?}",
                index + 1, field.witness_uv, field.witness_curvature,
            )));
        }
        if field.decision != face_curvature::Decision::Within
            || field
                .absolute_curvature_upper
                .is_none_or(|x| !x.is_finite() || x > 10.)
        {
            return Err(refused(&format!(
                "Runout panel {} curvature <=10/mm remains unproven: {} (UV region {:?})",
                index + 1, field.reason, field.unresolved_region,
            )));
        }
        panels.push(model);
        fields.push(field);
        interiors.push(interior);
    }
    Ok(QualifiedEndRunout {
        transition,
        panels,
        fields,
        interiors,
        work: (cells, exact, domain, shape),
    })
}

mod fields;
pub use fields::{RunoutPanelField, RunoutPanelFields, inspect_runout_panels};
