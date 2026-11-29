//! Prepare the authored UV loops of a B-rep face for conservative classification.
//! This does not certify surface/edge agreement or validity of the whole solid.
use crate::{Error, Loop, Model, Result, Surface};
use crate::profile::pcurve_trim::active_pcurves;
use nurbs_core::curve::Curve;
use nurbs_core::trim_domain::{Classification, TrimDomain};

mod rectangle_closure;
mod saddle_walls;
pub use saddle_walls::sew_shared_graph_intersection;
pub(crate) use saddle_walls::{boolean_shared_graphs, shared_graph_edge_owners, wall_graph_boundary_contact};
mod periodic_rectangle;
pub(crate) use periodic_rectangle::PeriodicRectangleDomain;
mod closed_carrier;
mod box_containment;
mod affine_trim_hull;
mod periodic_wire;
mod paired_chart_seam;
mod exact_span_separation;
pub use exact_span_separation::{SpanSeparation, exact_pcurve_span_projection_order, exact_pcurve_spans_share_only_join, separate_exact_pcurve_spans};
pub(crate) use affine_trim_hull::affine_support;
pub use box_containment::{BoxDecision,BoxContainment,inspect_box_containment};

fn wire_pcurves(surface: &Surface, wire: &Loop) -> Result<Vec<Curve>> {
    let mut curves = Vec::new();
    for coedge in &wire.coedges {
        curves.extend(active_coedge_pcurves(surface, coedge)?);
    }
    Ok(curves)
}

pub(crate) fn active_coedge_pcurves(surface: &Surface, coedge: &crate::Coedge) -> Result<Vec<Curve>> {
    let active = active_pcurves(coedge)?;
    if let Some(trim) = coedge.trim() {
        periodic_wire::verify_lifts(surface, &active, trim.periodic_lift)?;
    }
    Ok(active)
}

pub(crate) fn project_periodic_pcurves(surface: &Surface, loops: &[Vec<Curve>]) -> Result<Vec<Vec<Curve>>> {
    Ok(periodic_wire::project(surface, loops)?.0)
}

/// Locate isolated plane intersections on the authored active edge intervals
/// of a face. Keep wire, coedge and shared edge identities for later sewing.
#[derive(Debug)]
pub struct FaceRimPlaneCrossing {
    pub wire: usize,
    pub coedge: usize,
    pub edge: usize,
    pub crossing: nurbs_core::intersection::CertifiedPlaneCrossing,
}

pub fn face_rim_plane_crossings(model: &Model, face_id: usize, plane: &Surface,
    tolerance: f64, cells_per_edge: usize) -> Result<Vec<FaceRimPlaneCrossing>> {
    let face = model.faces.get(face_id).ok_or_else(|| Error::new("BREP_INVALID_TOPOLOGY", "Missing section face"))?;
    let mut events = Vec::new();
    for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
        let rim = model.loops.get(wire).ok_or_else(|| Error::new("BREP_INVALID_TOPOLOGY", "Missing section rim"))?;
        for (index, coedge) in rim.coedges.iter().enumerate() {
            let edge = model.edges.get(coedge.edge).ok_or_else(|| Error::new("BREP_INVALID_TOPOLOGY", "Missing section edge"))?;
            let report = nurbs_core::intersection::intersect_curve_plane_certified_report(
                &edge.curve, plane, tolerance, cells_per_edge)?;
            if !report.complete || report.overlap.is_some() {
                return Err(Error::new("BREP_PROFILE_CERTIFICATE_UNPROVEN", "Section rim has unresolved or coincident intervals"));
            }
            for crossing in report.crossings {
                if let Some(trim) = coedge.trim() {
                    let [a,b] = trim.curve_parameter;
                    let [lo,hi] = crossing.curve_parameter;
                    if hi < a.min(b) || lo > a.max(b) { continue; }
                    if lo < a.min(b) || hi > a.max(b) {
                        return Err(Error::new("BREP_PROFILE_CERTIFICATE_UNPROVEN", "Section root straddles the active rim endpoint"));
                    }
                }
                events.push(FaceRimPlaneCrossing { wire, coedge: index, edge: coedge.edge, crossing });
            }
        }
    }
    Ok(events)
}

/// Arrange face-pair intersection arcs with the authored active face rims.
pub fn rational_ss_face_cycles(
    model: &Model, face_id: usize, ideal: &nurbs_core::ss_intersection::QualifiedOriginalSsIdeal,
    support: usize, graph: &nurbs_core::ss_intersection::RationalSsArcGraph,
    projection: Option<[usize; 2]>, tolerance: f64,
) -> Result<crate::profile_certificate::OwnedOriginalCarrierCycles> {
    rational_ss_face_cycles_with_sections(model, face_id, ideal, support, graph, projection, &[], tolerance)
}

/// Project a ruled support's exact height section into the coordinate plane's
/// world chart. The support intervals are natural-domain intervals; callers
/// cutting a trimmed side must intersect them with its active face domain.
pub fn projected_ruled_section(
    plane: &Surface, side: &Surface, axes: [usize; 2], max_cells: usize,
) -> Result<Option<Vec<Curve>>> {
    projected_ruled_section_in_domain(plane, side, axes, max_cells, None)
}

pub(crate) fn projected_ruled_section_in_domain(
    plane: &Surface, side: &Surface, axes: [usize; 2], max_cells: usize,
    domain: Option<[[f64; 2]; 2]>,
) -> Result<Option<Vec<Curve>>> {
    use num_rational::BigRational;
    use num_traits::ToPrimitive;
    plane.validate()?;
    if axes.iter().any(|&k| k >= 3) || axes[0] == axes[1] {
        return Err(Error::new("BREP_INVALID_INPUT", "Invalid plane projection axes"));
    }
    let normal = 3 - axes[0] - axes[1];
    let origin = &plane.control_points[0][0];
    if origin.len() != 3 || plane.control_points.iter().flatten()
        .any(|p| p.len() != 3 || p[normal] != origin[normal]) {
        return Ok(None);
    }
    let Some(segments) = nurbs_core::ss_intersection::ruled_height_world_segments_in_domain(
        side, normal, origin[normal], max_cells, domain,
    )? else { return Ok(None); };
    let mut curves = Vec::new();
    for [start, end] in segments {
        if start == end { continue; }
        let mut controls = Vec::with_capacity(2);
        for point in [start, end] {
            let mut uv = Vec::with_capacity(2);
            for k in axes {
                let Some(x) = point[k].to_f64().filter(|x|
                    BigRational::from_float(*x).as_ref() == Some(&point[k])) else {
                    return Ok(None);
                };
                uv.push(x);
            }
            controls.push(uv);
        }
        curves.push(Curve {
            degree: 1, knots: vec![0., 0., 1., 1.], weights: vec![1.; 2],
            control_points: controls, periodic: false,
        });
    }
    Ok(Some(curves))
}

/// Assemble the face arrangement including adjacent-face sections expressed in
/// the same chart as the graph and active rim curves.
pub fn rational_ss_face_cycles_with_sections(
    model: &Model, face_id: usize, ideal: &nurbs_core::ss_intersection::QualifiedOriginalSsIdeal,
    support: usize, graph: &nurbs_core::ss_intersection::RationalSsArcGraph,
    projection: Option<[usize; 2]>, sections: &[Curve], tolerance: f64,
) -> Result<crate::profile_certificate::OwnedOriginalCarrierCycles> {
    let face = model.faces.get(face_id).ok_or_else(|| Error::new("BREP_INVALID_TOPOLOGY", "Missing SS face"))?;
    if [ideal.source().first(), ideal.source().second()].get(support).copied() != Some(&face.surface) {
        return Err(Error::new("BREP_INVALID_TOPOLOGY", "SS graph belongs to a different face support"));
    }
    let mut curves = match projection {
        Some(axes) => graph.projected_pcurves(ideal, support, axes)?,
        None => graph.native_pcurves(ideal, support)?,
    };
    let (loops, periodic) = face_pcurves(model, face, false)?;
    if periodic {
        return Err(Error::new("BREP_INVALID_TOPOLOGY", "Periodic rim arrangement requires common lifted SS charts"));
    }
    for rim in loops.into_iter().flatten() {
        curves.push(match projection {
            Some(axes) => ideal.project_native_rim(support, axes, &rim)?,
            None => rim,
        });
    }
    curves.extend_from_slice(sections);
    arrangement_cycles(&curves, tolerance)
}

/// Discover candidate curved pairs without face-index hints. Every proposed
/// group is subsequently checked against all remaining opposing faces.
pub fn discover_shared_singular_faces(target:&Model,opposing:&Model)->Result<(usize,Vec<usize>)> {
    use nurbs_core::ss_intersection as ss;
    let eligible=|s:&Surface|s.control_points.iter().flatten().any(|p|p[2]!=s.control_points[0][0][2])
        && nurbs_core::surface_injectivity::affine_graph_frame(s,[0,1]).is_ok();
    let mut groups=Vec::new();
    let mut attempts=0;
    for (i,face) in target.faces.iter().enumerate().filter(|(_,f)|eligible(&f.surface)) {
        let mut ids=Vec::new();
        for (j,other) in opposing.faces.iter().enumerate().filter(|(_,f)|eligible(&f.surface)) {
            let bounds=|s:&Surface,k:usize|s.control_points.iter().flatten().fold(
                [f64::INFINITY,f64::NEG_INFINITY],|[lo,hi],p|[lo.min(p[k]),hi.max(p[k])]);
            if (0..3).any(|k|{let a=bounds(&face.surface,k);let b=bounds(&other.surface,k);a[1]<b[0] || b[1]<a[0]}){continue;}
            attempts+=1;
            if attempts>64{return Err(Error::new("BREP_FACE_CUT_UNPROVEN","Shared face discovery exceeded pair budget"));}
            let source=ss::FiberSources::new(&other.surface,&face.surface)?;
            if let Ok(parts)=ss::discover_stratified_ss_coverage(&source,Default::default(),64)
                && matches!(parts.as_slice(),[ss::SsCoveragePart::CurvedDiameterSection{..}]) {
                ids.push(j);
            }
        }
        if ids.len()>=2 {groups.push((i,ids));}
    }
    if groups.len()!=1 {return Err(Error::new("BREP_FACE_CUT_UNPROVEN","Expected one shared singular face group"));}
    Ok(groups.pop().unwrap())
}

/// Arrange all submitted singular sections together with the active rim of
/// their common graph face. This result describes the supplied face pairs;
/// excluding other opposing faces remains a separate solid-level check.
pub fn shared_singular_face_cycles(
    target: &Model, face_id: usize, opposing: &Model, face_ids: &[usize], tolerance: f64,
) -> Result<crate::profile_certificate::OwnedOriginalCarrierCycles> {
    use nurbs_core::ss_intersection as ss;
    let invalid = |text| Error::new("BREP_FACE_CUT_UNPROVEN",text);
    if face_ids.is_empty() || face_ids.len()>64 ||
        face_ids.iter().collect::<std::collections::BTreeSet<_>>().len()!=face_ids.len() {
        return Err(invalid("Expected distinct opposing face indices"));
    }
    let target_face=target.faces.get(face_id).ok_or_else(||invalid("Missing shared graph face"))?;
    let mut sections=Vec::new();
    let mut extra=Vec::new();
    for &id in face_ids {
        let other=opposing.faces.get(id).ok_or_else(||invalid("Missing opposing graph face"))?;
        let source=ss::FiberSources::new(&other.surface,&target_face.surface)?;
        let coverage=ss::discover_stratified_ss_coverage(&source,Default::default(),64)?;
        let [ss::SsCoveragePart::CurvedDiameterSection{ideal,graph,..}]=coverage.as_slice() else {
            return Err(invalid("Shared graph face needs full projected section coverage"));
        };
        if !other.holes.is_empty() || FaceDomain::new(opposing,id,tolerance)?.literal_rectangle() != Some(crate::boolean_robustness::surface_uv_domains(&other.surface)) {
            return Err(invalid("Opposing graph section needs a full original face"));
        }
        // Close the open graph ports at their actual footprint. The full
        // projected rim refines the arrangement; its fragments need separate
        // material classification before any of them can become BRep edges.
        let (wires,_)=face_pcurves(opposing,other,false)?;
        for rim in wires.into_iter().flatten() {
            extra.push(ideal.project_native_rim(0,[0,1],&rim)?);
        }
        sections.push((ideal.clone(),graph.clone()));
    }
    // Every remaining face must miss the target or project entirely into
    // an already submitted footprint boundary. Thus it cannot introduce a
    // material transition inside any open sector of this arrangement.
    let rectangles:Vec<_>=face_ids.iter().map(|&id|{
        let s=&opposing.faces[id].surface;
        [0,1].map(|axis|s.control_points.iter().flatten().fold(
            [f64::INFINITY,f64::NEG_INFINITY],|[lo,hi],p|[lo.min(p[axis]),hi.max(p[axis])]))
    }).collect();
    for (id,other) in opposing.faces.iter().enumerate().filter(|(id,_)|!face_ids.contains(id)) {
        let points=||other.surface.control_points.iter().flatten();
        if rectangles.iter().any(|r|(0..2).any(|k|r[k].iter().any(|&z|
            points().all(|p|p[k]==z && (r[1-k][0]..=r[1-k][1]).contains(&p[1-k]))))) {continue;}
        let range=|s:&Surface,k:usize| s.control_points.iter().flatten().fold(
            [f64::INFINITY,f64::NEG_INFINITY],|[lo,hi],p|[lo.min(p[k]),hi.max(p[k])]);
        if (0..3).any(|k| {
            let a=range(&other.surface,k);
            let b=range(&target_face.surface,k);
            a[1]<b[0] || b[1]<a[0]
        }) {continue;}
        let pair=ss::FiberSources::new(&other.surface,&target_face.surface)?;
        let [a,b]=[&other.surface,&target_face.surface].map(crate::boolean_robustness::surface_uv_domains);
        if !ss::exclude_shared_frame_graph_contact(&pair,[a[0],a[1],b[0],b[1]])? {
            return Err(Error::new("BREP_FACE_CUT_UNPROVEN",format!("Additional opposing face {id} can cut a shared sector")));
        }
    }
    let (first,rest)=sections.split_first().unwrap();
    for (ideal,graph) in rest {extra.extend(graph.projected_pcurves(ideal,1,[0,1])?);}
    rational_ss_face_cycles_with_sections(target,face_id,&first.0,1,&first.1,Some([0,1]),&extra,tolerance)
}

/// Trim an opposing face on its own original UV chart. All target faces
/// other than the shared carrier must be separated from this face.
pub fn opposing_singular_sheet(
    opposing: &crate::closed_solid::QualifiedClosedSolid, id: usize,
    target: &crate::closed_solid::QualifiedClosedSolid, target_id: usize,
    tolerance_uv: f64,
) -> Result<Model> {
    use crate::closed_solid::{BooleanFaceDisposition, BooleanMaterialOp, BooleanSourceSide};
    opposing_section_sheet(opposing,id,target,target_id,tolerance_uv,
        BooleanMaterialOp::Intersection, BooleanSourceSide::Second, BooleanFaceDisposition::Keep)
}

fn opposing_section_sheet(
    opposing: &crate::closed_solid::QualifiedClosedSolid, id: usize,
    target: &crate::closed_solid::QualifiedClosedSolid, target_id: usize,
    tolerance_uv: f64, op: crate::closed_solid::BooleanMaterialOp,
    side: crate::closed_solid::BooleanSourceSide, wanted: crate::closed_solid::BooleanFaceDisposition,
) -> Result<Model> {
    use crate::closed_solid::BooleanFaceDisposition;
    use nurbs_core::ss_intersection as ss;
    let source = opposing.model();
    let surface = &source.faces.get(id).ok_or_else(|| Error::new("BREP_INVALID_TOPOLOGY","Missing opposing face"))?.surface;
    let target_model = target.model();
    let carrier = &target_model.faces.get(target_id).ok_or_else(|| Error::new("BREP_INVALID_TOPOLOGY","Missing shared carrier"))?.surface;
    let range = |s:&Surface,k:usize| s.control_points.iter().flatten().fold(
        [f64::INFINITY,f64::NEG_INFINITY],|[lo,hi],p|[lo.min(p[k]),hi.max(p[k])]);
    for (other_id,face) in target_model.faces.iter().enumerate().filter(|(i,_)|*i!=target_id) {
        if !(0..3).any(|k|{ let a=range(surface,k); let b=range(&face.surface,k); a[1]<b[0] || b[1]<a[0] }) {
            return Err(Error::new("BREP_FACE_CUT_UNPROVEN",format!("Opposing trim needs target face {other_id}")));
        }
    }
    if FaceDomain::new(target_model,target_id,tolerance_uv)?.literal_rectangle()!=Some(crate::boolean_robustness::surface_uv_domains(carrier)) {
        return Err(Error::new("BREP_FACE_CUT_UNPROVEN","Opposing trim needs the full shared carrier"));
    }
    let pair=ss::FiberSources::new(surface,carrier)?;
    let coverage=ss::discover_stratified_ss_coverage(&pair,Default::default(),64)?;
    let [ss::SsCoveragePart::CurvedDiameterSection{ideal,graph,..}]=coverage.as_slice() else {
        return Err(Error::new("BREP_FACE_CUT_UNPROVEN","Opposing face lacks a complete rational section"));
    };
    let cycles=rational_ss_face_cycles(source,id,ideal,0,graph,None,tolerance_uv)?;
    let disposition=target.face_sector_dispositions(opposing,id,&cycles,op,
        side,&[[0.,0.,1.],[1.,0.317,0.173],[0.239,1.,0.419]],Default::default())?;
    let keep: Vec<_>=disposition.iter().map(|d|*d==wanted).collect();
    if !keep.contains(&true) { return Model::empty(source.tolerance_mm); }
    let mut sheet=crate::planar_cap::build_selected_surface_sheet(&cycles,&keep,surface,source.tolerance_mm,1_000_000)?;
    let mut owners=source.shells.iter().flat_map(|s|&s.faces).filter(|f|f.face==id);
    let orientation=owners.next().filter(|_|owners.next().is_none()).ok_or_else(|| Error::new("BREP_INVALID_TOPOLOGY","Opposing face needs one shell use"))?.reversed;
    for usage in sheet.shells.iter_mut().flat_map(|s|&mut s.faces){usage.reversed=orientation ^ (wanted == BooleanFaceDisposition::Reverse);}
    sheet.validate_active_edge_geometry()?;
    Ok(sheet)
}

/// Materialize selected projected sectors on their original tensor carrier.
pub fn projected_graph_sector_sheet(
    model:&Model,face_id:usize,cycles:&crate::profile_certificate::OwnedOriginalCarrierCycles,
    selected:&[bool],max_work:u64,
) -> Result<Model> {
    let face=model.faces.get(face_id).ok_or_else(||Error::new("BREP_INVALID_TOPOLOGY","Missing graph face"))?;
    let (s, chart_reversed) = projected_graph_carrier(&face.surface)?;
    let mut uses=model.shells.iter().flat_map(|s|&s.faces).filter(|u|u.face==face_id);
    let reversed=uses.next().filter(|_|uses.next().is_none()).ok_or_else(||
        Error::new("BREP_INVALID_TOPOLOGY","Graph face needs one oriented shell use"))?.reversed ^ chart_reversed;
    let mut sheet=crate::planar_cap::build_selected_surface_sheet(cycles,selected,&s,model.tolerance_mm,max_work)?;
    for usage in sheet.shells.iter_mut().flat_map(|s|&mut s.faces) { usage.reversed=reversed; }
    sheet.validate_active_edge_geometry()?;
    Ok(sheet)
}

fn projected_graph_carrier(surface: &Surface) -> Result<(Surface, bool)> {
    let mut s = surface.clone();
    nurbs_core::surface_injectivity::affine_graph_frame(&s,[0,1])?;
    let mut reversed = false;
    let end=&s.control_points[s.degree_u][s.degree_v];
    let ranges=[0,1].map(|k|[s.control_points[0][0][k], end[k]]);
    for (k,mut range) in ranges.into_iter().enumerate() {
        let (knots,d)=if k==0 {(&mut s.knots_u,s.degree_u)} else {(&mut s.knots_v,s.degree_v)};
        if knots.len()!=2*(d+1) || !knots[..=d].iter().all(|v|*v==knots[d])
            || !knots[d+1..].iter().all(|v|*v==knots[d+1]) {
            return Err(Error::new("BREP_FACE_CUT_UNPROVEN","Projected sheet needs a clamped single span"));
        }
        if range[1]<range[0] {
            range.reverse(); reversed=!reversed;
            if k==0 {s.control_points.reverse();s.weights.reverse();} else {
                for row in &mut s.control_points { row.reverse(); }
                for row in &mut s.weights { row.reverse(); }
            }
        }
        knots[..=d].fill(range[0]); knots[d+1..].fill(range[1]);
    }
    Ok((s, reversed))
}

pub(crate) fn arrangement_cycles(curves: &[Curve], tolerance: f64)
    -> Result<crate::profile_certificate::OwnedOriginalCarrierCycles> {
    use crate::profile_certificate as profile;
    use std::sync::Arc;
    let atlas = profile::assemble_original_contact_atlas(curves, tolerance, Default::default())?;
    let carriers = profile::own_original_carriers(Arc::new(atlas))?;
    let incidence = profile::own_original_carrier_graph(Arc::new(carriers))?;
    profile::own_original_carrier_cycles(Arc::new(incidence), Default::default())
}

/// Section and active face rims in a common exactly scaled parameter chart.
pub struct RuledFaceArrangement<'a> {
    source: &'a Model,
    face: usize,
    pub surface: Surface,
    pub scale: [num_rational::BigRational; 2],
    pub cycles: crate::profile_certificate::OwnedOriginalCarrierCycles,
}

impl RuledFaceArrangement<'_> {
    /// Author the retained and reversed regions separately so an XOR wall
    /// keeps both material normals even when its regions share a cut edge.
    pub fn boolean_sheets(
        &self, other: &crate::closed_solid::QualifiedClosedSolid,
        operation: crate::closed_solid::BooleanMaterialOp, side: crate::closed_solid::BooleanSourceSide,
        directions: &[[f64; 3]], limits: crate::closed_solid::BooleanFaceSeedLimits,
        tolerance_uv: f64, tolerance_mm: f64,
    ) -> Result<Vec<Model>> {
        use crate::closed_solid::BooleanFaceDisposition::{Keep, Reverse};
        let mut owners = self.source.shells.iter().flat_map(|shell| &shell.faces)
            .filter(|usage| usage.face == self.face);
        let owner = owners.next().filter(|_| owners.next().is_none())
            .ok_or_else(|| Error::new("BREP_MATERIAL_SEED_UNPROVED", "Ruled wall needs one material orientation"))?;
        let decisions = self.sector_dispositions(other, operation, side, directions, limits, tolerance_uv)?;
        let mut patches = Vec::new();
        for disposition in [Keep, Reverse] {
            if !decisions.contains(&disposition) { continue; }
            let selected: Vec<_> = decisions.iter().map(|d| *d == disposition).collect();
            let mut patch = crate::planar_cap::build_selected_surface_sheet(
                &self.cycles, &selected, &self.surface, tolerance_mm, 1_000_000)?;
            for usage in patch.0.shells.iter_mut().flat_map(|shell| &mut shell.faces) {
                usage.reversed = owner.reversed ^ (disposition == Reverse);
            }
            patches.push(patch);
        }
        Ok(patches)
    }

    /// Decide which sectors of this section contribute material, in the
    /// orientation of the source face. The caller must account for all cuts.
    pub fn sector_dispositions(
        &self, other: &crate::closed_solid::QualifiedClosedSolid,
        operation: crate::closed_solid::BooleanMaterialOp, side: crate::closed_solid::BooleanSourceSide,
        directions: &[[f64; 3]], limits: crate::closed_solid::BooleanFaceSeedLimits, tolerance_uv: f64,
    ) -> Result<Vec<crate::closed_solid::BooleanFaceDisposition>> {
        self.cycles.left_sector_points(Default::default())?.into_iter().map(|point| {
            let native = std::array::from_fn(|k| &point[k] / &self.scale[k]);
            let inside = other.classify_face_witness(self.source, self.face, &native, directions, limits, tolerance_uv)?;
            Ok(inside.map_or(crate::closed_solid::BooleanFaceDisposition::Discard,
                |inside| operation.face_disposition(side, inside)))
        }).collect()
    }
}

pub fn ruled_face_arrangement(
    model: &Model, face_id: usize, axis: usize, height: f64, max_cells: usize, tolerance: f64,
) -> Result<Option<RuledFaceArrangement<'_>>> {
    if axis >= 3 { return Err(Error::new("BREP_INVALID_INPUT", "Invalid section axis")); }
    let mut normal = [0.; 3];
    normal[axis] = 1.;
    ruled_face_plane_arrangement(model, face_id, &[(normal, height)], max_cells, tolerance)
}

/// Partition a bounded face by all supplied plane traces in one native chart.
pub fn ruled_face_plane_arrangement<'a>(
    model: &'a Model, face_id: usize, planes: &[([f64; 3], f64)], cells_per_plane: usize, tolerance: f64,
) -> Result<Option<RuledFaceArrangement<'a>>> {
    if planes.is_empty() || planes.len() > 16 {
        return Err(Error::new("BREP_INVALID_INPUT", "Expected one to sixteen section planes"));
    }
    use crate::profile::pcurve_trim::{gcd, representable, represented_weights};
    use num_bigint::BigInt;
    use num_rational::BigRational as Q;
    use num_traits::One;
    let face = model.faces.get(face_id).ok_or_else(|| Error::new("BREP_INVALID_TOPOLOGY", "Missing ruled face"))?;
    let mut arcs = Vec::new();
    for &(normal, offset) in planes {
        let Some(section) = nurbs_core::ss_intersection::ruled_plane_native_arcs(
            &face.surface, normal, offset, cells_per_plane,
        )? else { return Ok(None); };
        arcs.extend(section);
    }
    let (loops, periodic) = face_pcurves(model, face, false)?;
    if periodic { return Err(Error::new("BREP_INVALID_TOPOLOGY", "Ruled arrangement needs a lifted periodic chart")); }
    let mut curves: Vec<_> = loops.into_iter().flatten().collect();
    let mut surface = face.surface.clone();
    let mut scale = [Q::one(), Q::one()];
    for (k, knots) in [&mut surface.knots_u, &mut surface.knots_v].into_iter().enumerate() {
        let mut common = BigInt::one();
        for pole in arcs.iter().filter(|arc| arc.len() > 1).flatten() {
            let coord = &pole[k] / &pole[2];
            let den = coord.denom();
            let odd = den >> den.trailing_zeros().unwrap();
            common = &common / gcd(common.clone(), odd.clone()) * odd;
            if common.bits() > 1024 {
                return Err(Error::new("BREP_UNSUPPORTED_OPERATION", "Section chart scale exceeds representation"));
            }
        }
        scale[k] = Q::from_integer(common);
        for value in knots.iter_mut().chain(curves.iter_mut().flat_map(|c|
            c.control_points.iter_mut().map(|point| &mut point[k]))) {
            *value = representable(&(Q::from_float(*value).unwrap() * &scale[k]))?;
        }
    }
    for arc in arcs.into_iter().filter(|arc| arc.len() > 1) {
        let n = arc.len();
        let weights = represented_weights(&arc)?;
        let controls = arc.iter().map(|p| Ok(vec![
            representable(&(&p[0] * &scale[0] / &p[2]))?,
            representable(&(&p[1] * &scale[1] / &p[2]))?,
        ])).collect::<Result<_>>()?;
        curves.push(Curve { degree: n-1, weights, control_points: controls,
            knots: [vec![0.;n], vec![1.;n]].concat(), periodic: false });
    }
    surface.validate()?;
    Ok(Some(RuledFaceArrangement { source: model, face: face_id, surface, scale, cycles: arrangement_cycles(&curves, tolerance)? }))
}

fn face_pcurves(
    model: &Model,
    face: &crate::Face,
    complete_contours: bool,
) -> Result<(Vec<Vec<Curve>>, bool)> {
    let mut loops = Vec::new();
    let mut explicit = false;
    for index in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
        let wire = model.loops.get(index).ok_or_else(|| {
            Error::new("BREP_INVALID_TOPOLOGY", "Face references a missing UV loop")
        })?;
        explicit |= wire.coedges.iter().any(|c| c.trim().is_some());
        loops.push(if complete_contours {
            wire.coedges.iter().map(|coedge| coedge.pcurve.clone()).collect()
        } else {
            wire_pcurves(&face.surface, wire)?
        });
    }
    let axes = [face.surface.periodic_u, face.surface.periodic_v];
    let periodic = axes.contains(&true) && (explicit || {
        // A complete authored coedge can also carry a hole across the seam.
        let domain = crate::boolean_robustness::surface_uv_domains(&face.surface);
        loops[1..].iter().flatten().flat_map(|curve| &curve.control_points).any(|p| {
            axes.iter().enumerate().any(|(axis, &wraps)| {
                wraps && (p[axis] < domain[axis][0] || p[axis] > domain[axis][1])
            })
        })
    });
    if periodic {
        paired_chart_seam::open(model, face, &mut loops)?;
    }
    Ok((loops, periodic))
}

pub struct FaceDomain {
    pub(crate) region: TrimDomain,
    natural: [[f64; 2]; 2],
    linear_boundaries: Vec<[[f64; 2]; 2]>,
    rectangle_closure: Option<[[f64; 2]; 2]>,
}
impl FaceDomain {
    pub(crate) fn contains_natural_rectangle(&self, r: [[f64; 2]; 2]) -> bool {
        (0..2).all(|k| {
            r[k][0].is_finite()
                && r[k][1].is_finite()
                && self.natural[k][0] <= r[k][0]
                && r[k][0] <= r[k][1]
                && r[k][1] <= self.natural[k][1]
        })
    }
    pub(crate) fn literal_rectangle(&self) -> Option<[[f64; 2]; 2]> {
        self.rectangle_closure
            .filter(|r| self.contains_closed_rectangle(*r))
    }
    pub fn new(model: &Model, face_index: usize, tolerance_uv: f64) -> Result<Self> {
        let face = model.faces.get(face_index).ok_or_else(|| {
            Error::new(
                "BREP_INVALID_INPUT",
                "Choose an existing face for UV classification",
            )
        })?;
        face.surface.validate()?;
        let (loops, periodic) = face_pcurves(model, face, false)?;
        let (loops, clipped) = if periodic {
            periodic_wire::project(&face.surface, &loops)?
        } else {
            (loops, periodic_wire::Projection::Translated)
        };
        let mut domain = Self::from_pcurves(&face.surface, &loops, tolerance_uv)?;
        if clipped != periodic_wire::Projection::Translated {
            // Chart cuts are classification boundaries. They do not authorize
            // contacts as authored BRep edges.
            let natural = domain.natural;
            domain.linear_boundaries.retain(|segment| {
                ![face.surface.periodic_u, face.surface.periodic_v].into_iter().enumerate().any(|(axis, periodic)| {
                    periodic && natural[axis].iter().any(|&x| segment.iter().all(|p| p[axis] == x))
                })
            });
        }
        Ok(domain)
    }

    pub(crate) fn nonperiodic_outer(model: &Model, face: usize, tolerance_uv: f64) -> Result<Self> {
        let face = &model.faces[face];
        if face.surface.periodic_u || face.surface.periodic_v {
            return Err(Error::new("BREP_INVALID_INPUT", "Outer domain requires a nonperiodic chart"));
        }
        let outer = wire_pcurves(&face.surface, &model.loops[face.outer])?;
        Self::from_pcurves(&face.surface, &[outer], tolerance_uv)
    }

    pub(crate) fn from_pcurves(
        s: &crate::Surface,
        loops: &[Vec<nurbs_core::curve::Curve>],
        tolerance_uv: f64,
    ) -> Result<Self> {
        let region = TrimDomain::new(loops, tolerance_uv)?;
        let natural = [
            [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]],
            [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]],
        ];
        let linear_boundaries = loops
            .iter()
            .flatten()
            .filter(|c| c.degree == 1 && c.control_points.iter().all(|p| p.len() == 2))
            .flat_map(|c| {
                c.control_points
                    .windows(2)
                    .map(|p| [[p[0][0], p[0][1]], [p[1][0], p[1][1]]])
            })
            .collect();
        let rectangle_closure = if loops.len() == 1 {
            rectangle_closure::inspect(&loops[0])
        } else {
            None
        };
        Ok(Self {
            rectangle_closure,
            linear_boundaries,
            region,
            natural,
        })
    }
    /// Exact closed-set membership for an authored, possibly subdivided rectangular
    /// outer loop without holes. This does not enlarge a general trim band.
    pub fn contains_closed_rectangle(&self, rectangle: [[f64; 2]; 2]) -> bool {
        self.rectangle_closure.is_some_and(|bounds| {
            (0..2).all(|k| {
                rectangle[k][0].is_finite()
                    && rectangle[k][1].is_finite()
                    && rectangle[k][0] <= rectangle[k][1]
                    && rectangle[k][0] >= bounds[k][0]
                    && rectangle[k][1] <= bounds[k][1]
                    && rectangle[k][0] >= self.natural[k][0]
                    && rectangle[k][1] <= self.natural[k][1]
            })
        })
    }
    /// Membership in the closed authored face boundary, for a degenerate UV
    /// rectangle lying wholly on one axis-aligned degree-one pcurve segment.
    /// Unlike a Boundary-band classification this establishes every point of
    /// the query belongs to the face closure; no tolerance enlargement is used.
    pub fn on_linear_boundary(&self, rectangle: [[f64; 2]; 2]) -> bool {
        if !(0..2).all(|k| {
            rectangle[k][0].is_finite()
                && rectangle[k][1].is_finite()
                && rectangle[k][0] <= rectangle[k][1]
                && rectangle[k][0] >= self.natural[k][0]
                && rectangle[k][1] <= self.natural[k][1]
        }) {
            return false;
        }
        self.linear_boundaries.iter().any(|segment| {
            (0..2).any(|axis| {
                let free = 1 - axis;
                rectangle[axis][0] == rectangle[axis][1]
                    && segment[0][axis] == rectangle[axis][0]
                    && segment[1][axis] == rectangle[axis][0]
                    && rectangle[free][0] >= segment[0][free].min(segment[1][free])
                    && rectangle[free][1] <= segment[0][free].max(segment[1][free])
            })
        })
    }
    pub fn classify(&self, rectangle: [[f64; 2]; 2], max_cells: usize) -> Result<Classification> {
        if !(0..2)
            .all(|k| rectangle[k][0] >= self.natural[k][0] && rectangle[k][1] <= self.natural[k][1])
        {
            return Err(Error::new(
                "BREP_INVALID_INPUT",
                "UV rectangle must lie in the face surface domain",
            ));
        }
        self.region.classify(rectangle, max_cells)
    }
}

/// Tolerances and shared cell budgets of one face or face-set distance query.
#[derive(Clone, Copy, Debug)]
pub struct DistanceLimits {
    pub tolerance_mm: f64,
    pub tolerance_uv: f64,
    pub max_cells: usize,
    pub max_domain_cells: usize,
}
/// Distance between two selected trimmed faces, not between filled body volumes.
pub fn distance_between_faces(
    a: &Model,
    face_a: usize,
    b: &Model,
    face_b: usize,
    limits: DistanceLimits,
) -> Result<nurbs_core::trimmed_surface_distance::TrimmedDistance> {
    let DistanceLimits {
        tolerance_mm,
        tolerance_uv,
        max_cells,
        max_domain_cells,
    } = limits;
    a.validate()?;
    b.validate()?;
    let da = FaceDomain::new(a, face_a, tolerance_uv)?;
    let db = FaceDomain::new(b, face_b, tolerance_uv)?;
    nurbs_core::trimmed_surface_distance::distance(
        &a.faces[face_a].surface,
        &da.region,
        &b.faces[face_b].surface,
        &db.region,
        tolerance_mm,
        max_cells,
        max_domain_cells,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use nurbs_core::{curve::Curve, trim_domain::Location};
    #[test]
    fn restricted_periodic_wire_uses_exact_seam_lifts() {
        let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let profile = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
        model.faces[1].surface = Surface {
            degree_u: 1, degree_v: 1,
            knots_u: vec![-1.5, -1., -0.5, 0., 0.5, 1., 1.5],
            knots_v: vec![0., 0., 1., 1.],
            control_points: profile.iter().map(|p| {
                vec![vec![p[0], p[1], 0.], vec![p[0], p[1], 1.]]
            }).collect(),
            weights: vec![vec![1.; 2]; 5],
            periodic_u: true, periodic_v: false,
        };
        let outer = model.faces[1].outer;
        let coedges = &mut model.loops[outer].coedges;
        for coedge in coedges.iter_mut() {
            for p in &mut coedge.pcurve.control_points {
                p[1] = 0.25 + 0.5 * p[1];
            }
        }
        let seam = &mut coedges[1];
        let curve = crate::line(vec![1., 0.], vec![1., 1.]).insert(0.5, 1).unwrap();
        let trim = brep_topology::CoedgeTrim {
            curve_parameter: [0., 1.],
            pcurve_parameter: [0.25, 0.75],
            periodic_lift: [[1, 0]; 2],
        };
        *seam = crate::Coedge::new(seam.edge, seam.reversed, curve).with_trim(trim).unwrap();
        let hole = model.loops.len();
        let corners = [[0.625, 0.375], [0.625, 0.625], [0.875, 0.625], [0.875, 0.375]];
        model.loops.push(Loop {
            coedges: (0..4).map(|i| crate::Coedge::new(
                i, false, crate::line(corners[i].to_vec(), corners[(i + 1) % 4].to_vec()),
            )).collect(),
        });
        model.faces[1].holes.push(hole);
        for period in [-1, 0, 1] {
            let mut shifted = model.clone();
            for wire in [outer, hole] {
                for coedge in &mut shifted.loops[wire].coedges {
                    for p in &mut coedge.pcurve.control_points {
                        p[0] += 2. * f64::from(period);
                    }
                }
            }
            let seam = &mut shifted.loops[outer].coedges[1];
            *seam = seam.clone().with_trim(brep_topology::CoedgeTrim {
                periodic_lift: [[period + 1, 0]; 2], ..trim
            }).unwrap();
            let domain = FaceDomain::new(&shifted, 1, 1e-8).unwrap();
            assert_eq!(domain.classify([[0.5; 2], [0.5; 2]], 1_000).unwrap().location, Location::Inside);
            assert_eq!(domain.classify([[0.5; 2], [0.125; 2]], 1_000).unwrap().location, Location::Outside);
            assert_eq!(domain.classify([[0.75; 2], [0.5; 2]], 1_000).unwrap().location, Location::Outside);
            assert!(domain.on_linear_boundary([[1.; 2], [0.25, 0.5]]));
        }
        let mut straddling = model.clone();
        for wire in [outer, hole] {
            for coedge in &mut straddling.loops[wire].coedges {
                for p in &mut coedge.pcurve.control_points {
                    p[0] += 0.5;
                }
            }
        }
        let domain = FaceDomain::new(&straddling, 1, 1e-8).unwrap();
        for (u, expected) in [
            (0.75, Location::Inside), (-0.5625, Location::Inside),
            (-0.75, Location::Outside), (0., Location::Outside),
        ] {
            assert_eq!(domain.classify([[u; 2], [0.5; 2]], 1_000).unwrap().location, expected);
        }
        assert!(!domain.on_linear_boundary([[1.; 2], [0.25, 0.5]]));
        let top = &mut straddling.loops[outer].coedges[2];
        top.pcurve = Curve {
            degree: 2,
            knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![vec![1.5, 0.75], vec![1., 0.875], vec![0.5, 0.75]],
            weights: vec![1., 3., 1.], periodic: false,
        };
        let curved = FaceDomain::new(&straddling, 1, 1e-8).unwrap();
        for u in [0.9375, -0.9375] {
            assert_eq!(curved.classify([[u; 2], [0.78125; 2]], 10_000).unwrap().location, Location::Inside);
        }
        assert_eq!(curved.classify([[-0.75; 2], [0.5; 2]], 1_000).unwrap().location, Location::Outside);
        assert!(!curved.on_linear_boundary([[1.; 2], [0.25, 0.5]]));
        let make_wide = |points: [[f64; 2]; 4]| {
            let mut wide = model.clone();
            wide.faces[1].holes.clear();
            for (i, coedge) in wide.loops[outer].coedges.iter_mut().enumerate() {
                *coedge = crate::Coedge::new(
                    coedge.edge, coedge.reversed,
                    crate::line(points[i].to_vec(), points[(i + 1) % 4].to_vec()),
                );
            }
            let first = &mut wide.loops[outer].coedges[0];
            *first = first.clone().with_trim(brep_topology::CoedgeTrim {
                curve_parameter: [0., 1.], pcurve_parameter: [0., 1.],
                periodic_lift: [[0, 0], [((points[1][0] + 1.) / 2.).floor() as i32, 0]],
            }).unwrap();
            wide
        };
        let wide = make_wide([[0., 0.125], [5., 0.75], [5., 0.8125], [0., 0.1875]]);
        let domain = FaceDomain::new(&wide, 1, 1e-8).unwrap();
        for v in [0.21875, 0.46875, 0.71875] {
            assert_eq!(domain.classify([[0.5; 2], [v; 2]], 1_000).unwrap().location, Location::Inside);
        }
        assert_eq!(domain.classify([[0.5; 2], [0.34375; 2]], 1_000).unwrap().location, Location::Outside);
        let overlapping = make_wide([[0., 0.125], [5., 0.125], [5., 0.625], [0., 0.625]]);
        let error = FaceDomain::new(&overlapping, 1, 1e-8).err().unwrap();
        assert!(error.message.contains("overlap in their interiors"));
        let mut curved_wide = make_wide([[0., 0.125], [4., 0.625], [4., 0.6875], [0., 0.1875]]);
        for (i, middle) in [(0, 0.4375), (2, 0.5)] {
            let coedge = &mut curved_wide.loops[outer].coedges[i];
            coedge.pcurve.degree = 2;
            coedge.pcurve.control_points.insert(1, vec![2., middle]);
            coedge.pcurve.weights = vec![1.; 3];
            coedge.pcurve.knots = vec![0., 0., 0., 1., 1., 1.];
        }
        let domain = FaceDomain::new(&curved_wide, 1, 1e-8).unwrap();
        for v in [0.21875, 0.46875] {
            assert_eq!(domain.classify([[0.5; 2], [v; 2]], 10_000).unwrap().location, Location::Inside);
        }
        assert_eq!(domain.classify([[0.5; 2], [0.34375; 2]], 10_000).unwrap().location, Location::Outside);
        let mut belt = model.clone();
        let bottom = crate::line(vec![-1., 0.25], vec![1., 0.25]);
        belt.loops[outer].coedges = vec![crate::Coedge::new(0, false, bottom).with_trim(
            brep_topology::CoedgeTrim {
                curve_parameter: [0., 1.], pcurve_parameter: [0., 1.],
                periodic_lift: [[0, 0], [1, 0]],
            },
        ).unwrap()];
        let cap = Curve {
            degree: 2, knots: vec![0., 0., 0., 1., 1., 1.],
            control_points: vec![vec![3., 0.75], vec![2., 0.875], vec![1., 0.75]],
            weights: vec![1.; 3], periodic: false,
        };
        belt.loops[hole].coedges = vec![crate::Coedge::new(1, false, cap)];
        let cutout = belt.loops.len();
        let corners = [[2.25, 0.375], [2.25, 0.625], [2.5, 0.625], [2.5, 0.375]];
        belt.loops.push(Loop {
            coedges: (0..4).map(|i| crate::Coedge::new(
                i, false, crate::line(corners[i].to_vec(), corners[(i + 1) % 4].to_vec()),
            )).collect(),
        });
        belt.faces[1].holes.push(cutout);
        let domain = FaceDomain::new(&belt, 1, 1e-8).unwrap();
        assert_eq!(domain.classify([[0.; 2], [0.78125; 2]], 10_000).unwrap().location, Location::Inside);
        assert_eq!(domain.classify([[0.; 2], [0.875; 2]], 10_000).unwrap().location, Location::Outside);
        assert!(!domain.on_linear_boundary([[1.; 2], [0.25, 0.75]]));
        assert_eq!(domain.classify([[0.375; 2], [0.5; 2]], 10_000).unwrap().location, Location::Outside);
        assert_eq!(domain.classify([[0.625; 2], [0.5; 2]], 10_000).unwrap().location, Location::Inside);
        let mut invalid_hole = belt.clone();
        for coedge in &mut invalid_hole.loops[cutout].coedges {
            for p in &mut coedge.pcurve.control_points {
                p[1] -= 0.25;
            }
        }
        assert!(FaceDomain::new(&invalid_hole, 1, 1e-8).is_err());
        let mut seam_cutout = belt.clone();
        for coedge in &mut seam_cutout.loops[cutout].coedges {
            for p in &mut coedge.pcurve.control_points {
                p[0] -= 1.375;
            }
        }
        let seam_domain = FaceDomain::new(&seam_cutout, 1, 1e-8).unwrap();
        for u in [0.9375, -0.9375] {
            assert_eq!(seam_domain.classify([[u; 2], [0.5; 2]], 10_000).unwrap().location, Location::Outside);
        }
        assert_eq!(seam_domain.classify([[0.75; 2], [0.5; 2]], 10_000).unwrap().location, Location::Inside);
        assert!(!seam_domain.on_linear_boundary([[1.; 2], [0.25, 0.375]]));
        for coedge in &mut seam_cutout.loops[cutout].coedges {
            for p in &mut coedge.pcurve.control_points {
                p[1] -= 0.25;
            }
        }
        assert!(FaceDomain::new(&seam_cutout, 1, 1e-8).is_err());
        let mut off_seam = belt.clone();
        for wire in [outer, hole] {
            for point in &mut off_seam.loops[wire].coedges[0].pcurve.control_points {
                point[0] += 0.5;
            }
        }
        let rotated = FaceDomain::new(&off_seam, 1, 1e-8).unwrap();
        assert_eq!(rotated.classify([[0.625; 2], [0.78125; 2]], 10_000).unwrap().location, Location::Inside);
        assert_eq!(rotated.classify([[0.375; 2], [0.5; 2]], 10_000).unwrap().location, Location::Outside);
        assert!(!rotated.on_linear_boundary([[1.; 2], [0.25, 0.5]]));
        belt.loops[hole].coedges[0].pcurve = belt.loops[hole].coedges[0].pcurve.reverse().unwrap();
        assert!(FaceDomain::new(&belt, 1, 1e-8).is_err());
        let seam = &mut model.loops[outer].coedges[1];
        *seam = seam.clone().with_trim(brep_topology::CoedgeTrim {
            periodic_lift: [[0; 2]; 2], ..trim
        }).unwrap();
        assert!(FaceDomain::new(&model, 1, 1e-8).is_err());
    }

    #[test]
    fn closed_linear_boundary_membership_does_not_expand_the_trim() {
        let model = crate::cuboid([0., 0., 0.], [1., 1., 1.]).unwrap();
        let domain = FaceDomain::new(&model, 0, 1e-7).unwrap();
        assert!(domain.contains_closed_rectangle([[0., 1.], [0., 1.]]));
        assert!(domain.contains_closed_rectangle([[0., 0.], [0.25, 0.75]]));
        assert!(!domain.contains_closed_rectangle([[-1e-15, 1.], [0., 1.]]));
        assert!(domain.on_linear_boundary([[0., 0.], [0.25, 0.75]]));
        assert!(domain.on_linear_boundary([[0.25, 0.75], [1., 1.]]));
        assert!(!domain.on_linear_boundary([[1e-15, 1e-15], [0.25, 0.75]]));
        assert!(!domain.on_linear_boundary([[0., 0.1], [0.25, 0.75]]));
        assert!(!domain.on_linear_boundary([[0., 0.], [-0.1, 0.75]]));
    }
    #[test]
    fn box_faces_use_pcurves_in_loop_order() {
        let model = crate::cuboid([0., 0., 0.], [10., 20., 30.]).unwrap();
        assert!(
            model
                .loops
                .iter()
                .flat_map(|l| &l.coedges)
                .any(|c| c.reversed)
        );
        for i in 0..model.faces.len() {
            let d = FaceDomain::new(&model, i, 1e-7).unwrap();
            assert_eq!(
                d.classify([[0.5; 2]; 2], 1000).unwrap().location,
                Location::Inside
            );
        }
        assert!(FaceDomain::new(&model, 100, 1e-7).is_err());
    }
    #[test]
    fn cap_hole_is_excluded_and_boundary_cells_stay_unresolved() {
        let outer = Curve::from_polyline(vec![
            vec![0., 0.],
            vec![10., 0.],
            vec![10., 10.],
            vec![0., 10.],
            vec![0., 0.],
        ])
        .unwrap();
        let hole = Curve::from_polyline(vec![
            vec![3., 3.],
            vec![3., 7.],
            vec![7., 7.],
            vec![7., 3.],
            vec![3., 3.],
        ])
        .unwrap();
        let model = crate::prism::extrude(&[vec![outer], vec![hole]], 0., 2.).unwrap();
        model.validate().unwrap();
        let d = FaceDomain::new(&model, model.faces.len() - 1, 1e-7).unwrap();
        assert_eq!(
            d.classify([[0.5; 2]; 2], 1000).unwrap().location,
            Location::Outside
        );
        assert_eq!(
            d.classify([[0.1, 0.2], [0.1, 0.2]], 1000).unwrap().location,
            Location::Inside
        );
        assert_eq!(
            d.classify([[0.2, 0.4], [0.4, 0.6]], 1000).unwrap().location,
            Location::Unresolved
        );
        assert!(d.classify([[-0.1, 0.2], [0.1, 0.2]], 1000).is_err());
    }
}

pub use crate::profile::pcurve_trim::ExactPcurveSpan;

/// Restrict the authored pcurve without materializing new floating-point poles.
/// Coordinates retain their literal sheet in the surface parameter plane.
pub fn active_pcurve_spans(coedge: &crate::Coedge) -> Result<Vec<ExactPcurveSpan>> {
    let curve = &coedge.pcurve;
    let interval = coedge.trim().map_or_else(|| curve.domain(), |trim| trim.pcurve_parameter);
    let [Some(a), Some(b)] = interval.map(num_rational::BigRational::from_float) else {
        return Err(Error::new("BREP_INVALID_INPUT", "Invalid pcurve interval"));
    };
    crate::profile::pcurve_trim::exact_pcurve_spans(curve, [a, b])
}

pub struct TrimAudit {
    pub unsupported_active_faces: Vec<(usize, Error)>,
    /// Missing entries remain explicit for unsupported or unvisited faces.
    pub faces: Vec<Option<nurbs_core::trim_region_audit::Report>>,
    pub all_valid: bool,
    pub pairs: usize,
    pub cells: usize,
    pub domain_cells: usize,
}
/// UV-region evidence only; edge lifts, surface embedding and volume validity
/// have separate checks. Every budget is shared by all inspected faces.
pub fn audit_trim_regions(
    model: &Model,
    tolerance_uv: f64,
    max_pairs: usize,
    max_cells: usize,
    max_domain_cells: usize,
) -> Result<TrimAudit> {
    audit_trim_regions_impl(model, tolerance_uv, max_pairs, max_cells, max_domain_cells, false, false)
}
/// Edge refinement has independently checked both the authored trim
/// correspondence and the complete original use. Its material contour is the
/// stored pcurve, while the partial clock is retained as correspondence data.
pub(crate) fn audit_edge_trim_regions(
    model: &Model,
    tolerance_uv: f64,
    max_pairs: usize,
    max_cells: usize,
    max_domain_cells: usize,
) -> Result<TrimAudit> {
    audit_trim_regions_impl(model, tolerance_uv, max_pairs, max_cells, max_domain_cells, true, false)
}
pub(crate) fn audit_active_trim_regions(
    model: &Model, tolerance_uv: f64, max_pairs: usize, max_cells: usize, max_domain_cells: usize,
) -> Result<TrimAudit> {
    audit_trim_regions_impl(model, tolerance_uv, max_pairs, max_cells, max_domain_cells, false, true)
}
fn audit_trim_regions_impl(
    model: &Model,
    tolerance_uv: f64,
    max_pairs: usize,
    max_cells: usize,
    max_domain_cells: usize,
    edge_refinement: bool,
    active_intervals: bool,
) -> Result<TrimAudit> {
    if active_intervals {
        model.validate_active_edge_geometry()?;
    } else {
        model.validate_boundary_diagnostic_inputs()?;
    }
    if !(1..=100000).contains(&max_pairs)
        || !(1..=100000).contains(&max_cells)
        || !(1..=1000000).contains(&max_domain_cells)
        || !tolerance_uv.is_finite()
        || tolerance_uv <= 0.
    {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Trim audit requires positive tolerance and bounded work",
        ));
    }
    let mut out = TrimAudit {
        unsupported_active_faces: Vec::new(),
        faces: Vec::new(),
        all_valid: !model.faces.is_empty(),
        pairs: 0,
        cells: 0,
        domain_cells: 0,
    };
    for (index, face) in model.faces.iter().enumerate() {
        let (mut loops, periodic) = match face_pcurves(model, face, edge_refinement) {
            Ok(contours) => contours,
            Err(error) if active_intervals && error.code == "BREP_UNSUPPORTED_OPERATION" => {
                out.unsupported_active_faces.push((index, error));
                out.faces.push(None);
                out.all_valid = false;
                continue;
            }
            Err(error) => return Err(error),
        };
        if periodic {
            // Prove one-copy coverage before auditing the original outer/hole
            // orientation. Clipping can produce several positive outer loops.
            match periodic_wire::project(&face.surface, &loops) {
                Ok((projected, periodic_wire::Projection::Wrapped)) => loops = projected,
                Ok(_) => {}
                Err(error) if error.code == "BREP_UNSUPPORTED_OPERATION" => {
                    let Some(relocated) = periodic_rectangle::quotient_audit_chart(model, face)? else {
                        return Err(error);
                    };
                    loops = relocated;
                }
                Err(error) => return Err(error),
            }
        }
        for wire in &mut loops {
            let singleton = wire.len() == 1;
            let periodic_carrier = singleton
                && wire[0].periodic
                && closed_carrier::literal_multispan(&wire[0]);
            let split_rim = !singleton
                && wire.iter().any(|curve| curve.degree > 1
                    && closed_carrier::literal_multispan(curve));
            if edge_refinement || periodic_carrier || split_rim {
                let mut prepared = Vec::new();
                for curve in wire.iter() {
                    if singleton || (edge_refinement || curve.degree > 1)
                        && closed_carrier::literal_multispan(curve)
                    {
                        match closed_carrier::prepare(
                            curve, tolerance_uv, max_cells - out.cells, max_domain_cells - out.domain_cells,
                        ) {
                            Ok((curves, cells, work)) => {
                                out.cells += cells;
                                out.domain_cells += work;
                                prepared.extend(curves);
                            }
                            Err(err) if edge_refinement || err.code != "BREP_CLOSED_UV_REFUSED" => return Err(err),
                            Err(_) => prepared.push(curve.clone()),
                        }
                    } else { prepared.push(curve.clone()); }
                }
                *wire=prepared;
            }
        }
        let result = if out.pairs < max_pairs
            && out.cells < max_cells
            && out.domain_cells < max_domain_cells
            && loops.len() <= 16
            && loops.iter().all(|l| l.len() >= 2)
            && loops.iter().map(Vec::len).sum::<usize>() <= 256
        {
            Some(nurbs_core::trim_region_audit::inspect(
                &loops,
                tolerance_uv,
                max_pairs - out.pairs,
                max_cells - out.cells,
                max_domain_cells - out.domain_cells,
            )?)
        } else {
            None
        };
        if let Some(r) = &result {
            out.pairs += r.pairs;
            out.cells += r.cells;
            out.domain_cells += r.domain_cells;
        }
        out.all_valid &= result.as_ref().is_some_and(|r| r.valid == Some(true));
        out.faces.push(result);
    }
    Ok(out)
}
#[cfg(test)]
mod trim_audit_tests {
    use super::*;
    #[test]
    fn cube_regions_and_global_exhaustion_preserve_face_indices() {
        let m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let before = format!("{m:?}");
        let r = audit_trim_regions(&m, 1e-8, 1000, 10000, 100000).unwrap();
        assert!(r.all_valid);
        assert_eq!(r.faces.len(), 6);
        for (p, c, d) in [(1, 10000, 100000), (1000, 1, 100000), (1000, 10000, 1)] {
            let r = audit_trim_regions(&m, 1e-8, p, c, d).unwrap();
            assert!(!r.all_valid);
            assert_eq!(r.faces.len(), 6);
            assert!(r.pairs <= p && r.cells <= c && r.domain_cells <= d);
        }
        assert_eq!(format!("{m:?}"), before);
    }
}
