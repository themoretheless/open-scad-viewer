//! Stateless B-rep edits. Each entry point verifies the actual source and
//! binds indices to immutable topology IDs before making an edit replayable.
use brep_core::{
    Model, TopoId,
    analysis::surface_classify::Axis,
    analytic_features::{EdgeFinish, finish_edge},
    direct_edit::{self as de, CarrierChange, DeleteFaceStrategy as Strategy, FaceShift},
};
use bridge_codec::{Result, Value, encode, field, input, json, require_exact_fields};
use nurbs_core::foundation::guards::Budget;
mod blend;
mod features;
mod grid;
mod history;
mod boss_thread;
mod hole;
mod lighten;
pub(super) mod reface;
mod resize_round;
mod simplify;
mod tooth;
pub(super) fn journal(v: Value) -> Result<Value> {
    history::run(v)
}

pub(super) fn budget() -> Budget {
    Budget {
        max_iterations: 20_000_000,
        max_depth: 32,
        ..Default::default()
    }
}
fn ids(m: &Model, faces: &[usize]) -> Vec<String> {
    faces.iter().map(|&i| m.1.faces[i].to_string()).collect()
}
fn checked(m: &Model) -> Result<()> {
    if m.faces.is_empty() || m.faces.len() > 4096 || m.edges.len() > 16384 || m.bodies.len() != 1 {
        return Err(input(
            "Use one B-rep solid with up to 4096 faces and 16384 edges",
        ));
    }
    m.validate()?;
    if !m.persistent_naming_complete() {
        return Err(input("Incomplete topology identities"));
    }
    Ok(())
}
fn check_stock(v: &Value) -> Result<()> {
    let keys: &[&str] = match v["kind"].as_str() {
        None | Some("gear" | "block") => return Ok(()),
        Some("torus") => &["kind", "center", "axis", "major", "minor"],
        Some("sphere") if v.get("poleCharts").is_some() => {
            let _: bool = field(v, "poleCharts")?;
            &["kind", "center", "radius", "poleCharts"]
        }
        Some("sphere") => &["kind", "center", "radius"],
        Some("cylinder") => &["kind", "origin", "axis", "radius", "heights"],
        Some("cone") => &["kind", "apex", "axis", "radius", "height"],
        Some("tube") => &[
            "kind",
            "origin",
            "axis",
            "outerRadius",
            "innerRadius",
            "height",
        ],
        Some("frustum") => &[
            "kind",
            "origin",
            "axis",
            "bottomRadius",
            "topRadius",
            "height",
        ],
        _ => return Err(input("Unsupported direct stock")),
    };
    require_exact_fields(v, keys, "Direct stock")
}

fn model(v: &mut Value) -> Result<Model> {
    check_stock(&v["model"])?;
    let m = if v["model"]["kind"].as_str() == Some("block") {
        let x = &v["model"];
        require_exact_fields(x, &["kind", "min", "max"], "Block")?;
        brep_core::cuboid(field(x, "min")?, field(x, "max")?)?
    } else {
        super::solids::operand(v, "model")?
    };
    checked(&m)?;
    Ok(m)
}

fn bind(list: &[TopoId], v: &Value) -> Result<usize> {
    let i = if let Some(s) = v.as_str() {
        let id = TopoId::parse(s).map_err(input)?;
        list.iter().position(|x| *x == id)
    } else {
        v.as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n < list.len())
    };
    i.ok_or_else(|| {
        bridge_codec::Error::new(
            "BREP_DIRECT_SELECTION_STALE",
            "The requested topology no longer exists on the source body",
        )
    })
}
fn fields(edit: &Value) -> Result<&str> {
    let k = edit["kind"]
        .as_str()
        .ok_or_else(|| input("Missing direct operation kind"))?;
    let boss_keys;
    let expected: &[&str] = match k {
        "recognize" => &["kind"],
        "remove" => &["kind", "feature", "faceIds"],
        "defeature" => &["kind", "fillets", "holes", "pockets", "dryRun"],
        "move" => &["kind", "face", "vectorMm", "scope"],
        "offset" => &["kind", "face", "distanceMm", "scope"],
        "rechart" => &[
            "kind",
            "face",
            "uRange",
            "vRange",
            "transpose",
            "requireExactUv",
        ],
        "replace" => &["kind", "face", "target"],
        "tweak" => &["kind", "face", "origin", "axis", "angleDeg"],
        "delete" => &["kind", "face", "strategy"],
        "snap" => &["kind", "face", "toleranceMm"],
        "canonicalize" => &[
            "kind",
            "toleranceMm",
            "areaDeltaCapMm2",
            "maxCandidates",
            "maxAgreementCells",
        ],
        "simplify" => simplify::KEYS,
        "split-face" => &["kind", "face", "vertices"],
        "merge-grid" => &["kind", "faceIds"],
        "reface" => &["kind", "faceIds", "join"],
        "resize-round" => &["kind", "faceIds", "radiusMm", "connected"],
        "join-faces" => &["kind", "edge"],
        "split-edge" => &["kind", "edge", "parameter"],
        "join-edges" => &["kind", "edge", "vertex"],
        "blend" => &["kind", "edges"],
        "tooth" => tooth::KEYS,
        "lighten" => lighten::KEYS,
        "hole" => hole::keys(edit),
        "boss-thread" => {
            boss_keys = boss_thread::keys(edit);
            &boss_keys
        }
        "fillet" => &["kind", "edge", "radiusMm"],
        "chamfer" => &["kind", "edge", "distanceMm"],
        _ => return Err(input("Unsupported direct operation")),
    };
    require_exact_fields(edit, expected, "Direct operation")?;
    Ok(k)
}

fn canonical(m: &Model, edit: &Value) -> Result<Value> {
    if fields(edit)? == "blend" {
        return blend::canonical(m, edit);
    }
    let mut op = edit.clone();
    if matches!(edit["kind"].as_str(), Some("merge-grid" | "reface" | "resize-round")) {
        op["faceIds"] = json!(ids(m, &grid::indices(m, edit)?));
    }
    for (k, list) in [
        ("face", &m.1.faces),
        ("edge", &m.1.edges),
        ("vertex", &m.1.vertices),
    ] {
        if let Some(v) = edit.get(k) {
            let i = bind(list, v)?;
            op[k] = json!(list[i].to_string());
        }
    }
    if edit.get("vertices").is_some() {
        let ends = cut_ends(m, edit)?;
        let names = ends.iter().flatten().map(|&v| m.1.vertices[v].to_string());
        op["vertices"] = json!(names.collect::<Vec<_>>());
    }
    Ok(op)
}
/// The ends of one or more cuts, listed in pairs.
fn cut_ends(m: &Model, v: &Value) -> Result<Vec<[usize; 2]>> {
    let ends = field::<Vec<Value>>(v, "vertices")?;
    if ends.is_empty() || !ends.len().is_multiple_of(2) {
        return Err(input("Give two vertices for every cut"));
    }
    ends.chunks(2)
        .map(|p| Ok([bind(&m.1.vertices, &p[0])?, bind(&m.1.vertices, &p[1])?]))
        .collect()
}
fn euler(m: &Model, v: &Value, k: &str) -> Result<(Model, Value)> {
    use brep_core::{healing, retained_uv_boolean as uv};
    let edge = || bind(&m.1.edges, &v["edge"]);
    match k {
        "split-face" => {
            let face = bind(&m.1.faces, &v["face"])?;
            let out = uv::split_face_along_cuts(m, face, &cut_ends(m, v)?)?;
            let faces: Vec<_> = std::iter::once(face)
                .chain(m.faces.len()..out.faces.len())
                .collect();
            let holes: Vec<_> = (faces.iter())
                .map(|&i| out.faces[i].holes.len())
                .collect();
            let report = json!({"childIds":ids(&out,&faces),"holeCounts":holes,
                "edgeId":out.1.edges[m.edges.len()].to_string(),"edge":m.edges.len()});
            Ok((out, report))
        }
        "join-faces" => {
            let out = uv::join_faces_at_edge(m, edge()?)?;
            let record = out
                .1
                .lineage
                .last()
                .ok_or_else(|| input("Missing joined face"))?;
            let report = json!({"faceId":record.children[0].to_string()});
            Ok((out, report))
        }
        "split-edge" => {
            let i = edge()?;
            let out = healing::insert_edge_vertex(m, i, field(v, "parameter")?)?;
            let pair = [i, m.edges.len()];
            let report = json!({"children":pair,"childIds":pair.map(|i|out.1.edges[i].to_string()),
                "vertex":m.vertices.len(),"vertexId":out.1.vertices[m.vertices.len()].to_string()});
            Ok((out, report))
        }
        "join-edges" => {
            let out = healing::remove_edge_vertex(m, edge()?, bind(&m.1.vertices, &v["vertex"])?)?;
            let record = out
                .1
                .lineage
                .last()
                .ok_or_else(|| input("Missing joined edge"))?;
            let report = json!({"edgeId":record.children[0].to_string()});
            Ok((out, report))
        }
        _ => Err(input("Unsupported Euler operation")),
    }
}

fn carrier(m: &Model, f: usize, action: CarrierChange) -> Result<(Model, Value)> {
    let r = de::edit_carrier(m, f, action, 1_000_000)?;
    Ok((
        r.model,
        json!({"carrier":r.carrier,"drivenFaceIds":ids(m,&r.driven_faces),
        "adjacentFaceIds":ids(m,&r.adjacent_faces),"oldRadiiMm":r.old_radii_mm,
        "newRadiiMm":r.new_radii_mm,"shiftMm":r.shift_mm,"volumeBeforeMm3":r.volume_before_mm3,
        "volumeAfterMm3":r.volume_after_mm3,"supportErrorMm":r.support_error_mm}),
    ))
}
/// Faces of any shape, for which the special constructions gave `reason`. They
/// move with everything that continues them smoothly. A wrong request keeps its
/// first reason, and so does a body of flat faces.
fn shifted(
    m: &Model,
    face: usize,
    shift: FaceShift,
    reason: bridge_codec::Error,
    b: &Budget,
) -> Result<(Model, Value)> {
    let flat = |f: &brep_core::Face| f.surface.degree_u == 1 && f.surface.degree_v == 1;
    if !reason.code.ends_with("_UNSUPPORTED") || m.0.faces.iter().all(flat) {
        return Err(reason);
    }
    let r = de::shift_faces(m, &[face], shift, b)?;
    Ok((
        r.model,
        json!({"carrier":r.kind,"drivenFaceIds":ids(m,&r.moved_faces),"oldRadiiMm":[],"newRadiiMm":[],
        "autoExpanded":r.moved_faces.len() > 1,"maxDeviationMm":r.max_deviation_mm,
        "volumeBeforeMm3":r.volume_before_mm3,"volumeAfterMm3":r.volume_after_mm3}),
    ))
}
fn replacement_result(r: de::ReplaceFaceReport) -> Result<(Model, Value)> {
    Ok((
        r.model,
        json!({"targetKind":r.target_kind,"roundedUvPoles":r.rounded_uv_poles,"retrimmedVertices":r.retrimmed_vertices,
                "reauthoredEdges":r.reauthored_edges,"recomputedPcurves":r.recomputed_pcurves,
                "correspondences":r.correspondences.iter().map(|c|json!({"edge":c.edge,"exact":c.exact,
                "agreementCells":c.agreement_cells,"maxResidualMm":c.max_residual_mm})).collect::<Vec<_>>(),
                "maxSurfaceResidualMm":r.max_surface_residual_mm,"rebuiltFaces":r.rebuilt_faces,
                "reusedFaces":r.reused_faces,"volumeBeforeMm3":r.volume_before_mm3,"volumeAfterMm3":r.volume_after_mm3}),
    ))
}

fn replace(m: &Model, f: usize, t: &Value, b: &Budget) -> Result<(Model, Value)> {
    let check = |fields: &[&str]| require_exact_fields(t, fields, "Replacement surface");
    let change = match t["kind"].as_str() {
        Some("surface") => {
            check(&["kind", "surface"])?;
            let r = de::replace_face(m, f, &field(t, "surface")?, b)?;
            return replacement_result(r);
        }
        Some("frustum") => {
            check(&["kind", "radiiMm"])?;
            CarrierChange::Frustum {
                radii_mm: field(t, "radiiMm")?,
            }
        }
        Some("cap") => {
            check(&["kind", "pointMm"])?;
            CarrierChange::Cap {
                point_mm: field(t, "pointMm")?,
            }
        }
        Some("sphere") => {
            check(&["kind", "radiusMm"])?;
            CarrierChange::Sphere {
                radius_mm: field(t, "radiusMm")?,
            }
        }
        Some("tube") => {
            check(&["kind", "outerMm", "innerMm"])?;
            CarrierChange::Tube {
                outer_mm: field(t, "outerMm")?,
                inner_mm: field(t, "innerMm")?,
            }
        }
        Some("torus") => {
            check(&["kind", "majorMm", "minorMm"])?;
            CarrierChange::Torus {
                major_mm: field(t, "majorMm")?,
                minor_mm: field(t, "minorMm")?,
            }
        }
        _ => return Err(input("Unsupported replacement surface")),
    };
    carrier(m, f, change)
}
fn execute(m: &Model, v: &Value) -> Result<(Model, Value)> {
    let b = &budget();
    let k = fields(v)?;
    let face = || bind(&m.1.faces, &v["face"]);
    let edge = || bind(&m.1.edges, &v["edge"]);
    match k {
        "split-face" | "split-edge" | "join-faces" | "join-edges" => euler(m, v, k),
        "recognize" => Ok((m.clone(), features::scan(m, b)?)),
        "remove" => features::remove(m, v, b),
        "defeature" => features::batch(m, v, b),
        "canonicalize" => simplify::canonicalize(m, v, b),
        "simplify" => simplify::execute(m, v, b),
        "blend" => blend::execute(m, v),
        "tooth" => tooth::execute(m, v),
        "merge-grid" => grid::execute(m, v),
        "reface" => reface::execute(m, v, b),
        "resize-round" => resize_round::execute(m, v, b),
        "lighten" => lighten::execute(m, v),
        "hole" => hole::execute(m, v),
        "boss-thread" => boss_thread::execute(m, v),
        "fillet" | "chamfer" => {
            let i = edge()?;
            let finish = if k == "fillet" {
                EdgeFinish::Round {
                    radius_mm: field(v, "radiusMm")?,
                }
            } else {
                EdgeFinish::Chamfer {
                    distance_mm: field(v, "distanceMm")?,
                }
            };
            let (next, cert) = finish_edge(m, i, finish)?;
            Ok((
                next,
                json!({"edgeId":m.1.edges[i].to_string(),"capability":cert.capability}),
            ))
        }
        "move" => {
            let f = face()?;
            let vector_mm = field(v, "vectorMm")?;
            match v["scope"].as_str() {
                Some("carrier") => carrier(m, f, CarrierChange::Translate { vector_mm }),
                Some("plane") => {
                    let r = match de::move_support(m, f, vector_mm, b) {
                        Err(e) => return shifted(m, f, FaceShift::Vector(vector_mm), e, b),
                        done => done?,
                    };
                    Ok((
                        r.model,
                        json!({"signedDistanceMm":r.signed_distance_mm,"drivenFaceIds":ids(m,&r.driven_faces),
                        "absorbedFaceIds":ids(m,&r.absorbed_faces),"volumeBeforeMm3":r.volume_before_mm3,"volumeAfterMm3":r.volume_after_mm3}),
                    ))
                }
                _ => Err(input("Select plane or carrier scope for a move")),
            }
        }
        "offset" => {
            let f = face()?;
            let distance_mm = field(v, "distanceMm")?;
            let strict = match v["scope"].as_str() {
                Some("carrier") => return carrier(m, f, CarrierChange::Offset { distance_mm }),
                Some("strict") => true,
                Some("local") => false,
                _ => return Err(input("Select local, strict or carrier scope for an offset")),
            };
            let r = match de::offset_face(m, f, distance_mm, de::OffsetOptions { strict }, b) {
                // The distance of a cylinder is the change of its radius.
                Err(e) if !strict => {
                    let inward = f < m.0.faces.len() && de::bore_wall(m, f, b)?;
                    let along = if inward { -distance_mm } else { distance_mm };
                    return shifted(m, f, FaceShift::Normal(along), e, b);
                }
                done => done?,
            };
            Ok((
                r.model,
                json!({"carrier":r.kind,"drivenFaceIds":ids(m,&r.offset_faces),
                "oldRadiiMm":r.old_radii,"newRadiiMm":r.new_radii,"autoExpanded":r.auto_expanded,
                "volumeBeforeMm3":r.volume_before_mm3,"volumeAfterMm3":r.volume_after_mm3}),
            ))
        }
        "rechart" => {
            let options = de::RechartOptions {
                endpoints: [field(v, "uRange")?, field(v, "vRange")?],
                transpose: field(v, "transpose")?,
                require_exact_uv: field(v, "requireExactUv")?,
            };
            replacement_result(de::rechart_face(m, face()?, options, b)?)
        }
        "replace" => replace(m, face()?, &v["target"], b),
        "tweak" => {
            let axis = Axis {
                point: field(v, "origin")?,
                direction: field(v, "axis")?,
            };
            let (f, angle) = (face()?, field::<f64>(v, "angleDeg")?.to_radians());
            let r = match de::tweak_face(m, f, axis, angle, b) {
                Err(e) => return shifted(m, f, FaceShift::Turn(axis, angle), e, b),
                done => done?,
            };
            Ok((
                r.model,
                json!({"drivenFaceIds":ids(m,&r.driven_faces),"movedVertices":r.moved_vertices,
                "volumeBeforeMm3":r.volume_before_mm3,"volumeAfterMm3":r.volume_after_mm3}),
            ))
        }
        "snap" => {
            let r = de::snap_face_to_analytic(m, face()?, field(v, "toleranceMm")?, b)?;
            Ok((
                r.model,
                json!({"carrier":r.target_kind,"maxSampleDeviationMm":r.max_deviation_mm,
                "maxBoundaryDeviationMm":r.max_boundary_deviation_mm,"snappedFaces":r.snapped_faces,
                "deviationUpperMm":r.axial_direction.map(|_|r.max_deviation_mm),"axialDirection":r.axial_direction,
                "analyticResidualMm":r.analytic_residual_mm,"removedPoles":r.removed_poles}),
            ))
        }
        "delete" => {
            let strategy = match v["strategy"].as_str() {
                Some("auto") => Strategy::Auto,
                Some("extend") => Strategy::Extend,
                Some("patch") => Strategy::Patch,
                Some("cap") => Strategy::Cap,
                _ => return Err(input("Choose auto, extend, patch or cap")),
            };
            let r = de::delete_face(
                m,
                face()?,
                de::DeleteFaceOptions::with_strategy(strategy),
                b,
            )?;
            Ok((
                r.model,
                json!({"strategy":format!("{:?}",r.strategy),"deletedWithFaceIds":ids(m,&r.deleted_with),
                "boundaryEdges":r.boundary_edge_count,
                "eulerCharacteristic":r.euler_characteristic,"maxG0GapMm":r.max_g0_gap_mm}),
            ))
        }
        _ => Err(input("Unsupported direct operation")),
    }
}

fn perform(m: &Model, edit: &Value) -> Result<(Model, Value)> {
    let (next, mut report) = execute(m, edit)?;
    next.validate()?;
    if !next.persistent_naming_complete() {
        return Err(input("The edit left incomplete topology names"));
    }
    report["sourceFaces"] = json!(m.faces.len());
    report["resultFaces"] = json!(next.faces.len());
    report["closed"] = json!(!next.bodies.is_empty() && next.shells.iter().all(|s| s.closed));
    Ok((next, report))
}

pub(super) fn run(mut v: Value) -> Result<Value> {
    require_exact_fields(&v, &["op", "model", "edit"], "Direct edit")?;
    let m = model(&mut v)?;
    let edit = canonical(&m, &v["edit"])?;
    let (out, report) = perform(&m, &edit)?;
    Ok(json!({"model":encode(out)?,"edit":edit,"report":report}))
}
