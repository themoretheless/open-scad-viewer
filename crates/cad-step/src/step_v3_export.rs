//! STEP `/3`–`/9` writer, periodic carrier reconstruction, and `/8` regularity certification.

use brep_core::analytic_features::FeatureCertificate;
use crate::step_interchange_v3::{
    MAX_OUTPUT_BYTES, STEP_INTERCHANGE_V3_CAPABILITY, STEP_INTERCHANGE_V4_CAPABILITY,
    STEP_INTERCHANGE_V5_CAPABILITY, STEP_INTERCHANGE_V6_CAPABILITY,
    STEP_INTERCHANGE_V7_CAPABILITY, STEP_INTERCHANGE_V8_CAPABILITY,
    STEP_INTERCHANGE_V9_CAPABILITY, StepRegularityEvidence, StepSemanticMetadata, StepV3Report,
    StepV8Certificate, refuse,
};
use crate::step_interchange_v3::step_xde::{StepValidationProperties, validation};
use crate::step_part21::{Value, parse};
use brep_core::{Coedge, Edge, Face, FaceUse, Loop, Model, TopoId, TopoKind};
use nurbs_core::{Result, curve::Curve, surface::Surface};
use std::collections::{BTreeMap, BTreeSet};


/// Structural fingerprint for deduplicating emitted geometry. The export used
/// to key deduplication on the full `Debug` text of every surface/curve,
/// which formats every control point and knot; a bit hash plus structural
/// comparison is the same equivalence without the text.
fn mix_bits(hash: &mut u64, value: u64) {
    *hash ^= value;
    *hash = hash.wrapping_mul(0x100_0000_01b3);
}

fn surface_fingerprint(surface: &Surface) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    mix_bits(&mut hash, surface.degree_u as u64);
    mix_bits(&mut hash, surface.degree_v as u64);
    mix_bits(&mut hash, u64::from(surface.periodic_u));
    mix_bits(&mut hash, u64::from(surface.periodic_v));
    for knot in surface.knots_u.iter().chain(&surface.knots_v) {
        mix_bits(&mut hash, knot.to_bits());
    }
    for row in &surface.control_points {
        for point in row {
            for value in point {
                mix_bits(&mut hash, value.to_bits());
            }
        }
    }
    for row in &surface.weights {
        for value in row {
            mix_bits(&mut hash, value.to_bits());
        }
    }
    hash
}

fn surface_structurally_equal(a: &Surface, b: &Surface) -> bool {
    a.degree_u == b.degree_u
        && a.degree_v == b.degree_v
        && a.periodic_u == b.periodic_u
        && a.periodic_v == b.periodic_v
        && a.knots_u.len() == b.knots_u.len()
        && a.knots_v.len() == b.knots_v.len()
        && a.knots_u.iter().zip(&b.knots_u).all(|(x, y)| x.to_bits() == y.to_bits())
        && a.knots_v.iter().zip(&b.knots_v).all(|(x, y)| x.to_bits() == y.to_bits())
        && a.control_points.len() == b.control_points.len()
        && a.control_points.iter().zip(&b.control_points).all(|(ra, rb)| {
            ra.len() == rb.len()
                && ra.iter().zip(rb).all(|(pa, pb)| {
                    pa.len() == pb.len()
                        && pa.iter().zip(pb).all(|(x, y)| x.to_bits() == y.to_bits())
                })
        })
        && a.weights.len() == b.weights.len()
        && a.weights.iter().zip(&b.weights).all(|(ra, rb)| {
            ra.len() == rb.len() && ra.iter().zip(rb).all(|(x, y)| x.to_bits() == y.to_bits())
        })
}

fn curve_fingerprint(curve: &Curve) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    mix_bits(&mut hash, curve.degree as u64);
    mix_bits(&mut hash, u64::from(curve.periodic));
    for knot in &curve.knots {
        mix_bits(&mut hash, knot.to_bits());
    }
    for point in &curve.control_points {
        for value in point {
            mix_bits(&mut hash, value.to_bits());
        }
    }
    for weight in &curve.weights {
        mix_bits(&mut hash, weight.to_bits());
    }
    hash
}

fn curve_structurally_equal(a: &Curve, b: &Curve) -> bool {
    a.degree == b.degree
        && a.periodic == b.periodic
        && a.knots.len() == b.knots.len()
        && a.knots.iter().zip(&b.knots).all(|(x, y)| x.to_bits() == y.to_bits())
        && a.control_points.len() == b.control_points.len()
        && a.control_points.iter().zip(&b.control_points).all(|(pa, pb)| {
            pa.len() == pb.len() && pa.iter().zip(pb).all(|(x, y)| x.to_bits() == y.to_bits())
        })
        && a.weights.len() == b.weights.len()
        && a.weights.iter().zip(&b.weights).all(|(x, y)| x.to_bits() == y.to_bits())
}

pub(crate) const STEP_V6_AUTHORED_CHART_MARKER: &str = "authored-chart-v1";

mod carriers;
mod closed;
mod representation;
mod spline_set;
pub use spline_set::export_step_splines;
mod face_attributes;
pub use face_attributes::StepFaceAttributes;
mod length_unit;
use length_unit::Encoding;
pub use length_unit::StepLengthUnit;
mod encoding;
pub(crate) use encoding::{
    Writer, canonical_face_senses, emit_curve_source, emit_curve_v5, emit_surface_source,
    enforce_output_limit, refs_text,
};
use encoding::{
    emit_curve, emit_surface, emit_surface_v5, floats, quadratic_patch_knots,
};

/// Display material bound to an assembly occurrence. RGB channels are in 0..=1.
pub struct StepOccurrenceColour<'a> {
    pub name: &'a str,
    pub rgb: [f64; 3],
}

/// A named node between the assembly root and its parts. Parents precede children.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepAssemblyGroup<'a> {
    pub name: &'a str,
    pub parent: Option<usize>,
    /// Rigid frame of the group in its parent, in millimetres.
    pub placement: [[f64; 4]; 4],
}

impl<'a> StepAssemblyGroup<'a> {
    /// A group of the root, in the axes of the assembly.
    pub fn at_root(name: &'a str) -> Self {
        Self { name, parent: None, placement: crate::step_interchange_v3::IDENTITY_PLACEMENT }
    }
}

pub(crate) mod pcurve;

struct AssemblyExport<'a> {
    colours: Option<&'a [Option<StepOccurrenceColour<'a>>]>,
    groups: Option<(&'a [StepAssemblyGroup<'a>], &'a [Option<usize>])>,
    placements: &'a [(usize, [[f64; 4]; 4])],
    definition_tolerances: &'a [f64],
    names: Option<(&'a str, &'a [&'a str])>,
}

fn export_step_direct_impl(
    model: &Model,
    ap242_composition: bool,
    allow_degenerate: bool,
    capability: &'static str,
    semantic: Option<&StepSemanticMetadata>,
    assembly: Option<AssemblyExport<'_>>,
    encoding: Encoding<'_>,
) -> Result<(String, FeatureCertificate, StepV3Report)> {
    if let Some(semantic) = semantic {
        semantic.presentation.validate_for_model(model)?;
        semantic.xde.validate_for_model(model)?;
    }
    // AP242 reverses each cavity in ORIENTED_CLOSED_SHELL. Emit the
    // underlying shell in its own sense before canonicalizing its charts.
    let shell_geometry = (ap242_composition && model.bodies.iter().any(|b| !b.inner_shells.is_empty())).then(|| {
        let mut geometry = model.clone();
        for shell in model.bodies.iter().flat_map(|body| &body.inner_shells) {
            for face in &mut geometry.0.shells[*shell].faces {
                face.reversed = !face.reversed;
            }
        }
        geometry
    });
    let model = shell_geometry.as_ref().unwrap_or(model);
    // /6 exchanges the authored chart directly, including its original face
    // senses. Other routes mirror reversed faces into canonical forward charts.
    let mut canonical = (capability != STEP_INTERCHANGE_V6_CAPABILITY)
        .then(|| canonical_face_senses(model))
        .transpose()?;
    if capability == STEP_INTERCHANGE_V9_CAPABILITY && let Some(charts) = &mut canonical {
        closed::canonicalize(charts)?;
    }
    let model = canonical.as_ref().unwrap_or(model);
    let allow_open_shells = capability == STEP_INTERCHANGE_V9_CAPABILITY;
    if (!allow_open_shells && model.bodies.is_empty())
        || (!allow_open_shells && model.shells.iter().any(|s| !s.closed))
    {
        return Err(refuse(
            "STEP /3 through /8 export closed manifold bodies only",
        ));
    }
    if model.bodies.is_empty() && !model.shells.iter().any(|shell| !shell.closed) {
        return Err(refuse("STEP /9 export requires a solid body or open shell"));
    }
    for attributes in encoding.attributes {
        attributes.validate(model.faces.len())?;
    }
    let mut w = Writer::new();
    w.unit = encoding.unit;
    let with_history = capability == STEP_INTERCHANGE_V9_CAPABILITY && assembly.is_none();
    if encoding.share_points || assembly.is_some() {
        w.enable_point_sharing();
    }
    let carriers::Carriers { vertex_entities, loop_face, surfaces, curves3 } =
        carriers::write(&mut w, model, ap242_composition, capability == STEP_INTERCHANGE_V9_CAPABILITY);
    // /6 is the versioned, literal authored-chart format, including the
    // original coedge-oriented pcurves. Keep its documented legacy clock.
    let world_sense = ap242_composition && capability != STEP_INTERCHANGE_V6_CAPABILITY;
    let pcurve_context = ap242_composition.then(|| {
        let parametric=if world_sense { "PARAMETRIC_REPRESENTATION_CONTEXT()" } else { "" };
        w.emit(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(2){parametric}REPRESENTATION_CONTEXT('','2D'))"))
    });
    let mut pcurves_by_edge = vec![Vec::<usize>::new(); model.edges.len()];
    let mut pcurve_surfaces_by_edge = vec![Vec::<usize>::new(); model.edges.len()];
    let mut pcurve_cache=pcurve::Curves::default();
    let share_pcurves=capability==STEP_INTERCHANGE_V9_CAPABILITY || !ap242_composition;
    for (li, loop_) in model.loops.iter().enumerate() {
        for c in &loop_.coedges {
            let face = match loop_face[li] {
                usize::MAX => return Err(refuse("Loop has no owning face")),
                face => face,
            };
            let reference=pcurve_cache.emit(&mut w,c,pcurve_context,share_pcurves,world_sense)?;
            let pc = w.emit(format!("PCURVE('',#{},#{reference})", surfaces[face]));
            pcurves_by_edge[c.edge].push(pc);
            pcurve_surfaces_by_edge[c.edge].push(surfaces[face]);
        }
    }
    // Edge -> its coedge uses with the owning face, in (loop, coedge) order:
    // the per-edge scan used to walk every coedge and every face.
    let mut edge_usages: Vec<Vec<(usize, usize)>> = vec![Vec::new(); model.edges.len()];
    for (li, loop_) in model.loops.iter().enumerate() {
        for (ci, coedge) in loop_.coedges.iter().enumerate() {
            if coedge.edge >= edge_usages.len() {
                return Err(refuse("Coedge references unknown edge"));
            }
            edge_usages[coedge.edge].push((li, ci));
        }
    }
    let mut edge_entities = Vec::new();
    for (i, e) in model.edges.iter().enumerate() {
        if e.degenerate && !allow_degenerate {
            return Err(refuse(
                "Pole/degenerate edges are typed-refused before STEP /6",
            ));
        }
        let usages = edge_usages[i]
            .iter()
            .map(|&(li, ci)| {
                let face = loop_face[li];
                (surfaces[face], face, &model.loops[li].coedges[ci])
            })
            .collect::<Vec<_>>();
        let mut seam = false;
        for a in 0..usages.len() {
            for b in a + 1..usages.len() {
                if usages[a].0 != usages[b].0 {
                    continue;
                }
                let da = usages[a].2.pcurve.domain();
                let db = usages[b].2.pcurve.domain();
                let pa = usages[a].2.pcurve.evaluate((da[0] + da[1]) / 2.)?.point;
                let pb = usages[b].2.pcurve.evaluate((db[0] + db[1]) / 2.)?.point;
                let surface = &model.faces[usages[a].1].surface;
                let periods = [
                    surface.knots_u[surface.knots_u.len() - surface.degree_u - 1]
                        - surface.knots_u[surface.degree_u],
                    surface.knots_v[surface.knots_v.len() - surface.degree_v - 1]
                        - surface.knots_v[surface.degree_v],
                ];
                seam |= (pa[0] - pb[0]).abs() >= (periods[0] - 1e-8)
                    || (pa[1] - pb[1]).abs() >= (periods[1] - 1e-8);
            }
        }
        let sc = w.emit(format!(
            "{}('',#{},({}),.PCURVE_S1.)",
            if ap242_composition && seam {
                "SEAM_CURVE"
            } else {
                "SURFACE_CURVE"
            },
            curves3[i],
            refs_text(&pcurves_by_edge[i])
        ));
        edge_entities.push(w.emit(format!(
            "EDGE_CURVE('',#{},#{},#{sc},.T.)",
            vertex_entities[e.vertices[0]], vertex_entities[e.vertices[1]]
        )));
    }
    let loop_entities = closed::emit_loops(&mut w, model, &edge_entities);
    let mut face_reversed = vec![None; model.faces.len()];
    for shell in &model.shells {
        for usage in &shell.faces {
            if face_reversed[usage.face]
                .replace(usage.reversed)
                .is_some_and(|prior| prior != usage.reversed)
            {
                return Err(refuse("A shared face has inconsistent shell-use senses"));
            }
        }
    }
    let mut face_entities = Vec::new();
    for (i, f) in model.faces.iter().enumerate() {
        let mut bounds = vec![w.emit(format!(
            "FACE_OUTER_BOUND('',#{},.T.)",
            loop_entities[f.outer]
        ))];
        bounds.extend(
            f.holes
                .iter()
                .map(|h| w.emit(format!("FACE_BOUND('',#{},.T.)", loop_entities[*h]))),
        );
        face_entities.push(w.emit(format!(
            "ADVANCED_FACE('',({}),#{},.{})",
            refs_text(&bounds),
            surfaces[i],
            if face_reversed[i].unwrap_or(false) {
                "F."
            } else {
                "T."
            }
        )));
    }
    let mut shell_entities = Vec::new();
    for s in &model.shells {
        shell_entities.push(w.emit(format!(
            "{}('',({}))",
            if s.closed {
                "CLOSED_SHELL"
            } else {
                "OPEN_SHELL"
            },
            refs_text(
                &s.faces
                    .iter()
                    .map(|u| face_entities[u.face])
                    .collect::<Vec<_>>()
            )
        )));
    }
    let mut body_entities = Vec::new();
    for b in &model.bodies {
        body_entities.push(if b.inner_shells.is_empty() {
            w.emit(format!(
                "MANIFOLD_SOLID_BREP('',#{})",
                shell_entities[b.outer_shell]
            ))
        } else {
            if ap242_composition {
                let voids = b
                    .inner_shells
                    .iter()
                    .map(|s| {
                        w.emit(format!(
                            "ORIENTED_CLOSED_SHELL('',*,#{},.F.)",
                            shell_entities[*s]
                        ))
                    })
                    .collect::<Vec<_>>();
                w.emit(format!(
                    "BREP_WITH_VOIDS('',#{},({}))",
                    shell_entities[b.outer_shell],
                    refs_text(&voids)
                ))
            } else {
                w.emit(format!(
                    "BREP_WITH_VOIDS('',#{},({}))",
                    shell_entities[b.outer_shell],
                    refs_text(
                        &b.inner_shells
                            .iter()
                            .map(|s| shell_entities[*s])
                            .collect::<Vec<_>>()
                    )
                ))
            }
        });
    }
    let surface_models = model
        .shells
        .iter()
        .enumerate()
        .filter(|(_, shell)| !shell.closed)
        .map(|(index, _)| {
            w.emit(format!(
                "SHELL_BASED_SURFACE_MODEL('',(#{s}))",
                s = shell_entities[index]
            ))
        })
        .collect::<Vec<_>>();
    let unit = encoding.unit.emit(&mut w);
    if ap242_composition {
        representation::write_representation(
            &mut w, unit, model.tolerance_mm,
            representation::RepresentationItems { geometry_type:None, faces: &face_entities, bodies: &body_entities, surface_models: &surface_models },
            semantic, assembly,
            Some(representation::Attributes { rows: encoding.attributes, unit: encoding.unit, model, stated: encoding.stated.as_ref() }),
        )?;
    }
    if w.max_roundoff_mm > model.tolerance_mm * 0.125 {
        return Err(refuse("STEP file unit cannot retain the model coordinates within tolerance"));
    }
    let header = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('OpenSCAD Viewer retained AP242 B-rep'),'2;1');\nFILE_NAME('model.step','',(''),(''),'OpenSCAD Viewer','OpenSCAD Viewer','');\nFILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));\nENDSEC;\nDATA;\n";
    use std::fmt::Write as _;
    let rows_bytes: usize = w.rows.iter().map(|row| row.len() + 16).sum();
    let mut text = String::with_capacity(header.len() + rows_bytes);
    text.push_str(header);
    for (index, row) in w.rows.iter().enumerate() {
        let _ = writeln!(text, "#{}={row};", index + 1);
    }
    text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    enforce_output_limit(&text)?;
    let mut parsed = parse(&text)?;
    let groups: [(TopoKind, &[TopoId], &[usize]); 6] = [
        (TopoKind::Vertex, &model.1.vertices, &vertex_entities),
        (TopoKind::Edge, &model.1.edges, &edge_entities),
        (TopoKind::Loop, &model.1.loops, &loop_entities),
        (TopoKind::Face, &model.1.faces, &face_entities),
        (TopoKind::Shell, &model.1.shells, &shell_entities),
        (TopoKind::Body, &model.1.bodies, &body_entities),
    ];
    // `/4` identities carry the Merkle content digest: one hash per entity over
    // its own value with referenced digests inlined, so the export no longer
    // expands and hashes every subgraph text. Names are normalized away by the
    // digest, so rewriting them below keeps cached digests valid.
    let mut digests = crate::step_interchange_v3::MerkleCache::new();
    for (kind, ids, entities_for_kind) in groups {
        for (&topo, &entity_id) in ids.iter().zip(entities_for_kind) {
            let digest = crate::step_interchange_v3::entity_digest_merkle_cached(
                &parsed,
                entity_id,
                &mut digests,
            )?;
            let entity = parsed.get_mut(&entity_id).unwrap();
            if let Value::Call(_, args) = &mut entity.value {
                let authored_chart = if capability == STEP_INTERCHANGE_V6_CAPABILITY
                    && kind == TopoKind::Face
                {
                    format!("|{STEP_V6_AUTHORED_CHART_MARKER}")
                } else {
                    String::new()
                };
                args[0] = Value::String(format!(
                    "OSCAD_TOPO/4|{}|{}|{digest}{authored_chart}",
                    kind.as_str(),
                    topo
                ));
            }
        }
    }
    let metadata_loss = if with_history {
        let names = groups.iter().map(|(_, ids, _)| ids.len()).sum::<usize>();
        let remaining = MAX_OUTPUT_BYTES.saturating_sub(text.len() + names * 160);
        crate::step_history::append(&mut parsed, model, remaining)?
    } else { vec![] };
    text = String::with_capacity(header.len() + rows_bytes);
    text.push_str(header);
    for (id, entity) in &parsed {
        let _ = write!(text, "#{id}=");
        crate::step_part21::write_entity_value(&entity.value, &mut text);
        text.push_str(";\n");
    }
    text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    enforce_output_limit(&text)?;
    let count = model.vertices.len()
        + model.edges.len()
        + model.loops.len()
        + model.faces.len()
        + model.shells.len()
        + model.bodies.len();
    Ok((
        text,
        FeatureCertificate {
            capability,
            complete: true,
            notes: vec![
                "direct_model_export",
                "no_constructor_recognition",
                "sha256_canonical_graph_identity",
            ],
        },
        StepV3Report {
            trim_repairs: Vec::new(),
            identity: crate::step_interchange::StepIdentityReport {
                preserved: true,
                source: "internal-metadata",
                preserved_count: count,
                created_count: 0,
                lost_count: 0,
            },
            ignored_entities: vec![],
            metadata_loss,
            instance_count: parsed.len(),
            reachable_count: parsed.len(),
            definition_identities: vec![],
            occurrence_identities: vec![],
            product_hierarchy: vec![],
            external_references: vec![],
            tolerance: Default::default(),
        },
    ))
}

pub(crate) fn export_step_direct(
    model: &Model,
    ap242_composition: bool,
    allow_degenerate: bool,
    capability: &'static str,
) -> Result<(String, FeatureCertificate, StepV3Report)> {
    export_step_direct_impl(model, ap242_composition, allow_degenerate, capability, None, None, Encoding::default())
}

pub fn export_step_v3(model: &Model) -> Result<(String, FeatureCertificate, StepV3Report)> {
    export_step_direct(model, false, false, STEP_INTERCHANGE_V3_CAPABILITY)
}
pub fn export_step_v4(model: &Model) -> Result<(String, FeatureCertificate, StepV3Report)> {
    let (text, mut certificate, report) = export_step_v3(model)?;
    certificate.capability = STEP_INTERCHANGE_V4_CAPABILITY;
    certificate.notes.extend([
        "analytic_periodic_carriers_import",
        "exact_endpoint_point_selectors",
    ]);
    Ok((text, certificate, report))
}
pub fn export_step_v5(model: &Model) -> Result<(String, FeatureCertificate, StepV3Report)> {
    export_step_direct(model, true, false, STEP_INTERCHANGE_V5_CAPABILITY)
}
pub fn export_step_v6(model: &Model) -> Result<(String, FeatureCertificate, StepV3Report)> {
    export_step_direct(
        &periodicized_step_v6(model)?,
        true,
        true,
        STEP_INTERCHANGE_V6_CAPABILITY,
    )
}
pub fn export_step_v7(model: &Model) -> Result<(String, FeatureCertificate, StepV3Report)> {
    export_step_direct(
        &periodicized_step_v6(model)?,
        true,
        true,
        STEP_INTERCHANGE_V7_CAPABILITY,
    )
}
pub fn export_step_v8(model: &Model) -> Result<(String, StepV8Certificate, StepV3Report)> {
    let periodic = periodicized_step_v6(model)?;
    let certificate = certify_step_v8_topology(&periodic)?;
    let (text, _, report) =
        export_step_direct(&periodic, true, true, STEP_INTERCHANGE_V8_CAPABILITY)?;
    Ok((text, certificate, report))
}
pub fn export_step_v9(model: &Model) -> Result<(String, StepV8Certificate, StepV3Report)> {
    export_step_v9_in_units(model, StepLengthUnit::Millimetre, false)
}

/// AP242 export sharing Cartesian point entities with bit-identical coordinates.
/// Topological vertices, parameter-space dimensions and authored charts remain distinct.
pub fn export_step_v9_shared_points(model: &Model) -> Result<(String, StepV8Certificate, StepV3Report)> {
    export_step_v9_in_units(model, StepLengthUnit::Millimetre, true)
}

/// Convert only spatial coordinates, placements and lengths at emission.
/// Identity digests cover the converted records, including rational poles.
pub fn export_step_v9_in_units(model: &Model, unit: StepLengthUnit, share_points: bool) -> Result<(String, StepV8Certificate, StepV3Report)> {
    export_step_v9_with_attributes(model, unit, share_points, &[])
}

/// The same with user-defined attributes of groups of faces.
pub fn export_step_v9_with_attributes(
    model: &Model, unit: StepLengthUnit, share_points: bool, attributes: &[StepFaceAttributes],
) -> Result<(String, StepV8Certificate, StepV3Report)> {
    attributed(model, unit, share_points, attributes, None)
}

/// The same with the geometric validation properties of solid bodies.
pub fn export_step_v9_measured(
    model: &Model, unit: StepLengthUnit, attributes: &[StepFaceAttributes],
) -> Result<(String, StepV8Certificate, StepV3Report)> {
    attributed(model, unit, false, attributes, measured(model))
}

fn attributed(
    model: &Model, unit: StepLengthUnit, share_points: bool, attributes: &[StepFaceAttributes],
    stated: Option<StepValidationProperties>,
) -> Result<(String, StepV8Certificate, StepV3Report)> {
    // Compatibility API follows STEP /9 source-preserving chart semantics.
    let mut certificate = certify_step_v8_topology(model)?;
    certificate.capability = STEP_INTERCHANGE_V9_CAPABILITY;
    certificate.notes.extend([
        "certified_interior_point_selectors",
        "bounded_freeform_poles",
        "general_affine_occurrences",
        "retained_open_shell_products",
        "authored_nurbs_charts_preserved",
    ]);
    let (text, _, report) =
        export_step_direct_impl(model, true, true, STEP_INTERCHANGE_V9_CAPABILITY, None, None, Encoding { unit, share_points, attributes, stated })?;
    Ok((text, certificate, report))
}

/// The volume, area and centroid of solid bodies, which another system can compare with
/// what it reads. None for sheets and for bodies whose integrals do not converge.
fn measured(model: &Model) -> Option<StepValidationProperties> {
    let shells: usize = model.bodies.iter().map(|body| 1 + body.inner_shells.len()).sum();
    if shells == 0 || shells != model.shells.len() {
        return None;
    }
    let measure = |(tolerance, work)| brep_core::analysis::mass_properties(model, tolerance, work);
    let mass = [(1e-8, 300_000), (1e-6, 20_000_000)].into_iter().find_map(|way| measure(way).ok())?;
    Some(StepValidationProperties {
        volume_mm3: Some(mass.signed_volume_mm3),
        surface_area_mm2: Some(mass.surface_area_mm2),
        centroid_mm: Some(mass.centroid),
    })
}

mod assemblies;
pub use assemblies::{
    export_step_shared_assembly_in_units, export_grouped_step_assembly, export_grouped_step_assembly_in_units, export_nested_step_assembly_in_units, export_named_step_assembly, export_named_styled_step_assembly,
    export_planet_gear_occurrences_step, export_planetary_gear_set_step, export_step_shared_assembly,
    export_styled_step_assembly,
};

pub fn export_step_v9_with_metadata(
    model: &Model,
    semantic: &StepSemanticMetadata,
) -> Result<(String, StepV8Certificate, StepV3Report)> {
    export_v9_metadata_points(model, semantic, false)
}

/// Write typed product and face attributes together with shared Cartesian points.
pub fn export_step_v9_with_metadata_shared_points(
    model: &Model, semantic: &StepSemanticMetadata,
) -> Result<(String, StepV8Certificate, StepV3Report)> {
    export_v9_metadata_points(model, semantic, true)
}

fn export_v9_metadata_points(
    model: &Model, semantic: &StepSemanticMetadata, share_points: bool,
) -> Result<(String, StepV8Certificate, StepV3Report)> {
    let mut certificate = certify_step_v8_topology(model)?;
    certificate.capability = STEP_INTERCHANGE_V9_CAPABILITY;
    certificate.notes.extend([
        "ap214_face_body_product_presentation",
        "typed_xde_product_attributes",
        "validation_properties_preserved",
    ]);
    let (text, _, report) = export_step_direct_impl(
        model,
        true,
        true,
        STEP_INTERCHANGE_V9_CAPABILITY,
        Some(semantic),
        None,
        Encoding { share_points, ..Default::default() },
    )?;
    Ok((text, certificate, report))
}

#[path="step_v3_export/algorithm_merge_periodic_patch_grid.rs"]
mod algorithm_merge_periodic_patch_grid;
use algorithm_merge_periodic_patch_grid::merge_periodic_patch_grid;
#[path="step_v3_export/algorithm_periodicized_sphere.rs"]
mod algorithm_periodicized_sphere;
use algorithm_periodicized_sphere::periodicized_sphere;
#[path="step_v3_export/algorithm_periodic_patch_grid_compatible.rs"]
mod algorithm_periodic_patch_grid_compatible;
pub(crate) use algorithm_periodic_patch_grid_compatible::periodic_patch_grid_compatible;
#[path="step_v3_export/algorithm_periodicized_step_v6.rs"]
mod algorithm_periodicized_step_v6;
pub(crate) use algorithm_periodicized_step_v6::periodicized_step_v6;
#[path="step_v3_export/algorithm_certify_periodic_surface.rs"]
mod algorithm_certify_periodic_surface;
pub(crate) use algorithm_certify_periodic_surface::certify_periodic_surface;
#[path="step_v3_export/algorithm_certify_step_v8_topology.rs"]
mod algorithm_certify_step_v8_topology;
pub(crate) use algorithm_certify_step_v8_topology::{certify_step_v8_topology, certify_step_v8_topology_validated};
