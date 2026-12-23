use super::*;

#[derive(Debug)]
pub struct SharedPatchEdge {
    /// One retained world curve, oriented as the source boundary.
    pub curve: nurbs_core::curve::Curve,
    pub source_pcurve: nurbs_core::curve::Curve,
    pub target_pcurve: nurbs_core::curve::Curve,
    pub target_reversed: bool,
    pub agreements: [Report; 2],
    pub verification_cells: usize,
}

#[path = "sewing/trim_correspondence.rs"]
mod trim_correspondence;
use trim_correspondence::{transfer_coedge_trim, verify_coedge_use};

/// Who checks the whole model around a proven seam.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Admission {
    /// This step checks its source and its result.
    Complete,
    /// This step checks its source and numbers its result, the caller checks the result.
    Caller,
    /// A later step checks everything; the seam itself is proven now.
    Deferred,
}

fn validate_sewn_result(result: &Model, trim_transferred: bool) -> Result<()> {
    if trim_transferred {
        // Legacy sampled validation assumes one normalized full-domain map and
        // cannot express a projective trim relation. Both inputs passed it; the
        // replaced use instead has complete exact agreement and transfer proofs.
        result.validate_boundary_diagnostic_inputs()?;
    } else {
        result.validate()?;
    }
    Ok(())
}

/// Sew two boundary uses within one open shell. Retains the left world curve;
/// exact opposite endpoints and continuous agreement on both faces are needed.
/// This does not certify surface embedding or turn the shell into a solid.
pub fn sew_patch_boundaries(
    model: &Model,
    left: [usize; 2],
    right: [usize; 2],
    max_verification_cells: usize,
) -> Result<(Model, SharedPatchEdge)> {
    sew_boundaries_impl(model, left, right, max_verification_cells, Admission::Complete)
}
/// One boundary use taking part in a seam: its world curve, coedge and face
/// surface.
#[derive(Clone, Copy)]
struct SeamUse<'a> {
    curve: &'a nurbs_core::curve::Curve,
    coedge: &'a Coedge,
    surface: &'a nurbs_core::surface::Surface,
}

/// Prove that the kept use's world curve also bounds the replaced use, which
/// runs against it, and transfer the replaced use's trim onto the kept curve.
fn prove_seam(
    kept: SeamUse<'_>,
    replaced: SeamUse<'_>,
    tolerance: f64,
    max_verification_cells: usize,
) -> Result<(Option<brep_topology::CoedgeTrim>, SharedPatchEdge)> {
    let provisional = nurbs_core::thread::MappedEdge {
        curve: kept.curve.clone(),
        pcurve: kept.coedge.pcurve.clone(),
        agreement: Report {
            status: nurbs_core::curve_surface_agreement::Status::Unresolved,
            cells: 0,
            witness: None,
            witness_distance: None,
        },
        requested_world_tolerance: tolerance,
    };
    let transferred_trim =
        transfer_coedge_trim(replaced.curve, kept.curve, replaced.coedge.trim())?;
    let shared = share_patch_edge_with_trims(
        &provisional,
        kept.coedge.trim(),
        kept.surface,
        TargetUse {
            pcurve: &replaced.coedge.pcurve,
            proof: replaced.coedge.trim().map(|trim| (replaced.curve, trim)),
            surface: replaced.surface,
            reversed: true,
        },
        tolerance,
        max_verification_cells,
    )?;
    Ok((transferred_trim, shared))
}

fn invalid_sew() -> Error {
    Error::new(
        "BREP_INVALID_THREAD_PATCH",
        "Sew needs distinct forward boundary uses in one open shell",
    )
}

/// The two forward free boundary uses of a sew and their face owners.
fn select_sew_uses(model: &Model, left: [usize; 2], right: [usize; 2]) -> Result<[SeamUse<'_>; 2]> {
    if model.shells.len() != 1 || model.shells[0].closed || !model.bodies.is_empty() {
        return Err(invalid_sew());
    }
    let coedge = |address: [usize; 2]| {
        model
            .loops
            .get(address[0])
            .and_then(|l| l.coedges.get(address[1]))
            .ok_or_else(invalid_sew)
    };
    let lc = coedge(left)?;
    let rc = coedge(right)?;
    if lc.edge == rc.edge || lc.reversed || rc.reversed {
        return Err(invalid_sew());
    }
    for edge in [lc.edge, rc.edge] {
        if model
            .loops
            .iter()
            .flat_map(|l| &l.coedges)
            .filter(|c| c.edge == edge)
            .count()
            != 1
        {
            return Err(invalid_sew());
        }
    }
    let owner = |wire| {
        model
            .faces
            .iter()
            .find(|f| f.outer == wire)
            .ok_or_else(invalid_sew)
    };
    let lf = owner(left[0])?;
    let rf = owner(right[0])?;
    Ok([
        SeamUse {
            curve: &model.edges[lc.edge].curve,
            coedge: lc,
            surface: &lf.surface,
        },
        SeamUse {
            curve: &model.edges[rc.edge].curve,
            coedge: rc,
            surface: &rf.surface,
        },
    ])
}

/// Map each right-edge vertex onto the opposite left-edge vertex, refusing
/// any end that is not exactly equal.
fn sew_vertex_map(model: &Model, le: &Edge, re: &Edge) -> Result<Vec<usize>> {
    let mut vertex_map: Vec<_> = (0..model.vertices.len()).collect();
    for i in 0..2 {
        let old = re.vertices[i];
        let new = le.vertices[1 - i];
        if model.vertices[old].point != model.vertices[new].point {
            return Err(invalid_sew());
        }
        vertex_map[old] = new;
    }
    Ok(vertex_map)
}

/// Resolve endpoint unions before compacting; reject cycles rather than
/// silently assigning a different coordinate or breaking incidence.
fn compact_sewn_vertices(
    model: &Model,
    result: &mut Model,
    mut vertex_map: Vec<usize>,
) -> Result<()> {
    for i in 0..vertex_map.len() {
        let mut v = i;
        let mut steps = 0;
        while vertex_map[v] != v {
            v = vertex_map[v];
            steps += 1;
            if steps > vertex_map.len() {
                return Err(invalid_sew());
            }
        }
        vertex_map[i] = v;
    }
    let mut compact = vec![usize::MAX; vertex_map.len()];
    let mut vertices = Vec::new();
    for (i, &root) in vertex_map.iter().enumerate() {
        if i == root {
            compact[i] = vertices.len();
            vertices.push(model.vertices[i].clone());
        }
    }
    for edge in &mut result.edges {
        edge.vertices = edge.vertices.map(|v| compact[vertex_map[v]]);
    }
    result.vertices = vertices;
    Ok(())
}

pub(super) fn sew_boundaries_impl(
    model: &Model,
    left: [usize; 2],
    right: [usize; 2],
    max_verification_cells: usize,
    admission: Admission,
) -> Result<(Model, SharedPatchEdge)> {
    if admission == Admission::Complete {
        model.validate()?;
    }
    let [kept, replaced] = select_sew_uses(model, left, right)?;
    let (lc, rc) = (kept.coedge, replaced.coedge);
    let vertex_map = sew_vertex_map(model, &model.edges[lc.edge], &model.edges[rc.edge])?;
    let (transferred_trim, proof) =
        prove_seam(kept, replaced, model.tolerance_mm, max_verification_cells)?;
    let mut result = model.clone();
    result.loops[right[0]].coedges[right[1]].edge = lc.edge;
    result.loops[right[0]].coedges[right[1]].reversed = true;
    if let Some(trim) = transferred_trim {
        let coedge = result.loops[right[0]].coedges[right[1]].clone();
        result.loops[right[0]].coedges[right[1]] = coedge.with_trim(trim)?;
    }
    result.edges.remove(rc.edge);
    for c in result.loops.iter_mut().flat_map(|l| &mut l.coedges) {
        if c.edge > rc.edge {
            c.edge -= 1;
        }
    }
    compact_sewn_vertices(model, &mut result, vertex_map)?;
    if admission != Admission::Deferred {
        result.rebuild_topology_ids();
    }
    if admission == Admission::Complete {
        result.inherit_topology_ids(&[model]);
        validate_sewn_result(&result, rc.trim().is_some())?;
    }
    Ok((result, proof))
}

/// Join two single-face patch sheets using one retained source edge. Opposite
/// loop traversal and exact endpoint equality are required; no vertex healing.
/// All source inputs remain immutable, including on failed verification.
pub fn join_patch_sheets(
    source: &Model,
    target: &Model,
    source_coedge: usize,
    target_coedge: usize,
    max_verification_cells: usize,
) -> Result<(Model, SharedPatchEdge)> {
    attach_patch_sheet(
        source,
        target,
        0,
        source_coedge,
        target_coedge,
        max_verification_cells,
    )
}

/// Attach a single-loop face to a boundary edge of an existing open shell.
/// Edges already used twice refuse; no third incident face is admitted.
pub fn attach_patch_sheet(
    source: &Model,
    target: &Model,
    source_loop: usize,
    source_coedge: usize,
    target_coedge: usize,
    max_verification_cells: usize,
) -> Result<(Model, SharedPatchEdge)> {
    attach_impl(
        source,
        target,
        source_loop,
        source_coedge,
        target_coedge,
        max_verification_cells,
        Admission::Complete,
    )
}
/// Attach a face along two boundaries atomically; the intermediate face fan
/// may be disconnected and is never returned or admitted as a Model.
pub fn attach_patch_sheet_two_edges(
    source: &Model,
    target: &Model,
    first: [[usize; 2]; 2],
    second: [[usize; 2]; 2],
    max_verification_cells: usize,
) -> Result<Model> {
    Ok(attach_two_edges_impl(source, target, first, second, max_verification_cells)?.0)
}
pub(super) fn attach_two_edges_impl(
    source: &Model,
    target: &Model,
    first: [[usize; 2]; 2],
    second: [[usize; 2]; 2],
    max_verification_cells: usize,
) -> Result<(Model, usize)> {
    if first[1][0] != 0 || second[1][0] != 0 {
        return Err(Error::new(
            "BREP_INVALID_THREAD_PATCH",
            "Target uses must belong to loop zero",
        ));
    }
    attach_patch_sheet_edges(
        source,
        target,
        &[(first[0], first[1][1]), (second[0], second[1][1])],
        max_verification_cells,
    )
}
/// Attach a complete single-loop face along 1..254 selected boundaries,
/// checking all seams under one shared budget before admitting the result.
pub fn attach_patch_sheet_edges(
    source: &Model,
    target: &Model,
    pairs: &[([usize; 2], usize)],
    max_verification_cells: usize,
) -> Result<(Model, usize)> {
    attach_sheet_edges(source, target, pairs, max_verification_cells, Admission::Caller)
}

/// `Admission::Deferred` is for the steps before the last one of a network that nobody else sees.
pub(super) fn attach_sheet_edges(
    source: &Model,
    target: &Model,
    pairs: &[([usize; 2], usize)],
    max_verification_cells: usize,
    admission: Admission,
) -> Result<(Model, usize)> {
    if pairs.is_empty() || pairs.len() > 254 || max_verification_cells > 100000 {
        return Err(Error::new(
            "BREP_INVALID_THREAD_PATCH",
            "Attach needs 1..254 distinct boundary pairs and at most 100000 cells",
        ));
    }
    let mut source_uses = std::collections::BTreeSet::new();
    let mut target_uses = std::collections::BTreeSet::new();
    for &(s, t) in pairs {
        if !source_uses.insert(s) || !target_uses.insert(t) {
            return Err(Error::new(
                "BREP_INVALID_THREAD_PATCH",
                "Repeated boundary correspondence",
            ));
        }
    }
    let (first_source, first_target) = pairs[0];
    let (mut result, proof) = attach_impl(
        source,
        target,
        first_source[0],
        first_source[1],
        first_target,
        max_verification_cells,
        admission,
    )?;
    let target_loop = source.loops.len();
    let mut used = proof.verification_cells;
    for &(s, t) in &pairs[1..] {
        let (next, proof) = sew_boundaries_impl(
            &result,
            s,
            [target_loop, t],
            max_verification_cells - used,
            admission,
        )?;
        used += proof.verification_cells;
        result = next;
    }
    let trim_transferred = pairs
        .iter()
        .any(|(_, coedge)| target.loops[0].coedges[*coedge].trim().is_some());
    if admission != Admission::Deferred {
        validate_sewn_result(&result, trim_transferred)?;
    }
    Ok((result, used))
}

/// The validated pieces of one attach request: the source face and coedge,
/// and the target coedge, both forward and with opposite exact endpoints.
struct AttachSelection<'a> {
    source_face: &'a Face,
    sc: &'a Coedge,
    tc: &'a Coedge,
}

fn invalid_patch(message: &'static str) -> Error {
    Error::new("BREP_INVALID_THREAD_PATCH", message)
}

fn check_attach_models(source: &Model, target: &Model, admission: Admission) -> Result<()> {
    if admission != Admission::Deferred {
        source.validate()?;
    }
    target.validate()?;
    if target.faces.len() != 1 || target.loops.len() != 1 {
        return Err(invalid_patch("Target must be a single-loop face"));
    }
    for model in [source, target] {
        if model.shells.len() != 1
            || model.shells[0].closed
            || !model.bodies.is_empty()
            || model.faces.iter().any(|f| !f.holes.is_empty())
        {
            return Err(invalid_patch(
                "Join requires open shells without bodies or holes",
            ));
        }
    }
    Ok(())
}

fn select_attach_coedges<'a>(
    source: &'a Model,
    target: &'a Model,
    source_loop: usize,
    source_coedge: usize,
    target_coedge: usize,
) -> Result<AttachSelection<'a>> {
    let source_wire = source
        .loops
        .get(source_loop)
        .ok_or_else(|| invalid_patch("Source loop index out of range"))?;
    let source_face = source
        .faces
        .iter()
        .find(|f| f.outer == source_loop)
        .ok_or_else(|| invalid_patch("Source loop has no face owner"))?;
    let sc = source_wire
        .coedges
        .get(source_coedge)
        .ok_or_else(|| invalid_patch("Source coedge index out of range"))?;
    if source
        .loops
        .iter()
        .flat_map(|l| &l.coedges)
        .filter(|c| c.edge == sc.edge)
        .count()
        != 1
    {
        return Err(invalid_patch("Selected source edge is not a boundary edge"));
    }
    let tc = target.loops[0]
        .coedges
        .get(target_coedge)
        .ok_or_else(|| invalid_patch("Target coedge index out of range"))?;
    if sc.reversed || tc.reversed {
        return Err(invalid_patch("Join expects forward source sheet coedges"));
    }
    let se = &source.edges[sc.edge];
    let te = &target.edges[tc.edge];
    if source.vertices[se.vertices[0]].point != target.vertices[te.vertices[1]].point
        || source.vertices[se.vertices[1]].point != target.vertices[te.vertices[0]].point
    {
        return Err(invalid_patch(
            "Join needs exact opposite boundary endpoints",
        ));
    }
    Ok(AttachSelection {
        source_face,
        sc,
        tc,
    })
}

fn verify_attach_seam(
    source: &Model,
    target: &Model,
    selection: &AttachSelection<'_>,
    tolerance: f64,
    max_verification_cells: usize,
) -> Result<(Option<brep_topology::CoedgeTrim>, SharedPatchEdge)> {
    let AttachSelection {
        source_face,
        sc,
        tc,
    } = *selection;
    prove_seam(
        SeamUse {
            curve: &source.edges[sc.edge].curve,
            coedge: sc,
            surface: &source_face.surface,
        },
        SeamUse {
            curve: &target.edges[tc.edge].curve,
            coedge: tc,
            surface: &target.faces[0].surface,
        },
        tolerance,
        max_verification_cells,
    )
}

/// Map every target vertex into `result`: the seam ends onto the source ends,
/// other exact matches onto their unique source vertex, the rest appended.
fn merge_attach_vertices(
    source: &Model,
    target: &Model,
    result: &mut Model,
    se: &Edge,
    te: &Edge,
) -> Result<Vec<usize>> {
    let mut vertices = vec![usize::MAX; target.vertices.len()];
    vertices[te.vertices[0]] = se.vertices[1];
    vertices[te.vertices[1]] = se.vertices[0];
    for (i, vertex) in target.vertices.iter().enumerate() {
        if vertices[i] != usize::MAX {
            continue;
        }
        let matches: Vec<_> = source
            .vertices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.point == vertex.point)
            .map(|(i, _)| i)
            .collect();
        if matches.len() > 1 {
            return Err(invalid_patch("Ambiguous exact vertex correspondence"));
        }
        if let Some(&existing) = matches.first() {
            vertices[i] = existing;
        } else {
            vertices[i] = result.vertices.len();
            result.vertices.push(vertex.clone());
        }
    }
    Ok(vertices)
}

/// Append every target edge except the seam, which reuses the source edge.
fn merge_attach_edges(
    target: &Model,
    result: &mut Model,
    vertices: &[usize],
    seam: [usize; 2],
) -> Vec<usize> {
    let [source_edge, target_edge] = seam;
    let mut edges = vec![usize::MAX; target.edges.len()];
    edges[target_edge] = source_edge;
    for (i, edge) in target.edges.iter().enumerate() {
        if i == target_edge {
            continue;
        }
        edges[i] = result.edges.len();
        let mut edge = edge.clone();
        edge.vertices = edge.vertices.map(|v| vertices[v]);
        result.edges.push(edge);
    }
    edges
}

/// Append the target loop (seam coedge reversed, carrying the transferred
/// trim) and its face to the single shell of `result`.
fn push_attach_face(
    target: &Model,
    result: &mut Model,
    edges: &[usize],
    seam_edge: usize,
    transferred_trim: Option<brep_topology::CoedgeTrim>,
) -> Result<()> {
    let outer = result.loops.len();
    result.loops.push(Loop {
        coedges: target.loops[0]
            .coedges
            .iter()
            .map(|c| {
                let mut mapped = c.clone();
                mapped.edge = edges[c.edge];
                if c.edge == seam_edge {
                    mapped.reversed = true;
                    if let Some(trim) = transferred_trim {
                        mapped = mapped.with_trim(trim)?;
                    }
                }
                Ok(mapped)
            })
            .collect::<Result<Vec<_>>>()?,
    });
    let face = result.faces.len();
    result.faces.push(Face {
        surface: target.faces[0].surface.clone(),
        outer,
        holes: vec![],
    });
    result.shells[0].faces.push(FaceUse {
        face,
        reversed: false,
    });
    Ok(())
}

pub(super) fn attach_impl(
    source: &Model,
    target: &Model,
    source_loop: usize,
    source_coedge: usize,
    target_coedge: usize,
    max_verification_cells: usize,
    admission: Admission,
) -> Result<(Model, SharedPatchEdge)> {
    check_attach_models(source, target, admission)?;
    let selection =
        select_attach_coedges(source, target, source_loop, source_coedge, target_coedge)?;
    let tolerance = source.tolerance_mm.min(target.tolerance_mm);
    let (transferred_trim, shared) = verify_attach_seam(
        source,
        target,
        &selection,
        tolerance,
        max_verification_cells,
    )?;
    let AttachSelection { sc, tc, .. } = selection;
    let se = &source.edges[sc.edge];
    let te = &target.edges[tc.edge];
    let mut result = source.clone();
    result.tolerance_mm = tolerance;
    let vertices = merge_attach_vertices(source, target, &mut result, se, te)?;
    let edges = merge_attach_edges(target, &mut result, &vertices, [sc.edge, tc.edge]);
    push_attach_face(target, &mut result, &edges, tc.edge, transferred_trim)?;
    if admission != Admission::Deferred {
        result.rebuild_topology_ids();
    }
    if admission == Admission::Complete {
        result.inherit_topology_ids(&[source, target]);
        validate_sewn_result(&result, tc.trim().is_some())?;
    }
    Ok((result, shared))
}

/// Verify one immutable world edge on two original patch surfaces. Both uses
/// are checked anew; cached source agreement is not trusted. This constructs
/// geometric boundary evidence, not global sewing or shell orientation.
pub fn share_patch_edge(
    source: &nurbs_core::thread::MappedEdge,
    source_surface: &nurbs_core::surface::Surface,
    target_pcurve: &nurbs_core::curve::Curve,
    target_surface: &nurbs_core::surface::Surface,
    target_reversed: bool,
    tolerance: f64,
    max_verification_cells: usize,
) -> Result<SharedPatchEdge> {
    share_patch_edge_with_trims(
        source,
        None,
        source_surface,
        TargetUse {
            pcurve: target_pcurve,
            proof: None,
            surface: target_surface,
            reversed: target_reversed,
        },
        tolerance,
        max_verification_cells,
    )
}

/// The receiving coedge use of a shared patch edge: its pcurve, the saved
/// world curve and trim when it is already trimmed, its surface and whether it
/// runs against the source edge.
#[derive(Clone, Copy)]
struct TargetUse<'a> {
    pcurve: &'a nurbs_core::curve::Curve,
    proof: Option<(&'a nurbs_core::curve::Curve, brep_topology::CoedgeTrim)>,
    surface: &'a nurbs_core::surface::Surface,
    reversed: bool,
}
fn share_patch_edge_with_trims(
    source: &nurbs_core::thread::MappedEdge,
    source_trim: Option<brep_topology::CoedgeTrim>,
    source_surface: &nurbs_core::surface::Surface,
    target: TargetUse<'_>,
    tolerance: f64,
    max_verification_cells: usize,
) -> Result<SharedPatchEdge> {
    let TargetUse {
        pcurve: target_pcurve,
        proof: target_proof,
        surface: target_surface,
        reversed: target_reversed,
    } = target;
    use nurbs_core::curve_surface_agreement::Status;
    if !(1e-10..=1e-2).contains(&tolerance) || max_verification_cells > 100000 {
        return Err(Error::new(
            "BREP_INVALID_THREAD_PATCH",
            "Shared boundary needs valid tolerance and at most 100000 cells",
        ));
    }
    if max_verification_cells == 0 {
        return Err(Error::new(
            "BREP_THREAD_PATCH_UNRESOLVED",
            "Shared boundary verification budget exhausted",
        ));
    }
    let first = verify_coedge_use(
        &source.curve,
        &source.pcurve,
        source_surface,
        source_trim,
        false,
        tolerance,
        max_verification_cells,
    )?;
    if first.status != Status::WithinTolerance || first.cells == max_verification_cells {
        return Err(Error::new(
            "BREP_THREAD_PATCH_UNRESOLVED",
            "Source boundary agreement unproved or budget exhausted",
        ));
    }
    // The complete exact transfer proof already links the retained source to the
    // authored target. Prove a partial target in its original parameterization,
    // without approximating a projective map or reversing its ends twice.
    let (target_curve, target_trim, target_reversed) = match target_proof {
        Some((curve, trim)) => (curve, Some(trim), false),
        None => (&source.curve, None, target_reversed),
    };
    let second = verify_coedge_use(
        target_curve,
        target_pcurve,
        target_surface,
        target_trim,
        target_reversed,
        tolerance,
        max_verification_cells - first.cells,
    )?;
    if second.status != Status::WithinTolerance {
        return Err(Error::new(
            "BREP_THREAD_PATCH_UNRESOLVED",
            "Target boundary agreement unproved",
        ));
    }
    let cells = first.cells + second.cells;
    Ok(SharedPatchEdge {
        curve: source.curve.clone(),
        source_pcurve: source.pcurve.clone(),
        target_pcurve: target_pcurve.clone(),
        target_reversed,
        agreements: [first, second],
        verification_cells: cells,
    })
}
