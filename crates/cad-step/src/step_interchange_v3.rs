//! Bounded, direct Part 21 topology interchange.
//!
//! Unlike the compatibility `/1` and `/2` routes this module never recognizes
//! constructors or reconstructs an AABB.  It translates the selected
//! MANIFOLD_SOLID_BREP/BREP_WITH_VOIDS graph directly to/from `Model`.

use brep_core::analytic_features::FeatureCertificate;
use crate::step_part21::{
    Entity, MAX_GRAPH_DEPTH, Value, boolean, call, component, components, expand, ints, list, name,
    number, one_ref, parse, reachable, string_value, usize_value, values,
};
pub(crate) use crate::step_v3_export::{
    STEP_V6_AUTHORED_CHART_MARKER, Writer, certify_periodic_surface,
    certify_step_v8_topology, certify_step_v8_topology_validated, emit_curve_source, emit_surface_source, refs_text,
};
#[cfg(test)] use crate::step_v3_export::canonical_face_senses;
pub use crate::step_v3_export::{
    export_step_v3, export_step_v4, export_step_v5, export_step_v6, export_step_v7, export_step_v8,
    export_step_v9, export_step_v9_shared_points, export_step_v9_with_metadata, export_step_v9_with_metadata_shared_points,
};
use brep_core::{Body, Coedge, Edge, Face, FaceUse, Loop, Model, Shell, TopoId, TopoKind, TopologyIds};
use brep_topology::{CoedgeTrim, Vertex};
use nurbs_core::{Error, Result, curve::Curve, numerics::progress::Stage, surface::Surface};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
mod correspondence;
use correspondence::{verify_correspondence, verify_correspondence_within};
mod pcurve_binding;
pub mod spline_set;
mod angular_edges;
mod ellipse_lift;
mod analytic_poles;
mod parameter_edges;
#[path = "step_presentation.rs"]
pub mod step_presentation;
#[path = "step_xde.rs"]
pub mod step_xde;
pub use step_presentation::{StepColour, StepPresentation, StepPresentationStyle};
pub use step_xde::{StepProductMetadata, StepValidationDiagnostic, StepXdeMetadata};

/// Typed AP214/XDE attributes aligned with the imported model's topology indices.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepSemanticMetadata {
    pub presentation: StepPresentation,
    pub xde: StepXdeMetadata,
    /// Product occurrences of a file with one assembly root, parents before
    /// children. Empty for a part without an assembly.
    pub assembly: Vec<StepAssemblyNode>,
}

/// One placed product: a group when it has no bodies of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct StepAssemblyNode {
    pub parent: Option<usize>,
    pub product: Option<usize>,
    /// Identifier and name of the occurrence; empty for the root.
    pub id: String,
    pub name: String,
    /// Frame in the parent node, in millimetres.
    pub placement: [[f64; 4]; 4],
    /// Indices of the model bodies this occurrence places, in definition order.
    pub bodies: Vec<usize>,
    /// The model holds these bodies where another occurrence of the part stands.
    pub repeated: bool,
    /// Surface colour authored for this occurrence only.
    pub colour: Option<StepColour>,
}

impl StepSemanticMetadata {
    pub fn empty(model: &Model) -> Self {
        Self {
            presentation: StepPresentation::empty(model),
            xde: StepXdeMetadata {
                body_products: vec![None; model.bodies.len()],
                ..StepXdeMetadata::default()
            },
            assembly: Vec::new(),
        }
    }
}

pub const STEP_INTERCHANGE_V3_CAPABILITY: &str = "step-interchange/3";
pub const STEP_INTERCHANGE_V4_CAPABILITY: &str = "step-interchange/4";
pub const STEP_INTERCHANGE_V5_CAPABILITY: &str = "step-interchange/5";
pub const STEP_INTERCHANGE_V6_CAPABILITY: &str = "step-interchange/6";
pub const STEP_INTERCHANGE_V7_CAPABILITY: &str = "step-interchange/7";
pub const STEP_INTERCHANGE_V8_CAPABILITY: &str = "step-interchange/8";
pub const STEP_INTERCHANGE_V9_CAPABILITY: &str = "step-interchange/9";
pub const STEP_INTERCHANGE_V10_CAPABILITY: &str = "step-interchange/10";
/// A Solid document holds up to 1000 linked instances and 200 independent bodies.
pub const MAX_OCCURRENCES: usize = 1200;
/// Material operations run one Boolean per selected occurrence.
const MAX_COMBINED_OCCURRENCES: usize = 256;
pub(crate) const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
// A missing uncertainty context retains the historical kernel default. Present
// contexts instead use their tightest valid measure, converted to millimetres.
const DEFAULT_STEP_TOLERANCE_MM: f64 = 1e-7;
const VERTEX_MISS: &str = "EDGE_CURVE same_sense does not orient geometry from edge_start to edge_end";
/// What whoever watches the building of the bodies is told.
const STAGE: &str = "STEP import";

type TopologyMapping = Vec<(TopoKind, usize, usize)>;

struct DirectBuildOptions {
    /// Model-space tolerance declared for this exchange file (mm); direct
    /// edge pullbacks are certified within it, not at a kernel-default floor.
    tolerance_mm: f64,
    analytic_surfaces: bool,
    ap242_composition: bool,
    allow_degenerate: bool,
    whole_domain_proofs: bool,
    interior_point_selectors: bool,
    allow_open_shells: bool,
    preserve_authored_charts: bool,
    repair_pcurves: bool,
    widened: bool,
    /// How identities are installed on the built model.
    ids: BuildIds,
}

/// Identity installation mode of one direct build.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuildIds {
    /// Full content-derived identities (published models).
    Content,
    /// Cheap unique placeholders for intermediate models that are assembled
    /// and rebuilt by the caller.
    Placeholder,
    /// No ids: the caller restores authored identities before validating.
    Deferred,
}

pub(crate) fn refuse(message: impl Into<String>) -> Error {
    Error::new("BREP_STEP_V3_REFUSED", message)
}

/// How the imported model's spatial scale and tolerance were derived from the
/// exchange file. `source` is `"declared_uncertainty"` when the file carries a
/// `GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT`, otherwise `"default"`.
#[derive(Clone, Debug)]
pub struct StepToleranceProvenance {
    pub length_scale_to_mm: Option<f64>,
    pub declared_uncertainty_mm: Option<f64>,
    pub tolerance_mm: f64,
    pub source: &'static str,
}

impl Default for StepToleranceProvenance {
    fn default() -> Self {
        Self {
            length_scale_to_mm: None,
            declared_uncertainty_mm: None,
            tolerance_mm: 0.,
            source: "default",
        }
    }
}

#[derive(Clone, Debug)]
pub struct StepV3Report {
    pub trim_repairs: Vec<crate::TrimRepair>,
    pub identity: crate::step_interchange::StepIdentityReport,
    pub ignored_entities: Vec<String>,
    pub metadata_loss: Vec<String>,
    pub instance_count: usize,
    pub reachable_count: usize,
    pub definition_identities: Vec<String>,
    pub occurrence_identities: Vec<String>,
    pub product_hierarchy: Vec<String>,
    pub external_references: Vec<String>,
    pub tolerance: StepToleranceProvenance,
}

/// Lossless `/10` product envelope. The parsed B-rep is a derived editing
/// projection; `source` remains authoritative for occurrence and presentation
/// graphs that cannot be represented by `Model`.
#[derive(Clone, Debug)]
pub struct StepV10Document {
    pub trim_repairs: Vec<crate::TrimRepair>,
    pub source: String,
    pub graph_identity: String,
    pub definition_identities: Vec<String>,
    pub occurrence_identities: Vec<String>,
    pub product_hierarchy: Vec<String>,
    pub operator_identities: Vec<String>,
    pub metadata_loss: Vec<String>,
    pub ignored_entities: Vec<String>,
}

/// Algebraic, whole-parameter-domain evidence carried by STEP `/8`.
///
/// `identity` names the exact rational tensor identity checked by the kernel;
/// it is deliberately not a sampling result.  A zero Jacobian lower bound is
/// permitted only for an explicitly named collapsed boundary.  In that case
/// `regular_open_domain` certifies the punctured parameter neighbourhood and
/// topology validation certifies that the whole boundary is one pole vertex.
#[derive(Clone, Debug)]
pub struct StepRegularityEvidence {
    pub carrier: &'static str,
    pub parameter_u: [f64; 2],
    pub parameter_v: [f64; 2],
    pub lifted_periods: [f64; 2],
    pub denominator_lower_bound: f64,
    pub jacobian_lower_bound: f64,
    pub collapsed_boundaries: Vec<&'static str>,
    pub regular_open_domain: bool,
    pub identity: &'static str,
}

#[derive(Clone, Debug)]
pub struct StepV8Certificate {
    pub capability: &'static str,
    pub complete: bool,
    pub regularity: Vec<StepRegularityEvidence>,
    pub sense_layers: [&'static str; 7],
    pub coupled_sense_cases: usize,
    pub notes: Vec<&'static str>,
}

/// Builds a 3D Cartesian point without an intermediate Vec.
fn point3(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    scale: f64,
) -> Result<[f64; 3]> {
    let (ty, args) = call(entities, id)?;
    if ty != "CARTESIAN_POINT" || args.len() != 2 {
        return Err(refuse("Expected CARTESIAN_POINT"));
    }
    let coordinates = list(&args[1], "CARTESIAN_POINT coordinates")?;
    if coordinates.len() != 3 {
        return Err(refuse("CARTESIAN_POINT dimension mismatch"));
    }
    let mut point = [0.; 3];
    for (axis, coordinate) in coordinates.iter().enumerate() {
        point[axis] = number(coordinate, "CARTESIAN_POINT coordinate")? * scale;
    }
    Ok(point)
}

fn point(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    dim: usize,
    scale: f64,
) -> Result<Vec<f64>> {
    let (ty, args) = call(entities, id)?;
    if ty != "CARTESIAN_POINT" || args.len() != 2 {
        return Err(refuse("Expected CARTESIAN_POINT"));
    }
    let mut p = values(&args[1], "CARTESIAN_POINT coordinates")?;
    if p.len() != dim {
        return Err(refuse("CARTESIAN_POINT dimension mismatch"));
    }
    if dim == 3 {
        for x in &mut p {
            *x *= scale;
        }
    }
    Ok(p)
}
fn direction(entities: &BTreeMap<usize, Entity>, id: usize, dim: usize) -> Result<Vec<f64>> {
    let (ty, args) = call(entities, id)?;
    if ty != "DIRECTION" || args.len() != 2 {
        return Err(refuse("Expected DIRECTION"));
    }
    let d = values(&args[1], "DIRECTION ratios")?;
    if d.len() != dim {
        return Err(refuse("DIRECTION dimension mismatch"));
    }
    let n = d.iter().map(|x| x * x).sum::<f64>().sqrt();
    if !n.is_finite() || n <= 1e-12 {
        return Err(refuse("Degenerate DIRECTION"));
    }
    Ok(d.into_iter().map(|x| x / n).collect())
}
fn vector(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    dim: usize,
    scale: f64,
) -> Result<Vec<f64>> {
    let (ty, args) = call(entities, id)?;
    if ty != "VECTOR" || args.len() != 3 {
        return Err(refuse("Expected VECTOR"));
    }
    let d = direction(entities, one_ref(&args[1], "VECTOR orientation")?, dim)?;
    let magnitude = number(&args[2], "VECTOR magnitude")? * if dim == 3 { scale } else { 1. };
    if magnitude <= 0. {
        return Err(refuse("VECTOR magnitude must be positive"));
    }
    Ok(d.into_iter().map(|x| x * magnitude).collect())
}
fn axis2(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    dim: usize,
    scale: f64,
) -> Result<(Vec<f64>, Vec<f64>, Vec<f64>)> {
    let (ty, args) = call(entities, id)?;
    let expected = if dim == 3 {
        "AXIS2_PLACEMENT_3D"
    } else {
        "AXIS2_PLACEMENT_2D"
    };
    if ty != expected || args.len() < 2 {
        return Err(refuse(format!("Expected {expected}")));
    }
    let origin = point(entities, one_ref(&args[1], "AXIS2 location")?, dim, scale)?;
    if dim == 2 {
        let x = if args.len() > 2 && !matches!(args[2], Value::Omitted) {
            direction(entities, one_ref(&args[2], "AXIS2 ref direction")?, 2)?
        } else {
            vec![1., 0.]
        };
        return Ok((origin, x.clone(), vec![-x[1], x[0]]));
    }
    let z = if args.len() > 2 && !matches!(args[2], Value::Omitted) {
        direction(entities, one_ref(&args[2], "AXIS2 axis")?, 3)?
    } else {
        vec![0., 0., 1.]
    };
    let mut x = if args.len() > 3 && !matches!(args[3], Value::Omitted) {
        direction(entities, one_ref(&args[3], "AXIS2 ref direction")?, 3)?
    } else if z[1].hypot(z[2]) <= 1e-12 {
        // ISO 10303-42 first_proj_axis: the default leaves the X axis of a frame looking along it.
        vec![0., 1., 0.]
    } else {
        vec![1., 0., 0.]
    };
    let dot = x.iter().zip(&z).map(|(a, b)| a * b).sum::<f64>();
    for i in 0..3 {
        x[i] -= dot * z[i];
    }
    let nx = x.iter().map(|v| v * v).sum::<f64>().sqrt();
    if nx <= 1e-12 {
        return Err(refuse("AXIS2 directions are parallel"));
    }
    for v in &mut x {
        *v /= nx;
    }
    let y = vec![
        z[1] * x[2] - z[2] * x[1],
        z[2] * x[0] - z[0] * x[2],
        z[0] * x[1] - z[1] * x[0],
    ];
    Ok((origin, x, y))
}
fn conic_curve(origin: &[f64], x: &[f64], y: &[f64], a: f64, b: f64) -> Result<Curve> {
    if !(a > 0. && b > 0. && a.is_finite() && b.is_finite()) {
        return Err(refuse("Conic radii must be positive"));
    }
    let endpoints = [[1., 0.], [0., 1.], [-1., 0.], [0., -1.], [1., 0.]];
    let shoulders = [[1., 1.], [-1., 1.], [-1., -1.], [1., -1.]];
    let map = |q: [f64; 2]| {
        (0..origin.len())
            .map(|i| origin[i] + a * q[0] * x[i] + b * q[1] * y[i])
            .collect::<Vec<_>>()
    };
    let mut cps = vec![map(endpoints[0])];
    let mut weights = vec![1.];
    for i in 0..4 {
        cps.push(map(shoulders[i]));
        weights.push(std::f64::consts::FRAC_1_SQRT_2);
        cps.push(map(endpoints[i + 1]));
        weights.push(1.);
    }
    let c = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4., 4.],
        control_points: cps,
        weights,
        periodic: false,
    };
    c.validate()?;
    Ok(c)
}

mod trimmed_curve;
mod chart_units;

fn curve_with_selectors(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    dim: usize,
    scale: f64,
    interior_points: bool,
) -> Result<Curve> {
    let (ty, a) = call(entities, id)?;
    if ty == "LINE" {
        if a.len() != 3 {
            return Err(refuse("LINE argument count mismatch"));
        }
        let p = point(entities, one_ref(&a[1], "LINE point")?, dim, scale)?;
        let d = vector(entities, one_ref(&a[2], "LINE vector")?, dim, scale)?;
        return Curve::from_polyline(vec![
            p.clone(),
            p.iter().zip(d).map(|(x, d)| x + d).collect(),
        ]);
    }
    if matches!(ty, "CIRCLE" | "ELLIPSE") {
        let expected = if ty == "CIRCLE" { 3 } else { 4 };
        if a.len() != expected {
            return Err(refuse(format!("{ty} argument count mismatch")));
        }
        let (o, x, y) = axis2(entities, one_ref(&a[1], "conic placement")?, dim, scale)?;
        let major = number(&a[2], "conic radius")? * if dim == 3 { scale } else { 1. };
        let minor = if ty == "ELLIPSE" {
            number(&a[3], "ellipse minor radius")? * if dim == 3 { scale } else { 1. }
        } else {
            major
        };
        return conic_curve(&o, &x, &y, major, minor);
    }
    if ty == "TRIMMED_CURVE" {
        return trimmed_curve::read(entities, a, dim, scale, interior_points);
    }
    if ty != "B_SPLINE_CURVE_WITH_KNOTS" {
        return Err(refuse(format!(
            "Reachable curve {ty} is typed-refused by the direct native subset"
        )));
    }
    if a.len() != 11 {
        return Err(refuse("B_SPLINE_CURVE_WITH_KNOTS argument count mismatch"));
    }
    let degree = usize_value(&a[1], "curve degree")?;
    let cps = list(&a[2], "curve control points")?
        .iter()
        .map(|v| point(entities, one_ref(v, "curve control point")?, dim, scale))
        .collect::<Result<Vec<_>>>()?;
    let weights = values(&a[7], "curve weights")?;
    let knots = expand(
        &ints(&a[8], "curve multiplicities")?,
        &values(&a[9], "curve knots")?,
    )?;
    let c = Curve {
        degree,
        knots,
        control_points: cps,
        weights,
        periodic: boolean(&a[5], "curve closed flag")?,
    };
    // The assembled model is validated with its identities; skip the
    // per-curve validation duplicate here.
    Ok(c)
}
fn curve(entities: &BTreeMap<usize, Entity>, id: usize, dim: usize, scale: f64) -> Result<Curve> {
    curve_with_selectors(entities, id, dim, scale, false)
}
fn curve_v5(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    dim: usize,
    scale: f64,
    interior_points: bool,
) -> Result<Curve> {
    read_spline_curve(entities, id, dim, scale, interior_points, None)
}
fn read_spline_curve(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    dim: usize,
    scale: f64,
    interior_points: bool,
    set_tolerance: Option<f64>,
) -> Result<Curve> {
    let geometric = set_tolerance.is_some() || interior_points;
    let parts = components(entities, id)?;
    if parts.len() == 1 && !matches!(parts[0].0, "B_SPLINE_CURVE_WITH_KNOTS") {
        return curve_with_selectors(entities, id, dim, scale, interior_points);
    }
    let (degree, cp_values, closed, multiplicities, knot_values, weights) = if parts.len() == 1 {
        let a = parts[0].1;
        if a.len() != 9 {
            return Err(refuse(
                "AP242 B_SPLINE_CURVE_WITH_KNOTS requires nine inherited/explicit attributes",
            ));
        }
        (
            usize_value(&a[1], "curve degree")?,
            &a[2],
            spline_set::closure(&a[4], geometric)?,
            &a[6],
            &a[7],
            None,
        )
    } else {
        let base = component(&parts, "B_SPLINE_CURVE").ok_or_else(|| {
            refuse("RATIONAL_B_SPLINE_CURVE complex lacks B_SPLINE_CURVE component")
        })?;
        let knots = component(&parts, "B_SPLINE_CURVE_WITH_KNOTS")
            .ok_or_else(|| refuse("RATIONAL_B_SPLINE_CURVE complex lacks knot component"))?;
        let rational = component(&parts, "RATIONAL_B_SPLINE_CURVE").ok_or_else(|| {
            refuse("Complex B-spline curve lacks RATIONAL_B_SPLINE_CURVE component")
        })?;
        if base.len() != 5 || knots.len() != 3 || rational.len() != 1 {
            return Err(refuse(
                "Malformed AP242 rational B-spline curve composition",
            ));
        }
        (
            usize_value(&base[0], "curve degree")?,
            &base[1],
            spline_set::closure(&base[3], geometric)?,
            &knots[0],
            &knots[1],
            Some(&rational[0]),
        )
    };
    let cps = list(cp_values, "curve control points")?
        .iter()
        .map(|v| point(entities, one_ref(v, "curve control point")?, dim, scale))
        .collect::<Result<Vec<_>>>()?;
    let weights = match weights {
        Some(weight_data) => values(weight_data, "curve weights")?,
        None => vec![1.; cps.len()],
    };
    if weights.len() != cps.len() {
        return Err(refuse(
            "RATIONAL_B_SPLINE_CURVE weight/control-point count mismatch",
        ));
    }
    let mut c = Curve {
        degree,
        knots: expand(
            &ints(multiplicities, "curve multiplicities")?,
            &values(knot_values, "curve knots")?,
        )?,
        control_points: cps,
        weights,
        periodic: closed,
    };
    if geometric && spline_set::clamped(&c.knots, c.degree) {
        c.periodic = false;
    }
    if interior_points && c.control_points.len() > long_spline::KERNEL_POLES {
        c.periodic = false;
        c = long_spline::thinned(&c)?;
    }
    if interior_points && c.periodic && c.validate().is_err() {
        // Closed in space, but its poles do not repeat: only the active span is the curve.
        c.periodic = false;
        c.validate()?;
        let [a, b] = c.domain();
        c = c.trim(a, b)?;
    }
    c.validate()?;
    if let Some(tol) = set_tolerance && closed && !c.periodic {
        spline_set::check_seam(&c, tol)?;
    }
    Ok(c)
}
fn analytic_surface(
    entities: &BTreeMap<usize, Entity>,
    ty: &str,
    a: &[Value],
    scale: f64,
) -> Result<Surface> {
    analytic_surface_limits(entities, ty, a, scale, [-1e6, 1e6])
}

fn analytic_surface_limits(
    entities: &BTreeMap<usize, Entity>,
    ty: &str,
    a: &[Value],
    scale: f64,
    [v_min,v_max]: [f64;2],
) -> Result<Surface> {
    let expected = if matches!(ty, "TOROIDAL_SURFACE" | "CONICAL_SURFACE") {
        4
    } else {
        3
    };
    if a.len() != expected {
        return Err(refuse(format!("{ty} argument count mismatch")));
    }
    let (o, x, y) = axis2(
        entities,
        one_ref(&a[1], "analytic surface placement")?,
        3,
        scale,
    )?;
    let z = [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ];
    let radius = number(&a[2], "analytic surface radius")? * scale;
    // ISO 10303-42 conical_surface WR1 permits the origin at the apex.
    if !radius.is_finite() || radius < 0. || (radius==0. && ty!="CONICAL_SURFACE") {
        return Err(refuse("Analytic surface radius must be positive except at a cone apex"));
    }
    let angles = [
        0.,
        std::f64::consts::FRAC_PI_4,
        std::f64::consts::FRAC_PI_2,
        3. * std::f64::consts::FRAC_PI_4,
        std::f64::consts::PI,
        5. * std::f64::consts::FRAC_PI_4,
        3. * std::f64::consts::FRAC_PI_2,
        7. * std::f64::consts::FRAC_PI_4,
        std::f64::consts::TAU,
    ];
    let wu = [
        1.,
        std::f64::consts::FRAC_1_SQRT_2,
        1.,
        std::f64::consts::FRAC_1_SQRT_2,
        1.,
        std::f64::consts::FRAC_1_SQRT_2,
        1.,
        std::f64::consts::FRAC_1_SQRT_2,
        1.,
    ];
    let ku = vec![
        0.,
        0.,
        0.,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::FRAC_PI_2,
        std::f64::consts::PI,
        std::f64::consts::PI,
        3. * std::f64::consts::FRAC_PI_2,
        3. * std::f64::consts::FRAC_PI_2,
        std::f64::consts::TAU,
        std::f64::consts::TAU,
        std::f64::consts::TAU,
    ];
    let semi = if ty == "CONICAL_SURFACE" {
        number(&a[3], "cone semi-angle")?
    } else {
        0.
    };
    let (v_angles, wv, kv) = if matches!(ty, "SPHERICAL_SURFACE") {
        (
            vec![
                -std::f64::consts::FRAC_PI_2,
                -std::f64::consts::FRAC_PI_4,
                0.,
                std::f64::consts::FRAC_PI_4,
                std::f64::consts::FRAC_PI_2,
            ],
            vec![
                1.,
                std::f64::consts::FRAC_1_SQRT_2,
                1.,
                std::f64::consts::FRAC_1_SQRT_2,
                1.,
            ],
            vec![
                -std::f64::consts::FRAC_PI_2,
                -std::f64::consts::FRAC_PI_2,
                -std::f64::consts::FRAC_PI_2,
                0.,
                0.,
                std::f64::consts::FRAC_PI_2,
                std::f64::consts::FRAC_PI_2,
                std::f64::consts::FRAC_PI_2,
            ],
        )
    } else if ty == "TOROIDAL_SURFACE" {
        (angles.to_vec(), wu.to_vec(), ku.clone())
    } else {
        // A cone chart parameterized over both signs of v is a double cone
        // with a singular apex inside the span. Restrict the chart to the
        // single nappe from its apex so the apex is a collapsed boundary and
        // the net stays regular on the open domain.
        let low = if ty == "CONICAL_SURFACE" {
            let slope = semi.tan();
            // A tip that rounding left just above the apex is the apex.
            const TIP_MM: f64 = 1e-6;
            if slope.abs() > 1e-12 && v_min <= -radius / slope + TIP_MM { -radius / slope } else { v_min }
        } else {
            v_min
        };
        (vec![low, v_max], vec![1., 1.], vec![low, low, v_max, v_max])
    };
    let minor = if ty == "TOROIDAL_SURFACE" {
        let r = number(&a[3], "torus minor radius")? * scale;
        if !(r > 0. && r < radius) {
            return Err(refuse("TOROIDAL_SURFACE requires 0 < minor < major"));
        }
        r
    } else {
        radius
    };
    let mut cps = Vec::new();
    let mut weights = Vec::new();
    // A rational quadrant's shoulder is the intersection of its two
    // endpoint tangents. Store the signed cardinal coordinates directly.
    // sin(2*pi) leaves a visible gap on large parts and cos(pi/2) fails
    // exact pole collapse. Both prevent a homogeneous seam certificate.
    const QUADRANTS: [(f64, f64); 9] = [
        (1., 0.), (1., 1.), (0., 1.), (-1., 1.), (-1., 0.),
        (-1., -1.), (0., -1.), (1., -1.), (1., 0.),
    ];
    for (iu, (u0, u1)) in QUADRANTS.into_iter().enumerate() {
        let radial = [
            x[0] * u0 + y[0] * u1,
            x[1] * u0 + y[1] * u1,
            x[2] * u0 + y[2] * u1,
        ];
        let mut row = Vec::new();
        let mut wr = Vec::new();
        for (iv, &v) in v_angles.iter().enumerate() {
            let (radial_distance, height) = match ty {
                "CYLINDRICAL_SURFACE" => (radius, v),
                "CONICAL_SURFACE" => (radius + v * semi.tan(), v),
                "SPHERICAL_SURFACE" => {
                    let (a, b) = QUADRANTS[(iv + 6) % 8];
                    (radius * a, radius * b)
                }
                "TOROIDAL_SURFACE" => {
                    let (a, b) = QUADRANTS[iv];
                    (radius + minor * a, minor * b)
                }
                _ => return Err(refuse("Unsupported analytic surface")),
            };
            row.push(
                (0..3)
                    .map(|j| o[j] + radial_distance * radial[j] + height * z[j])
                    .collect(),
            );
            wr.push(wu[iu] * wv[iv]);
        }
        cps.push(row);
        weights.push(wr);
    }
    // Full rational circles are clamped at an explicit seam. Periodic lifts
    // remain carried by CoedgeTrim; marking this net periodic would require
    // repeating `degree` control rows and would change the STEP angle domain.
    let s = Surface {
        degree_u: 2,
        degree_v: if v_angles.len() > 2 { 2 } else { 1 },
        knots_u: ku,
        knots_v: kv,
        control_points: cps,
        weights,
        periodic_u: false,
        periodic_v: false,
    };
    s.validate()?;
    Ok(s)
}
fn surface(entities: &BTreeMap<usize, Entity>, id: usize, scale: f64) -> Result<Surface> {
    let (ty, a) = call(entities, id)?;
    if ty == "PLANE" {
        if a.len() != 2 {
            return Err(refuse("PLANE argument count mismatch"));
        }
        let (o, x, y) = axis2(entities, one_ref(&a[1], "PLANE placement")?, 3, scale)?;
        let p = |u: f64, v: f64| {
            (0..3)
                .map(|i| o[i] + u * x[i] + v * y[i])
                .collect::<Vec<_>>()
        };
        const LIMIT: f64 = 1e6;
        let s = Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![-LIMIT, -LIMIT, LIMIT, LIMIT],
            knots_v: vec![-LIMIT, -LIMIT, LIMIT, LIMIT],
            control_points: vec![
                vec![p(-LIMIT, -LIMIT), p(-LIMIT, LIMIT)],
                vec![p(LIMIT, -LIMIT), p(LIMIT, LIMIT)],
            ],
            weights: vec![vec![1., 1.], vec![1., 1.]],
            periodic_u: false,
            periodic_v: false,
        };
        s.validate()?;
        return Ok(s);
    }
    if matches!(
        ty,
        "CYLINDRICAL_SURFACE" | "CONICAL_SURFACE" | "SPHERICAL_SURFACE" | "TOROIDAL_SURFACE"
    ) {
        return Err(refuse(format!(
            "{ty} periodic/angular parameterization is available only in step-interchange/4"
        )));
    }
    if ty != "B_SPLINE_SURFACE_WITH_KNOTS" {
        return Err(refuse(format!(
            "Reachable surface {ty} is typed-refused by the direct native subset"
        )));
    }
    if a.len() != 16 {
        return Err(refuse(
            "B_SPLINE_SURFACE_WITH_KNOTS argument count mismatch",
        ));
    }
    let rows = list(&a[3], "surface control net")?;
    let cps = rows
        .iter()
        .map(|row| {
            list(row, "surface control row")?
                .iter()
                .map(|v| point(entities, one_ref(v, "surface control point")?, 3, scale))
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    let flat = values(&a[10], "surface weights")?;
    let nu = cps.len();
    let nv = cps.first().map_or(0, Vec::len);
    if nu == 0 || nv == 0 || cps.iter().any(|r| r.len() != nv) || flat.len() != nu * nv {
        return Err(refuse("Surface control/weight shape mismatch"));
    }
    let weights = flat.chunks(nv).map(|r| r.to_vec()).collect();
    let s = Surface {
        degree_u: usize_value(&a[1], "surface U degree")?,
        degree_v: usize_value(&a[2], "surface V degree")?,
        knots_u: expand(
            &ints(&a[11], "surface U multiplicities")?,
            &values(&a[13], "surface U knots")?,
        )?,
        knots_v: expand(
            &ints(&a[12], "surface V multiplicities")?,
            &values(&a[14], "surface V knots")?,
        )?,
        control_points: cps,
        weights,
        periodic_u: boolean(&a[6], "surface U closed flag")?,
        periodic_v: boolean(&a[7], "surface V closed flag")?,
    };
    s.validate()?;
    Ok(s)
}
fn surface_v4(entities: &BTreeMap<usize, Entity>, id: usize, scale: f64) -> Result<Surface> {
    let (ty, a) = call(entities, id)?;
    if matches!(
        ty,
        "CYLINDRICAL_SURFACE" | "CONICAL_SURFACE" | "SPHERICAL_SURFACE" | "TOROIDAL_SURFACE"
    ) {
        analytic_surface(entities, ty, a, scale)
    } else {
        surface(entities, id, scale)
    }
}
fn implicit_surface_knots(form: &str, degree: usize, control_count: usize) -> Result<Vec<f64>> {
    let length = control_count
        .checked_add(degree)
        .and_then(|value| value.checked_add(1))
        .ok_or_else(|| refuse("Implicit B-spline knot count overflow"))?;
    match form {
        // ISO 10303-42 uniform_surface: every distinct knot has multiplicity
        // one. The other two forms are clamped; quasi-uniform additionally
        // admits multiple uniformly spaced interior spans.
        "UNIFORM_SURFACE" => Ok((0..length).map(|value| value as f64).collect()),
        "QUASI_UNIFORM_SURFACE" | "BEZIER_SURFACE" => {
            if control_count <= degree {
                return Err(refuse(
                    "Clamped implicit B-spline has more degrees than control spans",
                ));
            }
            if form == "BEZIER_SURFACE" && control_count != degree + 1 {
                return Err(refuse(
                    "BEZIER_SURFACE requires exactly degree+1 control points per axis",
                ));
            }
            let interior = control_count - degree - 1;
            let end = control_count - degree;
            let mut knots = Vec::with_capacity(length);
            knots.extend(std::iter::repeat_n(0., degree + 1));
            knots.extend((1..=interior).map(|value| value as f64));
            knots.extend(std::iter::repeat_n(end as f64, degree + 1));
            Ok(knots)
        }
        _ => Err(refuse("Unknown implicit B-spline surface knot form")),
    }
}

fn surface_v5(entities: &BTreeMap<usize, Entity>, id: usize, scale: f64) -> Result<Surface> {
    read_spline_surface(entities, id, scale, None, false)
}
fn read_spline_surface(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    scale: f64,
    set_tolerance: Option<f64>,
    retained: bool,
) -> Result<Surface> {
    let geometric = set_tolerance.is_some() || retained;
    let parts = components(entities, id)?;
    if let [(kind, args)] = parts.as_slice() && swept::is_swept(kind) {
        return swept::Swept::read(entities, kind, args, scale)?.whole();
    }
    let knot_forms = [
        "B_SPLINE_SURFACE_WITH_KNOTS",
        "UNIFORM_SURFACE",
        "QUASI_UNIFORM_SURFACE",
        "BEZIER_SURFACE",
    ];
    let selected = knot_forms
        .iter()
        .filter(|name| component(&parts, name).is_some())
        .collect::<Vec<_>>();
    if selected.is_empty() {
        if parts.len() == 1 {
            return surface_v4(entities, id, scale);
        }
        return Err(refuse(
            "B-spline surface complex lacks an explicit or implicit knot form",
        ));
    }
    if selected.len() != 1 {
        return Err(refuse(
            "B-spline surface declares multiple mutually exclusive knot forms",
        ));
    }
    let form = *selected[0];
    let explicit_simple = parts.len() == 1 && form == "B_SPLINE_SURFACE_WITH_KNOTS";
    let base = if explicit_simple {
        parts[0].1
    } else {
        component(&parts, "B_SPLINE_SURFACE").ok_or_else(|| {
            refuse(format!(
                "{form} complex requires a B_SPLINE_SURFACE component"
            ))
        })?
    };
    let (du, dv, net, pu, pv) = if explicit_simple {
        if base.len() != 13 {
            return Err(refuse(
                "AP242 B_SPLINE_SURFACE_WITH_KNOTS requires thirteen inherited/explicit attributes",
            ));
        }
        (
            usize_value(&base[1], "surface U degree")?,
            usize_value(&base[2], "surface V degree")?,
            &base[3],
            spline_set::closure(&base[5], geometric)?,
            spline_set::closure(&base[6], geometric)?,
        )
    } else {
        if base.len() != 7 {
            return Err(refuse("Malformed AP242 B_SPLINE_SURFACE component"));
        }
        (
            usize_value(&base[0], "surface U degree")?,
            usize_value(&base[1], "surface V degree")?,
            &base[2],
            spline_set::closure(&base[4], geometric)?,
            spline_set::closure(&base[5], geometric)?,
        )
    };
    let cps = list(net, "surface control net")?
        .iter()
        .map(|row| {
            list(row, "surface control row")?
                .iter()
                .map(|v| point(entities, one_ref(v, "surface control point")?, 3, scale))
                .collect::<Result<Vec<_>>>()
        })
        .collect::<Result<Vec<_>>>()?;
    let nu = cps.len();
    let nv = cps.first().map_or(0, Vec::len);
    if nu == 0 || nv == 0 || cps.iter().any(|row| row.len() != nv) {
        return Err(refuse("Surface control net is empty or ragged"));
    }
    let weight_value = component(&parts, "RATIONAL_B_SPLINE_SURFACE");
    let weights = if let Some(value) = weight_value {
        if value.len() != 1 {
            return Err(refuse("Malformed RATIONAL_B_SPLINE_SURFACE component"));
        }
        let rows = list(&value[0], "surface weights")?;
        if rows.len() != nu {
            return Err(refuse(
                "RATIONAL_B_SPLINE_SURFACE weight row count mismatch",
            ));
        }
        rows.iter()
            .map(|row| values(row, "surface weight row"))
            .collect::<Result<Vec<_>>>()?
    } else {
        vec![vec![1.; nv]; nu]
    };
    if weights.iter().any(|row| row.len() != nv) {
        return Err(refuse(
            "RATIONAL_B_SPLINE_SURFACE weight/control-net shape mismatch",
        ));
    }
    let (knots_u, knots_v) = if form == "B_SPLINE_SURFACE_WITH_KNOTS" {
        let knots = component(&parts, form)
            .ok_or_else(|| refuse("Malformed B_SPLINE_SURFACE_WITH_KNOTS component"))?;
        let offset = if explicit_simple { 8 } else { 0 };
        if knots.len() != offset + 5 {
            return Err(refuse("Malformed B_SPLINE_SURFACE_WITH_KNOTS component"));
        }
        (
            expand(
                &ints(&knots[offset], "surface U multiplicities")?,
                &values(&knots[offset + 2], "surface U knots")?,
            )?,
            expand(
                &ints(&knots[offset + 1], "surface V multiplicities")?,
                &values(&knots[offset + 3], "surface V knots")?,
            )?,
        )
    } else {
        (
            implicit_surface_knots(form, du, nu)?,
            implicit_surface_knots(form, dv, nv)?,
        )
    };
    let mut s = Surface {
        degree_u: du,
        degree_v: dv,
        knots_u,
        knots_v,
        control_points: cps,
        weights,
        periodic_u: pu,
        periodic_v: pv,
    };
    if geometric {
        if spline_set::clamped(&s.knots_u, du) { s.periodic_u = false; }
        if spline_set::clamped(&s.knots_v, dv) { s.periodic_v = false; }
    }
    if retained && (s.periodic_u || s.periodic_v) && s.validate().is_err() {
        // Closed in space, but its poles do not repeat: only the active span is the surface.
        (s.periodic_u, s.periodic_v) = (false, false);
        s.validate()?;
        s = s.trim([s.knots_u[du], s.knots_u[nu], s.knots_v[dv], s.knots_v[nv]])?;
    }
    if retained {
        spline_set::close_rounded_seams(&mut s);
    }
    s.validate()?;
    if let Some(tol) = set_tolerance {
        spline_set::check_seams(&s, pu && !s.periodic_u, pv && !s.periodic_v, tol)?;
    }
    Ok(s)
}

mod units;
mod swept;
mod weld;
mod sphere_frame;
mod edge_refit;
mod long_spline;
mod polar_seam;
mod single_sheet;
mod spline_poles;
pub(crate) use units::unit_scale;
use units::{coarse_uncertainty_mm, length_scale, uncertainty_mm};

pub(crate) fn mesh_context(
    entities: &BTreeMap<usize, Entity>,
    linked: &BTreeSet<usize>,
) -> Result<(f64, Option<f64>)> {
    Ok((
        length_scale(entities, linked, false)?,
        units::context_uncertainty_mm(entities, linked, false)?,
    ))
}

mod exchange_structure;
use exchange_structure::{data_payload, validate_exchange_structure};

fn rigid_frame(entities: &BTreeMap<usize, Entity>, id: usize, scale: f64) -> Result<[[f64; 4]; 4]> {
    let (o, x, y) = axis2(entities, id, 3, scale)?;
    let z = [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ];
    Ok([
        [x[0], y[0], z[0], o[0]],
        [x[1], y[1], z[1], o[1]],
        [x[2], y[2], z[2], o[2]],
        [0., 0., 0., 1.],
    ])
}
pub(crate) const IDENTITY_PLACEMENT: [[f64; 4]; 4] =
    [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]];
pub(crate) fn mul(a: [[f64; 4]; 4], b: [[f64; 4]; 4]) -> [[f64; 4]; 4] {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..4).map(|k| a[i][k] * b[k][j]).sum()))
}
pub(crate) fn inverse_rigid(m: [[f64; 4]; 4]) -> [[f64; 4]; 4] {
    let mut r = [[0.; 4]; 4];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = m[j][i]
        }
        r[i][3] = -(0..3).map(|j| r[i][j] * m[j][3]).sum::<f64>();
    }
    r[3][3] = 1.;
    r
}
pub(crate) use brep_core::transform::is_proper_rigid_placement;

pub(crate) fn orthogonal_placement_scales(mut matrix: [[f64; 4]; 4]) -> Option<[f64; 3]> {
    let scales = [0, 1, 2].map(|column| {
        matrix[0][column].hypot(matrix[1][column]).hypot(matrix[2][column])
    });
    let determinant = scales[0] * scales[1] * scales[2];
    if !determinant.is_finite() || determinant <= 1e-14 {
        return None;
    }
    for row in &mut matrix[..3] {
        for (entry, scale) in row.iter_mut().zip(scales) {
            *entry /= scale;
        }
    }
    if is_proper_rigid_placement(matrix) {
        return Some(scales);
    }
    // Test a left-handed frame by flipping its last axis for validation only.
    for row in &mut matrix[..3] {
        row[2] = -row[2];
    }
    is_proper_rigid_placement(matrix).then_some(scales)
}

fn cartesian_operator_3d(
    entities: &BTreeMap<usize, Entity>,
    args: &[Value],
    scale: f64,
) -> Result<[[f64; 4]; 4]> {
    let offset = match args.len() {
        6 => 0,
        8 => 2,
        _ => {
            return Err(refuse(
                "CARTESIAN_TRANSFORMATION_OPERATOR_3D inherited/explicit attribute count mismatch",
            ));
        }
    };
    let factor = if matches!(args[4 + offset], Value::Omitted) {
        1.
    } else {
        number(&args[4 + offset], "transformation scale")?
    };
    if (factor - 1.).abs() > 1e-12 {
        return Err(refuse(
            "Non-rigid CARTESIAN_TRANSFORMATION_OPERATOR_3D scale is refused",
        ));
    }
    let axis = |index: usize, default: Vec<f64>| -> Result<Vec<f64>> {
        if matches!(args[index], Value::Omitted) {
            Ok(default)
        } else {
            direction(entities, one_ref(&args[index], "transformation axis")?, 3)
        }
    };
    let x = axis(1 + offset, vec![1., 0., 0.])?;
    let y = axis(2 + offset, vec![0., 1., 0.])?;
    let z = axis(5 + offset, vec![0., 0., 1.])?;
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let cross = [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ];
    if dot(&x, &y).abs() > 1e-10
        || dot(&x, &z).abs() > 1e-10
        || dot(&y, &z).abs() > 1e-10
        || cross
            .iter()
            .zip(&z)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f64>()
            .sqrt()
            > 1e-10
    {
        return Err(refuse(
            "CARTESIAN_TRANSFORMATION_OPERATOR_3D axes are non-rigid or reflected",
        ));
    }
    let o = point(
        entities,
        one_ref(&args[3 + offset], "transformation local origin")?,
        3,
        scale,
    )?;
    Ok([
        [x[0], y[0], z[0], o[0]],
        [x[1], y[1], z[1], o[1]],
        [x[2], y[2], z[2], o[2]],
        [0., 0., 0., 1.],
    ])
}
fn placement_determinant(m: [[f64; 4]; 4]) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

fn cartesian_operator_affine(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    scale: f64,
    general: bool,
) -> Result<[[f64; 4]; 4]> {
    let parts = components(entities, id)?;
    let base = component(&parts, "CARTESIAN_TRANSFORMATION_OPERATOR")
        .ok_or_else(|| refuse("Affine complex lacks CARTESIAN_TRANSFORMATION_OPERATOR"))?;
    let spatial = component(&parts, "CARTESIAN_TRANSFORMATION_OPERATOR_3D")
        .ok_or_else(|| refuse("Affine complex lacks CARTESIAN_TRANSFORMATION_OPERATOR_3D"))?;
    let nonuniform = component(&parts, "CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM")
        .ok_or_else(|| {
            refuse("Affine complex lacks CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM")
        })?;
    if !matches!(base.len(), 4 | 5) || spatial.len() != 1 || nonuniform.len() != 2 {
        return Err(refuse(
            "Malformed CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM complex",
        ));
    }
    let axis = |value: &Value, default: Vec<f64>| -> Result<Vec<f64>> {
        if matches!(value, Value::Omitted) {
            Ok(default)
        } else {
            direction(entities, one_ref(value, "affine transformation axis")?, 3)
        }
    };
    let offset = base.len() - 4;
    let x = axis(&base[offset], vec![1., 0., 0.])?;
    let y = axis(&base[offset + 1], vec![0., 1., 0.])?;
    let z = axis(&spatial[0], vec![0., 0., 1.])?;
    let origin = point(
        entities,
        one_ref(&base[offset + 2], "affine transformation origin")?,
        3,
        scale,
    )?;
    if !general {
        let dot = |a: &[f64], b: &[f64]| {
            a.iter()
                .zip(b)
                .map(|(left, right)| left * right)
                .sum::<f64>()
        };
        let cross = [
            x[1] * y[2] - x[2] * y[1],
            x[2] * y[0] - x[0] * y[2],
            x[0] * y[1] - x[1] * y[0],
        ];
        if dot(&x, &y).abs() > 1e-10
            || dot(&x, &z).abs() > 1e-10
            || dot(&y, &z).abs() > 1e-10
            || cross
                .iter()
                .zip(&z)
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<f64>()
                .sqrt()
                > 1e-10
        {
            return Err(refuse(
                "Affine transformation axes are non-orthogonal or reflected",
            ));
        }
    }
    let scales = [
        if matches!(base[offset + 3], Value::Omitted) {
            1.
        } else {
            number(&base[offset + 3], "scale")?
        },
        if matches!(nonuniform[0], Value::Omitted) {
            1.
        } else {
            number(&nonuniform[0], "scale2")?
        },
        if matches!(nonuniform[1], Value::Omitted) {
            1.
        } else {
            number(&nonuniform[1], "scale3")?
        },
    ];
    if scales
        .iter()
        .any(|value| (!general && *value <= 0.) || *value == 0. || !value.is_finite())
    {
        return Err(refuse(if general {
            "Affine scales must be finite and nonzero"
        } else {
            "Affine scales must be finite and positive"
        }));
    }
    let m = [
        [
            x[0] * scales[0],
            y[0] * scales[1],
            z[0] * scales[2],
            origin[0],
        ],
        [
            x[1] * scales[0],
            y[1] * scales[1],
            z[1] * scales[2],
            origin[1],
        ],
        [
            x[2] * scales[0],
            y[2] * scales[1],
            z[2] * scales[2],
            origin[2],
        ],
        [0., 0., 0., 1.],
    ];
    let determinant = placement_determinant(m);
    if !determinant.is_finite() || determinant.abs() <= 1e-14 {
        return Err(refuse("Affine transformation is singular"));
    }
    Ok(m)
}
fn reachable_transform(
    entities: &BTreeMap<usize, Entity>,
    linked: &BTreeSet<usize>,
    scale: f64,
    strict: bool,
) -> Result<Option<[[f64; 4]; 4]>> {
    let mut transforms = Vec::new();
    for id in linked {
        let (ty, a) = call(entities, *id)?;
        if ty == "CARTESIAN_TRANSFORMATION_OPERATOR_3D" && strict {
            transforms.push(cartesian_operator_3d(entities, a, scale)?);
            continue;
        }
        if ty.starts_with("CARTESIAN_TRANSFORMATION_OPERATOR") {
            return Err(refuse(
                "Reachable generic transform is refused: reflection/nonuniform/singular transforms are outside /3",
            ));
        }
        if ty == "ITEM_DEFINED_TRANSFORMATION" {
            if a.len() != 4 {
                return Err(refuse(
                    "ITEM_DEFINED_TRANSFORMATION argument count mismatch",
                ));
            }
            let from = rigid_frame(entities, one_ref(&a[2], "transformation source")?, scale)?;
            let to = rigid_frame(entities, one_ref(&a[3], "transformation target")?, scale)?;
            transforms.push(mul(to, inverse_rigid(from)));
            if transforms.len() > 32 {
                return Err(refuse("Nested rigid transformation depth exceeds 32"));
            }
        }
    }
    if transforms.is_empty() {
        return Ok(None);
    }
    if strict && transforms.len() != 1 {
        return Err(refuse(
            "Ambiguous STEP placement: selected representation reaches multiple transforms",
        ));
    }
    let mut total = [
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ];
    for t in transforms {
        total = mul(t, total);
    }
    Ok(Some(total))
}

mod bounded;

mod direct_curves;
pub use direct_curves::direct_edge_pcurve;
pub(crate) use direct_curves::direct_bounded_curve;

struct DirectBuilder<'a> {
    angle: f64,
    entities: &'a BTreeMap<usize, Entity>,
    scale: f64,
    tolerance_mm: f64,
    analytic_surfaces: bool,
    ap242_composition: bool,
    allow_degenerate: bool,
    whole_domain_proofs: bool,
    interior_point_selectors: bool,
    allow_open_shells: bool,
    preserve_authored_charts: bool,
    /// Rebuild a single inconsistent ordinary pcurve from its 3D edge.
    repair_pcurves: bool,
    vertices: Vec<Vertex>,
    vertex_map: BTreeMap<usize, usize>,
    edges: Vec<Edge>,
    edge_map: BTreeMap<usize, usize>,
    /// Edges without an authored UV curve. Their trims are rebuilt within the
    /// tolerance of the file, so a later check has to use the same tolerance.
    rebuilt_trims: BTreeSet<usize>,
    /// Oriented world curve and degenerate flag of an EDGE_CURVE, reused by
    /// every additional coedge use of the same edge.
    world_curve_cache: BTreeMap<usize, (Curve, bool)>,
    /// Built 2D pcurve reused by every coedge use of the same pcurve entity.
    pcurve_cache: BTreeMap<usize, Curve>,
    seam_use: BTreeMap<(usize, usize), usize>,
    pcurve_use: BTreeMap<(usize, usize), BTreeSet<usize>>,
    trim_repairs: Vec<crate::TrimRepair>,
    remaining_trim_work: usize,
    curve_bounded_used: BTreeSet<usize>,
    /// Present when the file misses its declared accuracy, so that its edges and vertices
    /// are checked against the faces around them.
    neighbours: Option<edge_refit::Neighbours>,
    periodic_certificates: BTreeMap<usize, bool>,
    loops: Vec<Loop>,
    loop_entity: Vec<usize>,
    faces: Vec<Face>,
    face_entity: Vec<usize>,
    /// Shell-side orientation of each built face. A mirrored closed surface
    /// already carries the face orientation, so no second flip is recorded.
    face_use_reversed: Vec<bool>,
    shells: Vec<Shell>,
    shell_entity: Vec<usize>,
    bodies: Vec<Body>,
    body_entity: Vec<usize>,
}
/// Loops of one face before the outer one is settled.
struct FaceBounds {
    outer: Option<usize>,
    holes: Vec<usize>,
    whole_sphere: bool,
    /// A bound was a single point, typically the tip of a cone.
    apex: bool,
}
impl<'a> DirectBuilder<'a> {
    fn vertex(&mut self, id: usize) -> Result<usize> {
        if let Some(v) = self.vertex_map.get(&id) {
            return Ok(*v);
        }
        let (ty, a) = call(self.entities, id)?;
        if ty != "VERTEX_POINT" || a.len() != 2 {
            return Err(refuse("EDGE_CURVE vertex is not VERTEX_POINT"));
        }
        let p = point3(
            self.entities,
            one_ref(&a[1], "VERTEX_POINT geometry")?,
            self.scale,
        )?;
        let p = self.settled_vertex(id, p)?;
        let index = self.vertices.len();
        self.vertices.push(Vertex { point: p });
        self.vertex_map.insert(id, index);
        Ok(index)
    }
    fn edge(
        &mut self,
        id: usize,
        surface_id: usize,
        reversed: bool,
        surface: &Surface,
    ) -> Result<(usize, Curve)> {
        let (ty, a) = call(self.entities, id)?;
        if ty != "EDGE_CURVE" || a.len() != 5 {
            return Err(refuse("ORIENTED_EDGE target is not EDGE_CURVE"));
        }
        let same_sense = boolean(&a[4], "EDGE_CURVE same_sense")?;
        let va = self.vertex(one_ref(&a[1], "EDGE_CURVE start")?)?;
        let vb = self.vertex(one_ref(&a[2], "EDGE_CURVE end")?)?;
        let geometry = one_ref(&a[3], "EDGE_CURVE geometry")?;
        let direct = self.ap242_composition
            && components(self.entities, geometry)?
                .iter()
                .any(|(kind, _)| matches!(*kind, "LINE" | "CIRCLE" | "ELLIPSE" | "B_SPLINE_CURVE_WITH_KNOTS"));
        let (gty, ga) = if direct {
            ("", &[][..])
        } else {
            call(self.entities, geometry)?
        };
        if !direct && gty != "SURFACE_CURVE" && gty != "SEAM_CURVE" {
            return Err(refuse("EDGE_CURVE must use SURFACE_CURVE or SEAM_CURVE"));
        }
        let (curve_3d, associations) = if direct {
            (geometry, None)
        } else {
        if ga.len() < 3 {
            return Err(refuse("SURFACE_CURVE argument count mismatch"));
        }
            (one_ref(&ga[1], "SURFACE_CURVE 3D curve")?, Some(&ga[2]))
        };
        self.curve_bounded_used.insert(curve_3d);
        let start = self.vertices[va].point;
        let end = self.vertices[vb].point;
        let analytic_kind = if self.ap242_composition {
            components(self.entities, curve_3d)?.iter().find_map(|(k,_)|matches!(*k,"LINE"|"CIRCLE"|"ELLIPSE").then_some(*k))
        } else { None };
        let bounded_line = analytic_kind == Some("LINE");
        let circle = analytic_kind == Some("CIRCLE");
        let points = if same_sense { [start,end] } else { [end,start] };
        // An EDGE_CURVE is revisited once per coedge use; its oriented world
        // curve, endpoint agreement and degenerate flag depend only on
        // edge-level data, so they are computed once and reused.
        let (c3, degenerate) = if let Some((cached, degenerate)) = self.world_curve_cache.get(&id) {
            (cached.clone(), *degenerate)
        } else {
            let built = if direct || bounded_line {
                direct_bounded_curve(
                    self.entities,
                    curve_3d,
                    &start,
                    &end,
                    va == vb,
                    same_sense,
                    self.scale,
                    if direct {
                        self.edge_reach()
                    } else if self.interior_point_selectors {
                        self.tolerance_mm
                    } else {
                        0.
                    },
                )
                .map_err(|e| refuse(format!("EDGE_CURVE #{id} on surface #{surface_id}: {}", e.message)))?
            } else if self.ap242_composition {
                curve_v5(
                    self.entities,
                    curve_3d,
                    3,
                    self.scale,
                    self.interior_point_selectors,
                )?
            } else {
                curve(self.entities, curve_3d, 3, self.scale)?
            };
            if direct && long_spline::is_long(self.entities, curve_3d)? {
                self.note_refit(id, "refitEdge");
            }
            let built = if direct && self.neighbours.is_some() { self.settled_edge(id, built, [start, end])? } else { built };
            let mut c3 = if !direct && circle && va != vb {
                angular_edges::arc(self.entities, curve_3d, self.scale, points, &built)?
            } else { built };
            if !direct && !same_sense && !bounded_line {
                c3 = c3.reverse()?;
            }
            if direct && va == vb {
                c3 = spline_set::closed_ring(c3)?;
            }
            let curve_domain = c3.domain();
            let curve_start = c3.evaluate(curve_domain[0])?.point;
            let curve_end = c3.evaluate(curve_domain[1])?.point;
            let endpoint_error = |point: &[f64], vertex: &Vertex| {
                point
                    .iter()
                    .zip(vertex.point)
                    .map(|(left, right)| (left - right) * (left - right))
                    .sum::<f64>()
                    .sqrt()
            };
            // An imported part keeps the accuracy of its source when it is written and read again.
            let near = if direct || self.interior_point_selectors { self.tolerance_mm.clamp(1e-7, 1e-2) * (1. + 1e-9) } else { 1e-7 };
            let miss = endpoint_error(&curve_start, &self.vertices[va]).max(endpoint_error(&curve_end, &self.vertices[vb]));
            if miss > near {
                return Err(refuse(format!(
                    "{VERTEX_MISS}: #{id} misses its vertex by {miss:e} mm",
                )));
            }
            // A closed edge may share its endpoint vertex while tracing a full
            // nonconstant curve. Only a constant control hull is a pole edge.
            let pole = self.vertices[va].point;
            let degenerate = va == vb
                && c3
                    .control_points
                    .iter()
                    .all(|point| point.len() == 3 && point.iter().zip(pole).all(|(a, b)| *a == b));
            self.world_curve_cache.insert(id, (c3.clone(), degenerate));
            (c3, degenerate)
        };
        // Pcurve uses are per coedge; the export shares identical pcurve
        // entities and matching_pcurves caches the construction.
        let usage=parameter_edges::Use {
            points,
            line: bounded_line,
            ellipse: (analytic_kind==Some("ELLIPSE") && va==vb).then_some(curve_3d),
            circle,
            reversed,
        };
        let mut matching = associations
            .map(|value| self.matching_pcurves(value, surface_id,usage))
            .transpose()?
            .unwrap_or_default();
        if !direct && !same_sense {
            for pc in &mut matching {
                *pc = pc.reverse()?;
            }
        }
        let require_exact = if degenerate && self.interior_point_selectors {
            if let Some(&periodic) = self.periodic_certificates.get(&surface_id) {
                !periodic
            } else {
                let periodic = certify_periodic_surface(surface)?.is_some();
                self.periodic_certificates.insert(surface_id, periodic);
                !periodic
            }
        } else {
            false
        };
        let pc = if direct {
            // The forward pullback already certifies the complete world
            // curve; the opposite coedge traversal is its exact reversal.
            // Reversing the admitted pcurve avoids a second full proof for
            // the same EDGE_CURVE/surface pair.
            self.proven_trim(id, surface)
                .map_or_else(|| direct_edge_pcurve(&c3, surface, false, self.tolerance_mm), Ok)
                .and_then(|pcurve| if reversed { pcurve.reverse() } else { Ok(pcurve) })
        } else {
            let edge_use = pcurve_binding::EdgeUse { world: &c3, surface, reversed, degenerate };
            self.select_pcurve((id, surface_id), gty, matching, edge_use, require_exact)
        }
            .map_err(|e| refuse(format!("EDGE_CURVE #{id} on surface #{surface_id}: {}", e.message)))?;
        if degenerate && !self.allow_degenerate {
            return Err(refuse(
                "Pole/degenerate edges are typed-refused before STEP /6",
            ));
        }
        if degenerate {
            let pole = self.vertices[va].point;
            if c3.control_points.iter().any(|point| {
                point.len() != 3 || point.iter().zip(pole).any(|(a, b)| (*a - b).abs() > 1e-9)
            }) {
                return Err(refuse(
                    "Degenerate EDGE_CURVE geometry is not identically its pole vertex",
                ));
            }
        }
        let index = if let Some(index) = self.edge_map.get(&id) {
            let prior = &self.edges[*index];
            if prior.vertices != [va, vb] {
                return Err(refuse("Shared EDGE_CURVE has inconsistent vertices"));
            }
            *index
        } else {
            let index = self.edges.len();
            self.edges.push(Edge {
                degenerate,
                vertices: [va, vb],
                curve: c3,
            });
            self.edge_map.insert(id, index);
            index
        };
        if direct {
            self.rebuilt_trims.insert(index);
        }
        Ok((index, pc))
    }
    fn loop_(&mut self, id: usize, surface_id: usize, surface: &Surface) -> Result<usize> {
        let (ty, a) = call(self.entities, id)?;
        if ty != "EDGE_LOOP" || a.len() != 2 {
            return Err(refuse("FACE_BOUND target is not EDGE_LOOP"));
        }
        let mut coedges = Vec::new();
        for oriented in list(&a[1], "EDGE_LOOP members")? {
            let oid = one_ref(oriented, "EDGE_LOOP member")?;
            let (oty, oa) = call(self.entities, oid)?;
            if oty != "ORIENTED_EDGE" || oa.len() != 5 {
                return Err(refuse("EDGE_LOOP member is not ORIENTED_EDGE"));
            }
            let reversed = !boolean(&oa[4], "ORIENTED_EDGE orientation")?;
            let (edge, pcurve) = self.edge(
                one_ref(&oa[3], "ORIENTED_EDGE edge")?,
                surface_id,
                reversed,
                surface,
            )?;
            coedges.push(Coedge::new(edge, reversed, pcurve));
        }
        if coedges.is_empty() {
            return Err(refuse("EDGE_LOOP cannot be empty"));
        }
        if self.interior_point_selectors {
            let rebuilt = coedges.iter().map(|c| self.rebuilt_trims.contains(&c.edge)).collect::<Vec<_>>();
            weld::join_loop(&mut coedges, &rebuilt, surface, self.tolerance_mm)?;
            if rebuilt.iter().all(|&rebuilt| rebuilt) {
                weld::unroll_loop(&mut coedges, surface);
                weld::settle_seam(&mut coedges, &self.edges, surface, self.tolerance_mm)?;
            }
        }
        let index = self.loops.len();
        self.loops.push(Loop { coedges });
        self.loop_entity.push(id);
        Ok(index)
    }
    fn face_bounds(
        &mut self,
        id: usize,
        sid: usize,
        bounds: &[Value],
        surface: &Surface,
        carrier: &str,
        single_chart_bound: bool,
    ) -> Result<FaceBounds> {
        let mut whole_sphere=false;
        let mut apex=false;
        let mut outer = None;
        let mut holes = Vec::new();
        for bound in bounds {
            let bid = one_ref(bound, "ADVANCED_FACE bound")?;
            let (bty, ba) = call(self.entities, bid)?;
            if !matches!(bty, "FACE_OUTER_BOUND" | "FACE_BOUND") || ba.len() != 3 {
                return Err(refuse("ADVANCED_FACE bound type is unsupported"));
            }
            let loop_id = one_ref(&ba[1], "FACE_BOUND loop")?;
            if bty == "FACE_BOUND" && call(self.entities, loop_id)?.0 == "VERTEX_LOOP" {
                let (_, la) = call(self.entities, loop_id)?;
                if la.len() != 2 {
                    return Err(refuse("Degenerate VERTEX_LOOP is malformed"));
                }
                let vertex = one_ref(&la[1], "VERTEX_LOOP vertex")?;
                if call(self.entities, vertex)?.0 != "VERTEX_POINT" {
                    return Err(refuse("Degenerate VERTEX_LOOP must reference VERTEX_POINT"));
                }
                if single_chart_bound && carrier=="SPHERICAL_SURFACE" {
                    boolean(&ba[2],"FACE_BOUND orientation")?;
                    outer=Some(self.sphere_chart(id,loop_id,vertex,surface)?);
                    whole_sphere=true;
                } else if single_chart_bound && self.interior_point_selectors && surface.closed_u() && surface.closed_v() {
                    boolean(&ba[2],"FACE_BOUND orientation")?;
                    outer=Some(self.ring_chart(id,loop_id,vertex,surface)?);
                }
                // A point-only bound has no 2D area (typically a periodic-surface pole).
                apex=true;
                continue;
            }
            let loop_index = self.loop_(loop_id, sid, surface)?;
            if !boolean(&ba[2], "FACE_BOUND orientation")? {
                for c in &mut self.loops[loop_index].coedges {
                    c.reversed = !c.reversed;
                    c.pcurve = c.pcurve.reverse()?;
                }
                self.loops[loop_index].coedges.reverse();
            }
            if bty == "FACE_OUTER_BOUND" || single_chart_bound {
                if outer.replace(loop_index).is_some() {
                    return Err(refuse("ADVANCED_FACE has multiple outer bounds"));
                }
            } else {
                holes.push(loop_index);
            }
        }
        Ok(FaceBounds { outer, holes, whole_sphere, apex })
    }
    fn face(&mut self, id: usize) -> Result<usize> {
        let (ty, a) = call(self.entities, id)?;
        if ty != "ADVANCED_FACE" || a.len() != 4 {
            return Err(refuse("CLOSED_SHELL member is not ADVANCED_FACE"));
        }
        let referenced_surface = one_ref(&a[2], "ADVANCED_FACE surface")?;
        let bounded = bounded::read(self.entities, referenced_surface)?;
        let sid = bounded.as_ref().map_or(referenced_surface, |spec| spec.basis);
        self.curve_bounded_used.clear();
        let mut surface = if self.ap242_composition {
            read_spline_surface(self.entities, sid, self.scale, None, self.interior_point_selectors)?
        } else if self.analytic_surfaces {
            surface_v4(self.entities, sid, self.scale)?
        } else {
            surface(self.entities, sid, self.scale)?
        };
        let parts=components(self.entities,sid)?;
        let carrier=if self.ap242_composition && parts.len()==1 {parts[0].0} else {""};
        let loops_before = self.loops.len();
        let bounds = list(&a[1], "ADVANCED_FACE bounds")?;
        let single_chart_bound = bounds.len() == 1 && self.ap242_composition
            && !surface.periodic_u && !surface.periodic_v;
        let sphere = (self.interior_point_selectors && carrier == "SPHERICAL_SURFACE").then(|| -> Result<_> {
            Ok((boolean(&a[3], "ADVANCED_FACE same_sense")?, one_ref(&parts[0].1[1], "sphere placement")?))
        }).transpose()?;
        if let Some((sense, placement)) = sphere
            && let Some(turned) = self.turned_sphere(bounds, sense, &surface, placement, true)? {
            surface = turned;
        }
        let mut read = self.face_bounds(id, sid, bounds, &surface, carrier, single_chart_bound);
        if read.is_err() && let Some((sense, placement)) = sphere
            && let Some(turned) = self.turned_sphere(bounds, sense, &surface, placement, false)? {
            self.loops.truncate(loops_before);
            self.loop_entity.truncate(loops_before);
            surface = turned;
            read = self.face_bounds(id, sid, bounds, &surface, carrier, single_chart_bound);
        }
        let FaceBounds { mut outer, mut holes, whole_sphere, apex } = read?;
        if self.interior_point_selectors && !name(a).is_some_and(|n| identity_payload(n).is_some())
            && let Some(named) = outer && !holes.is_empty()
            && let Some(at) = parameter_edges::misnamed_outer(&self.loops, named, &holes, &surface)? {
            outer = Some(std::mem::replace(&mut holes[at], named));
        }
        if self.analytic_surfaces {
            let tip = if self.interior_point_selectors && carrier == "CONICAL_SURFACE" {
                self.tip_inside(&outer.into_iter().chain(holes.iter().copied()).collect::<Vec<_>>(), sid, &surface)?
            } else {
                None
            };
            let curves = outer.into_iter().chain(holes.iter().copied())
                .flat_map(|index| self.loops[index].coedges.iter().map(|c| &c.pcurve));
            chart_units::finite_generator(self.entities,sid,self.scale,&mut surface,curves,tip)?;
        }
        if self.interior_point_selectors && !whole_sphere && matches!(carrier, "CONICAL_SURFACE" | "SPHERICAL_SURFACE") {
            let wires = outer.into_iter().chain(holes.iter().copied()).collect::<Vec<_>>();
            self.clear_polar_seam(&wires, &mut surface)?;
        }
        if !whole_sphere && matches!(carrier,"CONICAL_SURFACE"|"CYLINDRICAL_SURFACE"|"TOROIDAL_SURFACE"|"SPHERICAL_SURFACE") {
            for wire in outer.into_iter().chain(holes.iter().copied()) {
                self.axial_chart(id,wire,&mut surface,carrier)?;
            }
        } else if self.interior_point_selectors && carrier != "PLANE" && !surface.closed_u() && !surface.closed_v() {
            for wire in outer.into_iter().chain(holes.iter().copied()) {
                self.close_point_sides(id, wire, &mut surface)?;
            }
        } else if self.allow_open_shells && !self.seam_use.is_empty() && !surface.periodic_u && !surface.periodic_v {
            // A clamped closed spline can carry two shores on one
            // SEAM_CURVE. Their order need not follow the loop start.
            for wire in outer.into_iter().chain(holes.iter().copied()) {
                let tips = self.point_rows(wire, &surface)?;
                parameter_edges::orient_seams(&mut self.loops[wire].coedges,&tips)?;
            }
        }
        // A rational spline is an entity of several parts and has no single name.
        let spline = self.interior_point_selectors && (carrier.is_empty() || carrier.starts_with("B_SPLINE") || swept::is_swept(carrier));
        if spline && (surface.closed_u() || surface.closed_v()) {
            // The tip of a cone that another kernel wrote as a spline.
            for wire in outer.into_iter().chain(holes.iter().copied()) {
                self.close_point_sides(id, wire, &mut surface)?;
            }
        }
        let same_sense = boolean(&a[3], "ADVANCED_FACE same_sense")?;
        let inferred = self.ap242_composition && outer.is_none() && (holes.len()>1 || apex && holes.len()==1)
            && !surface.periodic_u && !surface.periodic_v && !name(a).is_some_and(|n|identity_payload(n).is_some());
        if inferred {
            outer=Some(parameter_edges::implicit_outer(&self.loops,&mut holes,same_sense,&surface)?);
        }
        if let Some(spec) = &bounded {
            self.check_boundary(spec, &surface, outer, &holes, same_sense)?;
        }
        let self_authored = name(a).is_some_and(|name| identity_payload(name).is_some());
        let authored_chart_v1 = name(a).is_some_and(|name| {
            identity_payload(name).is_some_and(|payload| {
                    let fields = payload.split('|').collect::<Vec<_>>();
                    fields.len() == 4
                        && fields[0] == "face"
                        && fields[3] == STEP_V6_AUTHORED_CHART_MARKER
                })
        });
        // Only the versioned V6 marker selects direct authored-chart import.
        // Unmarked self-authored V6 is the legacy canonical-mirrored encoding.
        let preserve_authored_chart = self.preserve_authored_charts && authored_chart_v1;
        let authored_mirror = self_authored && !preserve_authored_chart;
        let external_implicit_outer = single_chart_bound && !self_authored
            && call(self.entities, one_ref(&bounds[0], "ADVANCED_FACE bound")?)?.0 == "FACE_BOUND";
        if !same_sense && !whole_sphere && (external_implicit_outer || inferred) {
            // STEP bounds traverse the oriented face. FaceUse carries the flip
            // separately in the model, so store the loop in surface orientation.
            for index in outer.into_iter().chain(holes.iter().copied()) {
                for coedge in &mut self.loops[index].coedges {
                    coedge.pcurve = coedge.pcurve.reverse()?;
                    coedge.reversed = !coedge.reversed;
                }
                self.loops[index].coedges.reverse();
            }
        } else if !same_sense && !whole_sphere && !preserve_authored_chart && (self.ap242_composition || authored_mirror) {
            let sum = surface.knots_u[surface.degree_u]
                + surface.knots_u[surface.knots_u.len() - surface.degree_u - 1];
            surface.control_points.reverse();
            surface.weights.reverse();
            surface.knots_u.reverse();
            for knot in &mut surface.knots_u {
                *knot = sum - *knot
            }
            for loop_index in outer.into_iter().chain(holes.iter().copied()) {
                for coedge in &mut self.loops[loop_index].coedges {
                    for point in &mut coedge.pcurve.control_points {
                        point[0] = sum - point[0]
                    }
                    if authored_mirror {
                        coedge.pcurve = coedge.pcurve.reverse()?;
                        coedge.reversed = !coedge.reversed;
                    }
                }
                if authored_mirror {
                    self.loops[loop_index].coedges.reverse();
                }
            }
        }
        let outer = outer.ok_or_else(|| refuse("ADVANCED_FACE has no outer bound"))?;
        if !self_authored && (surface.periodic_u || surface.periodic_v) {
            let indices = std::iter::once(outer).chain(holes.iter().copied()).collect::<Vec<_>>();
            let replay = crate::periodic_import::replay_face(
                id, &surface, &indices, &mut self.loops, &self.edges, self.remaining_trim_work,
            )?;
            self.remaining_trim_work -= replay.work;
            self.trim_repairs.extend(replay.changes);
        }
        if self.interior_point_selectors && !self_authored && carrier != "SPHERICAL_SURFACE" && holes.is_empty()
            && parameter_edges::runs_clockwise(&self.loops[outer], &surface)? {
            // Some writers turn the only bound of a face around. Nothing else can be meant, and
            // the neighbours of the face have to agree.
            for coedge in &mut self.loops[outer].coedges {
                coedge.pcurve = coedge.pcurve.reverse()?;
                coedge.reversed = !coedge.reversed;
            }
            self.loops[outer].coedges.reverse();
            self.note_refit(id, "turnBound");
        }
        let mirrored_in_place = self.ap242_composition
            && !preserve_authored_chart
            && !whole_sphere
            && !(external_implicit_outer || inferred)
            && !authored_mirror;
        // An external file traverses its bounds around the oriented face, which the
        // mirrored chart already follows. Marking its use as well would turn it twice.
        let carries_own_orientation = mirrored_in_place
            && (self.interior_point_selectors && !self_authored
                || surface.closed_u()
                || surface.closed_v()
                || surface.periodic_u
                || surface.periodic_v);
        self.face_use_reversed
            .push(!same_sense && !carries_own_orientation);
        let index = self.faces.len();
        self.faces.push(Face {
            surface,
            outer,
            holes,
        });
        self.face_entity.push(id);
        Ok(index)
    }
    fn shell(&mut self, id: usize) -> Result<usize> {
        let (ty, a) = call(self.entities, id)?;
        let closed = match ty {
            "CLOSED_SHELL" => true,
            "OPEN_SHELL" if self.allow_open_shells => false,
            _ => {
                return Err(refuse(
                    "Shell is outside the admitted CLOSED_SHELL/OPEN_SHELL subset",
                ));
            }
        };
        if a.len() != 2 {
            return Err(refuse("Shell argument count mismatch"));
        }
        let mut faces = Vec::new();
        let uses = list(&a[1], "shell faces")?;
        let mut stage = Stage::new(STAGE, uses.len());
        for f in uses {
            stage.step()?;
            let fid = one_ref(f, "shell face")?;
            let face = self.face(fid)?;
            let reversed = self.face_use_reversed[face];
            faces.push(FaceUse { face, reversed });
        }
        let index = self.shells.len();
        self.shells.push(Shell { faces, closed });
        self.shell_entity.push(id);
        Ok(index)
    }
    fn body(&mut self, id: usize) -> Result<()> {
        let (ty, a) = call(self.entities, id)?;
        let (outer, inners) = match ty {
            "MANIFOLD_SOLID_BREP" if a.len() == 2 => (one_ref(&a[1], "solid shell")?, Vec::new()),
            "BREP_WITH_VOIDS" if a.len() == 3 => {
                let mut voids = Vec::new();
                for value in list(&a[2], "void shells")? {
                    let void_id = one_ref(value, "void shell")?;
                    if self.ap242_composition {
                        let (vty, va) = call(self.entities, void_id)?;
                        if vty != "ORIENTED_CLOSED_SHELL" || va.len() != 4 {
                            return Err(refuse(
                                "AP242 BREP_WITH_VOIDS requires ORIENTED_CLOSED_SHELL voids",
                            ));
                        }
                        let orientation = boolean(&va[3], "ORIENTED_CLOSED_SHELL orientation")?;
                        if orientation && (!self.allow_degenerate || self.whole_domain_proofs) {
                            return Err(refuse(
                                "Void ORIENTED_CLOSED_SHELL must oppose its CLOSED_SHELL",
                            ));
                        }
                        voids.push((one_ref(&va[2], "ORIENTED_CLOSED_SHELL element")?, !orientation));
                    } else {
                        voids.push((void_id, false));
                    }
                }
                (one_ref(&a[1], "outer shell")?, voids)
            }
            _ => {
                return Err(refuse(
                    "Selected representation contains unsupported body root",
                ));
            }
        };
        let outer_shell = self.shell(outer)?;
        let inner_shells = inners
            .into_iter()
            .map(|(entity, reversed)| {
                let shell = self.shell(entity)?;
                if reversed {
                    for face in &mut self.shells[shell].faces {
                        face.reversed = !face.reversed;
                    }
                }
                Ok(shell)
            })
            .collect::<Result<Vec<_>>>()?;
        self.bodies.push(Body {
            outer_shell,
            inner_shells,
        });
        self.body_entity.push(id);
        Ok(())
    }
    fn root(&mut self, id: usize) -> Result<()> {
        let (ty, args) = call(self.entities, id)?;
        if ty == "SHELL_BASED_SURFACE_MODEL" && self.allow_open_shells {
            if args.len() != 2 {
                return Err(refuse("SHELL_BASED_SURFACE_MODEL argument count mismatch"));
            }
            for shell in list(&args[1], "SHELL_BASED_SURFACE_MODEL boundaries")? {
                let shell_id = one_ref(shell, "surface-model shell")?;
                if call(self.entities, shell_id)?.0 != "OPEN_SHELL" {
                    return Err(refuse(
                        "SHELL_BASED_SURFACE_MODEL requires OPEN_SHELL boundaries",
                    ));
                }
                self.shell(shell_id)?;
            }
            Ok(())
        } else {
            self.body(id)
        }
    }
}

fn metadata_entity_map(builder: &DirectBuilder<'_>) -> Vec<(TopoKind, usize, usize)> {
    let mut out = Vec::new();
    out.extend(
        builder
            .vertex_map
            .iter()
            .map(|(entity, index)| (TopoKind::Vertex, *index, *entity)),
    );
    out.extend(
        builder
            .edge_map
            .iter()
            .map(|(entity, index)| (TopoKind::Edge, *index, *entity)),
    );
    out.extend(
        builder
            .loop_entity
            .iter()
            .enumerate()
            .map(|(i, e)| (TopoKind::Loop, i, *e)),
    );
    out.extend(
        builder
            .face_entity
            .iter()
            .enumerate()
            .map(|(i, e)| (TopoKind::Face, i, *e)),
    );
    out.extend(
        builder
            .shell_entity
            .iter()
            .enumerate()
            .map(|(i, e)| (TopoKind::Shell, i, *e)),
    );
    out.extend(
        builder
            .body_entity
            .iter()
            .enumerate()
            .map(|(i, e)| (TopoKind::Body, i, *e)),
    );
    out
}

fn build_direct_roots(
    entities: &BTreeMap<usize, Entity>,
    roots: &[usize],
    scale: f64,
    angle: f64,
    options: DirectBuildOptions,
) -> Result<(Model, TopologyMapping, Vec<crate::TrimRepair>)> {
    let DirectBuildOptions {
        tolerance_mm,
        analytic_surfaces,
        ap242_composition,
        allow_degenerate,
        whole_domain_proofs,
        interior_point_selectors,
        allow_open_shells,
        preserve_authored_charts,
        repair_pcurves,
        widened,
        ids,
    } = options;
    let adjusted = chart_units::normalize(entities, roots, angle)?;
    let entities = adjusted.as_ref();
    let mut builder = DirectBuilder {
        angle,
        entities,
        scale,
        tolerance_mm,
        analytic_surfaces,
        ap242_composition,
        allow_degenerate,
        whole_domain_proofs,
        interior_point_selectors,
        allow_open_shells,
        preserve_authored_charts,
        repair_pcurves,
        vertices: vec![],
        vertex_map: BTreeMap::new(),
        edges: vec![],
        edge_map: BTreeMap::new(),
        rebuilt_trims: BTreeSet::new(),
        world_curve_cache: BTreeMap::new(),
        pcurve_cache: BTreeMap::new(),
        seam_use: BTreeMap::new(),
        pcurve_use: BTreeMap::new(),
        trim_repairs: Vec::new(),
        remaining_trim_work: 4_000_000,
        curve_bounded_used: BTreeSet::new(),
        neighbours: widened.then(|| edge_refit::Neighbours::read(entities)).transpose()?,
        periodic_certificates: BTreeMap::new(),
        loops: vec![],
        loop_entity: vec![],
        faces: vec![],
        face_entity: vec![],
        face_use_reversed: vec![],
        shells: vec![],
        shell_entity: vec![],
        bodies: vec![],
        body_entity: vec![],
    };
    let mut sheets = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stage = Stage::new(STAGE, roots.len());
    for &root in roots {
        stage.step()?;
        if allow_open_shells && bounded::item(call(entities, root)?.0) {
            for id in bounded::surfaces(entities, root)? {
                if sheets.len() >= 256 || !seen.insert(id) {
                    return Err(refuse("Excessive or duplicate bounded STEP sheets"));
                }
                sheets.push(builder.build_bounded_sheet(id)?);
            }
        } else {
            builder.root(root)?
        }
    }
    if interior_point_selectors {
        builder.single_sheets()?;
    }
    // Faces discover vertices and edges in traversal order, which need not
    // match their STEP entity order. Restore those stable orders and remap
    // topology references; unused entities remain excluded from the model.
    let old_to_new = analytic_poles::order(&mut builder.vertices, &mut builder.vertex_map);
    for edge in &mut builder.edges {
        for vertex in &mut edge.vertices {
            *vertex = old_to_new[*vertex];
        }
    }
    let old_to_new = analytic_poles::order(&mut builder.edges, &mut builder.edge_map);
    for loop_ in &mut builder.loops {
        for coedge in &mut loop_.coedges {
            coedge.edge = old_to_new[coedge.edge];
        }
    }
    let mut map = metadata_entity_map(&builder);
    let topology = brep_topology::Model {
        vertices: builder.vertices,
        edges: builder.edges,
        loops: builder.loops,
        faces: builder.faces,
        shells: builder.shells,
        bodies: builder.bodies,
        tolerance_mm: 1e-7,
    };
    let mut model = Model(topology, TopologyIds::default());
    for (sheet, bindings) in sheets {
        append_direct_model(&mut model, sheet, &bindings, &mut map);
    }
    match ids {
        BuildIds::Content => {
            model.rebuild_topology_ids();
            model.validate()?;
        }
        BuildIds::Placeholder => {
            // Intermediate assembly components: the assembled aggregate is
            // validated once with its final identities.
            model.install_placeholder_ids();
        }
        // With authored identities the caller restores them first and
        // validates the restored model instead.
        BuildIds::Deferred => {}
    }

    Ok((model, map, builder.trim_repairs))
}

mod compose_occurrences;
use compose_occurrences::{append_direct_model, assign_occurrence_topology_ids};
pub use compose_occurrences::{compose_step_v7_occurrences, compose_step_v8_occurrences, compose_step_v9_occurrences};

#[derive(Clone)]
struct RepresentationOccurrence {
    representation: usize,
    bodies: Vec<usize>,
    transform: [[f64; 4]; 4],
    linked: BTreeSet<usize>,
    path: Vec<usize>,
    coincident: bool,
}

#[path = "step_interchange_v3/assembly_occurrences.rs"]
mod assembly_occurrences;
use assembly_occurrences::{representation_occurrences, relationship_components};

/// Canonical expansion memo: entity id -> (canonical text, relative nesting
/// depth). STEP graphs share sub-structures (surfaces, edges, vertices) across
/// many parents, so expanding every top-level entity from scratch repeats the
/// same subgraphs; the canonical text is context free.
pub(crate) type DigestCache = BTreeMap<usize, (String, usize)>;

/// Canonical text of `value` plus the deepest recursion level relative to
/// `depth` (`0` for a leaf, `1 + max(children)` otherwise). The width is the
/// exact depth budget a cached expansion consumes.
fn digest_value(
    value: &Value,
    entities: &BTreeMap<usize, Entity>,
    active: &mut BTreeSet<usize>,
    depth: usize,
    cache: &mut DigestCache,
) -> Result<(String, usize)> {
    if depth > MAX_GRAPH_DEPTH {
        return Err(refuse("Canonical graph digest depth exceeds 64"));
    }
    let (text, need) = match value {
        Value::String(_) => ("''".to_string(), 0), // entity names are non-geometric metadata
        Value::Number(n) => (format!("{n:.17e}"), 0),
        Value::Integer(n) => (n.to_string(), 0),
        Value::Enum(v) => (format!(".{v}."), 0),
        Value::Omitted => ("$".to_string(), 0),
        Value::Derived => ("*".to_string(), 0),
        Value::List(v) => {
            let mut parts = Vec::with_capacity(v.len());
            let mut need = 0;
            for x in v {
                let (text, inner) = digest_value(x, entities, active, depth + 1, cache)?;
                parts.push(text);
                need = need.max(inner + 1);
            }
            (format!("({})", parts.join(",")), need)
        }
        Value::Call(n, v) => {
            let mut parts = Vec::with_capacity(v.len());
            let mut need = 0;
            for (i, x) in v.iter().enumerate() {
                if i == 0 && matches!(x, Value::String(_)) {
                    parts.push("''".to_string());
                } else {
                    let (text, inner) = digest_value(x, entities, active, depth + 1, cache)?;
                    parts.push(text);
                    need = need.max(inner + 1);
                }
            }
            (format!("{n}({})", parts.join(",")), need)
        }
        Value::Ref(id) => {
            let (text, need) = cached_entity_text(entities, *id, active, depth + 1, cache)?;
            (format!("#{text}"), need + 1)
        }
    };
    Ok((text, need))
}

fn cached_entity_text(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    active: &mut BTreeSet<usize>,
    depth: usize,
    cache: &mut DigestCache,
) -> Result<(String, usize)> {
    if depth > MAX_GRAPH_DEPTH {
        return Err(refuse("Canonical graph digest depth exceeds 64"));
    }
    if let Some((text, need)) = cache.get(&id) {
        // The cached expansion is only reusable when a fresh one would not
        // cross the depth guard.
        if depth + need > MAX_GRAPH_DEPTH {
            return Err(refuse("Canonical graph digest depth exceeds 64"));
        }
        return Ok((text.clone(), *need));
    }
    if !active.insert(id) {
        return Err(refuse("Cycle while computing canonical graph digest"));
    }
    let result = match entities.get(&id) {
        Some(entity) => digest_value(&entity.value, entities, active, depth, cache),
        None => Err(refuse("Missing digest dependency")),
    };
    active.remove(&id);
    let (text, need) = result?;
    cache.insert(id, (text.clone(), need));
    Ok((text, need))
}

fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(crate) fn entity_digest(entities: &BTreeMap<usize, Entity>, id: usize) -> Result<String> {
    let mut cache = DigestCache::new();
    entity_digest_cached(entities, id, &mut cache)
}

/// [`entity_digest`] sharing the expansion memo across entities of one graph.
pub(crate) fn entity_digest_cached(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    cache: &mut DigestCache,
) -> Result<String> {
    let entity = entities
        .get(&id)
        .ok_or_else(|| refuse("Missing identity entity"))?;
    Ok(hash(
        &digest_value(&entity.value, entities, &mut BTreeSet::from([id]), 0, cache)?.0,
    ))
}

/// Authored identity name prefixes this build reads: `/3` names carry the
/// SHA-256 of the expanded canonical subgraph text, `/4` names carry the
/// Merkle content digest below.
pub(crate) const IDENTITY_PREFIX_V3: &str = "OSCAD_TOPO/3|";
pub(crate) const IDENTITY_PREFIX_V4: &str = "OSCAD_TOPO/4|";

/// Payload of an authored identity name, whichever version wrote it.
pub(crate) fn identity_payload(name: &str) -> Option<&str> {
    name.strip_prefix(IDENTITY_PREFIX_V4)
        .or_else(|| name.strip_prefix(IDENTITY_PREFIX_V3))
}

/// Content-digest memo for the `/4` authored identity: entity id -> (digest,
/// relative nesting depth).
pub(crate) type MerkleCache = BTreeMap<usize, ([u8; 32], usize)>;

pub(crate) fn hex_bytes(bytes: &[u8]) -> String {
    const HEX: [u8; 16] = *b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

fn merkle_feed(
    value: &Value,
    entities: &BTreeMap<usize, Entity>,
    active: &mut BTreeSet<usize>,
    depth: usize,
    cache: &mut MerkleCache,
    hasher: &mut Sha256,
) -> Result<usize> {
    if depth > MAX_GRAPH_DEPTH {
        return Err(refuse("Canonical graph digest depth exceeds 64"));
    }
    Ok(match value {
        // Entity names are non-geometric metadata and hash as one placeholder,
        // so rewriting authored names never changes a content digest.
        Value::String(_) => {
            hasher.update([4u8]);
            0
        }
        Value::Number(value) => {
            hasher.update([3u8]);
            hasher.update(value.to_le_bytes());
            0
        }
        Value::Integer(value) => {
            if *value >= 0 {
                hasher.update([7u8]);
                hasher.update((*value as u64).to_le_bytes());
            } else {
                hasher.update([8u8]);
                hasher.update(value.to_le_bytes());
            }
            0
        }
        Value::Enum(name) => {
            hasher.update([10u8]);
            hasher.update((name.len() as u32).to_le_bytes());
            hasher.update(name.as_bytes());
            0
        }
        Value::Omitted => {
            hasher.update([11u8]);
            0
        }
        Value::Derived => {
            hasher.update([12u8]);
            0
        }
        Value::List(items) => {
            hasher.update([5u8]);
            hasher.update((items.len() as u32).to_le_bytes());
            let mut need = 0;
            for item in items {
                need = need.max(merkle_feed(item, entities, active, depth + 1, cache, hasher)? + 1);
            }
            need
        }
        Value::Call(name, args) => {
            hasher.update([6u8]);
            hasher.update((name.len() as u32).to_le_bytes());
            hasher.update(name.as_bytes());
            hasher.update((args.len() as u32).to_le_bytes());
            let mut need = 0;
            for (index, arg) in args.iter().enumerate() {
                if index == 0 && matches!(arg, Value::String(_)) {
                    hasher.update([4u8]);
                } else {
                    need = need.max(
                        merkle_feed(arg, entities, active, depth + 1, cache, hasher)? + 1,
                    );
                }
            }
            need
        }
        Value::Ref(id) => {
            let (digest, need) = merkle_entity_digest(entities, *id, active, depth + 1, cache)?;
            hasher.update([9u8]);
            hasher.update(digest);
            need + 1
        }
    })
}

fn merkle_entity_digest(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    active: &mut BTreeSet<usize>,
    depth: usize,
    cache: &mut MerkleCache,
) -> Result<([u8; 32], usize)> {
    if depth > MAX_GRAPH_DEPTH {
        return Err(refuse("Canonical graph digest depth exceeds 64"));
    }
    if let Some((digest, need)) = cache.get(&id) {
        // A cached digest is reusable when a fresh expansion would not cross
        // the depth guard.
        if depth + need > MAX_GRAPH_DEPTH {
            return Err(refuse("Canonical graph digest depth exceeds 64"));
        }
        return Ok((*digest, *need));
    }
    if !active.insert(id) {
        return Err(refuse("Cycle while computing canonical graph digest"));
    }
    let result = match entities.get(&id) {
        Some(entity) => {
            let mut hasher = Sha256::new();
            merkle_feed(&entity.value, entities, active, depth, cache, &mut hasher)
                .map(|need| (hasher.finalize().into(), need))
        }
        None => Err(refuse("Missing digest dependency")),
    };
    active.remove(&id);
    let (digest, need) = result?;
    cache.insert(id, (digest, need));
    Ok((digest, need))
}

/// Rounds of refinement for a graph with a cycle; each looks one reference further.
const CYCLIC_ROUNDS: usize = 16;

/// Identity of an entity graph with a reference cycle, which a content digest cannot follow:
/// STEP lets views and drawings refer to each other. Every entity starts with one label and
/// takes the digest of itself with the labels of its references, round by round. Nothing for
/// a graph without a cycle.
pub(crate) fn cyclic_graph_identity(entities: &BTreeMap<usize, Entity>) -> Result<Option<String>> {
    fn references(value: &Value, out: &mut Vec<usize>) {
        match value {
            Value::Ref(id) => out.push(*id),
            Value::List(items) | Value::Call(_, items) => items.iter().for_each(|item| references(item, out)),
            _ => {}
        }
    }
    let mut waits = BTreeMap::<usize, usize>::new();
    let mut users = BTreeMap::<usize, Vec<usize>>::new();
    for (&id, entity) in entities {
        let mut uses = Vec::new();
        references(&entity.value, &mut uses);
        waits.insert(id, uses.len());
        uses.into_iter().for_each(|used| users.entry(used).or_default().push(id));
    }
    let mut ready = waits.iter().filter(|(_, left)| **left == 0).map(|(id, _)| *id).collect::<Vec<_>>();
    let mut settled = 0;
    while let Some(id) = ready.pop() {
        settled += 1;
        for user in users.get(&id).into_iter().flatten() {
            let Some(left) = waits.get_mut(user) else { continue };
            *left -= 1;
            if *left == 0 {
                ready.push(*user);
            }
        }
    }
    // A reference to nothing also leaves entities waiting; the content digest names it.
    if settled == entities.len() || users.keys().any(|id| !entities.contains_key(id)) {
        return Ok(None);
    }
    let mut labels = entities.keys().map(|id| (*id, ([0u8; 32], 0))).collect::<MerkleCache>();
    for _ in 0..CYCLIC_ROUNDS {
        let mut next = MerkleCache::new();
        for (&id, entity) in entities {
            let mut hasher = Sha256::new();
            merkle_feed(&entity.value, entities, &mut BTreeSet::new(), 0, &mut labels, &mut hasher)?;
            next.insert(id, (hasher.finalize().into(), 0));
        }
        labels = next;
    }
    let mut nodes = labels.values().map(|(digest, _)| *digest).collect::<Vec<_>>();
    nodes.sort_unstable();
    Ok(Some(hash(&nodes.iter().flatten().map(|byte| format!("{byte:02x}")).collect::<String>())))
}

#[cfg(test)]
mod cyclic_identity_tests {
    use super::*;

    #[test]
    fn a_cycle_of_references_has_an_identity_that_ignores_numbers_and_sees_values() {
        let identity = |text: &str| cyclic_graph_identity(&crate::step_part21::parse(text).unwrap()).unwrap();
        let cycle = "#1=VIEW('a',#2);#2=DRAWING('b',(#1,#3));#3=SIZE('',5.);";
        assert_eq!(identity(cycle), identity("#7=DRAWING('b',(#9,#8));#8=SIZE('',5.);#9=VIEW('a',#7);"));
        assert_ne!(identity(cycle), identity("#1=VIEW('a',#2);#2=DRAWING('b',(#1,#3));#3=SIZE('',6.);"));
        assert!(identity(cycle).is_some());
        assert!(identity("#2=DRAWING('b',(#3));#3=SIZE('',5.);").is_none());
        assert!(identity("#2=DRAWING('b',(#4));").is_none());
    }
}

/// Merkle content digest of one entity: its own compact binary value with each
/// reference replaced by the referenced entity's digest. Work is proportional
/// to the entity's own size, so exporting a model hashes every entity once
/// instead of expanding every subgraph text as the `/3` format did.
pub(crate) fn entity_digest_merkle_cached(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    cache: &mut MerkleCache,
) -> Result<String> {
    let entity = entities
        .get(&id)
        .ok_or_else(|| refuse("Missing identity entity"))?;
    let mut hasher = Sha256::new();
    // The top entity is already on the active path; the walk starts from its
    // value exactly like a nested reference would, so a self-reference is
    // still a cycle.
    merkle_feed(
        &entity.value,
        entities,
        &mut BTreeSet::from([id]),
        0,
        cache,
        &mut hasher,
    )?;
    Ok(hex_bytes(&hasher.finalize()))
}

fn restore_identity(
    entities: &BTreeMap<usize, Entity>,
    map: &[(TopoKind, usize, usize)],
    model: &mut Model,
) -> Result<crate::step_interchange::StepIdentityReport> {
    let mut metadata = Vec::new();
    let mut digests = DigestCache::new();
    let mut merkle_digests = MerkleCache::new();
    for &(kind, index, entity_id) in map {
        let (_, args) = call(entities, entity_id)?;
        let Some(n) = name(args) else {
            continue;
        };
        let merkle = n.starts_with(IDENTITY_PREFIX_V4);
        let Some(payload) = identity_payload(n) else {
            continue;
        };
        let fields: Vec<_> = payload.split('|').collect();
        if !matches!(fields.len(), 3 | 4) {
            return Err(refuse("Malformed STEP /3 identity metadata"));
        }
        let mk =
            TopoKind::parse(fields[0]).ok_or_else(|| refuse("Unknown STEP /3 identity kind"))?;
        if fields.len() == 4 && (mk != TopoKind::Face || fields[3] != STEP_V6_AUTHORED_CHART_MARKER)
        {
            return Err(refuse("Unknown STEP /3 identity metadata version"));
        }
        let id = TopoId::parse(fields[1]).map_err(refuse)?;
        let expected = if merkle {
            entity_digest_merkle_cached(entities, entity_id, &mut merkle_digests)?
        } else {
            entity_digest_cached(entities, entity_id, &mut digests)?
        };
        if mk != kind || id.kind() != kind || fields[2] != expected {
            return Err(refuse("Transplanted STEP /3 identity metadata"));
        }
        metadata.push((kind, index, id));
    }
    let count = map.len();
    if metadata.is_empty() {
        model.rebuild_topology_ids();
        return Ok(crate::step_interchange::StepIdentityReport {
            preserved: false,
            source: "external-step",
            preserved_count: 0,
            created_count: count,
            lost_count: count,
        });
    }
    if metadata.len() != count {
        return Err(refuse("Partial STEP /3 identity metadata"));
    }
    let mut seen = BTreeSet::new();
    let mut remap = BTreeMap::new();
    // Identity tables may be empty when the importer skipped content-derived
    // ids because the file carries authored identities; fill fresh tables
    // instead of indexing into whatever exists.
    let mut vertex_ids: Vec<Option<TopoId>> = model.1.vertices.iter().copied().map(Some).collect();
    vertex_ids.resize(model.vertices.len(), None);
    let mut edge_ids: Vec<Option<TopoId>> = model.1.edges.iter().copied().map(Some).collect();
    edge_ids.resize(model.edges.len(), None);
    let mut loop_ids: Vec<Option<TopoId>> = model.1.loops.iter().copied().map(Some).collect();
    loop_ids.resize(model.loops.len(), None);
    let mut face_ids: Vec<Option<TopoId>> = model.1.faces.iter().copied().map(Some).collect();
    face_ids.resize(model.faces.len(), None);
    let mut shell_ids: Vec<Option<TopoId>> = model.1.shells.iter().copied().map(Some).collect();
    shell_ids.resize(model.shells.len(), None);
    let mut body_ids: Vec<Option<TopoId>> = model.1.bodies.iter().copied().map(Some).collect();
    body_ids.resize(model.bodies.len(), None);
    for (kind, index, id) in metadata {
        if !seen.insert(id) {
            return Err(refuse("Duplicate STEP /3 identity metadata"));
        }
        let slot = match kind {
            TopoKind::Vertex => vertex_ids.get_mut(index),
            TopoKind::Edge => edge_ids.get_mut(index),
            TopoKind::Loop => loop_ids.get_mut(index),
            TopoKind::Face => face_ids.get_mut(index),
            TopoKind::Shell => shell_ids.get_mut(index),
            TopoKind::Body => body_ids.get_mut(index),
            TopoKind::ControlPoint => {
                return Err(refuse(
                    "Control-point identity is not STEP topology identity",
                ));
            }
        };
        let Some(slot) = slot else {
            return Err(refuse("STEP /3 identity index is out of range"));
        };
        if let Some(old) = slot.replace(id) {
            // Existing content-derived id: remap change-set/lineage references
            // from it to the authored one.
            remap.insert(old, id);
        }
    }
    let finish = |ids: Vec<Option<TopoId>>| -> Result<Vec<TopoId>> {
        ids.into_iter()
            .map(|id| id.ok_or_else(|| refuse("Partial STEP /3 identity metadata")))
            .collect()
    };
    model.1.vertices = finish(vertex_ids)?;
    model.1.edges = finish(edge_ids)?;
    model.1.loops = finish(loop_ids)?;
    model.1.faces = finish(face_ids)?;
    model.1.shells = finish(shell_ids)?;
    model.1.bodies = finish(body_ids)?;
    model.remap_identity_lineage(&remap);
    Ok(crate::step_interchange::StepIdentityReport {
        preserved: true,
        source: "internal-metadata",
        preserved_count: count,
        created_count: 0,
        lost_count: 0,
    })
}

#[path = "step_interchange_v3/import_routes.rs"]
mod import_routes;
pub use import_routes::{
    import_step_geometry,import_step_geometry_with_scene,import_step_shared_scene,BoundPmi,StepGeometryImport,
    import_step_v10_with_pmi, import_step_v10_with_scene, StepImportWithPmi,
    AnnotatedStep,StepDatumInput,StepDimensionInput,StepDimensionKind,StepToleranceInput,append_step_requirements,append_step_tolerances,append_step_presentation,
    import_step_shared_assembly, import_step_occurrence_colours, import_named_step_assembly, import_step_product_paths, export_step_product_subassembly, replace_step_product_at_path, move_step_product_branch, step_branch_parts_list, step_branch_bounds, step_branch_mass_properties, StepBranchPartQuantity, NamedStepAssembly, StepPartsListRow, StepPartSurfaceUsage, StepPartQuantityChange, StepAssemblyOccurrence, StepClearanceCheck, StepClearanceStatus, StepMinimumClearance, StepMaterialDelta, StepRayMaterialCoverage, StepSharedAssembly,
    export_step_v10, import_step_v3, import_step_v3_with_metadata, import_step_v4,
    import_step_v5, import_step_v6, import_step_v7, import_step_v8, import_step_v9,
    import_step_v9_with_metadata, import_step_scene, import_step_v10,
};
#[cfg(test)] use import_routes::import_step_direct;

#[cfg(test)]
#[path = "tests/step_semantic_metadata.rs"]
mod semantic_metadata_tests;
#[cfg(test)]
#[path = "tests/step_interchange_v3.rs"]
mod tests;
#[path = "step_interchange_v3/point_inverse.rs"]
mod point_inverse;
use point_inverse::isolate_curve_point;
