//! Six endpoint-owned curves for a central corner rim, not a filled surface.
use super::TrihedralStrips;
use nurbs_core::{
    Error, Result,
    curve::Curve,
    curve_join::{self, Decision, Endpoint, Tolerances},
};

pub struct RimConnector {
    pub source_face: usize,
    /// (strip index, endpoint of that strip's near cross-section).
    pub ports: [(usize, usize); 2],
    pub curve: Curve,
    pub joins: [curve_join::Report; 2],
}
pub struct TrihedralRim {
    pub cross_sections: [Curve; 3],
    pub connectors: Vec<RimConnector>,
    /// One cyclic traversal, oriented through literal source-owned endpoints.
    pub ordered: Vec<Curve>,
}
fn refuse(message: &str) -> Error {
    Error::new("BREP_TRIHEDRAL_RIM_UNPROVEN", message)
}
fn endpoint(c: &Curve, end: usize) -> Result<(Vec<f64>, Vec<f64>)> {
    c.validate()?;
    if c.periodic || c.degree < 2 || c.control_points[0].len() != 3 {
        return Err(refuse("Need clamped regular spatial cross-sections"));
    }
    let d = c.domain();
    if !c.knots[..=c.degree].iter().all(|&t| t == d[0])
        || !c.knots[c.control_points.len()..].iter().all(|&t| t == d[1])
    {
        return Err(refuse("Cross-section endpoint is not clamped"));
    }
    let n = c.control_points.len();
    let (i, j) = if end == 0 { (0, 1) } else { (n - 1, n - 2) };
    let p = c.control_points[i].clone();
    // Outward endpoint tangent: from adjacent pole to the owned endpoint.
    let mut tangent: Vec<f64> = p
        .iter()
        .zip(&c.control_points[j])
        .map(|(a, b)| a - b)
        .collect();
    let length = tangent.iter().map(|v| v * v).sum::<f64>().sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(refuse("Degenerate endpoint tangent"));
    }
    for v in &mut tangent {
        *v /= length;
    }
    Ok((p, tangent))
}
/// Preserve each actual cross-section endpoint literally. Fresh G0/G1/G2
/// inspection is mandatory; this does not certify interior rim simplicity,
/// support-face membership, a corner fill or closed-solid assembly.
pub fn build_trihedral_rim(strips: &TrihedralStrips, tolerances: [f64; 3]) -> Result<TrihedralRim> {
    if strips.strips.len() != 3 || tolerances.iter().any(|v| !v.is_finite() || *v < 0.) {
        return Err(refuse("Need three strips and finite tolerances"));
    }
    let cross_sections: [Curve; 3] = std::array::from_fn(|i| {
        let strip = &strips.strips[i];
        let near = if strip.end_order[0] == 0 { 0 } else { 1 };
        strip.patch.ends[near].curve.clone()
    });
    let mut faces = std::collections::BTreeMap::<usize, Vec<(usize, usize)>>::new();
    for (i, strip) in strips.strips.iter().enumerate() {
        for side in 0..2 {
            faces
                .entry(strip.support_faces[side])
                .or_default()
                .push((i, side));
        }
    }
    let (connectors, ordered) = connect_sections(&cross_sections, faces, tolerances, 1.)?;
    Ok(TrihedralRim { cross_sections, connectors, ordered })
}

/// Construct a closed boundary proposal for a convex sharp corner directly
/// from the selected radii. Section endpoint jets match the planar supports.
/// Interior curvature, central fill and whole-body admission are separate.
pub fn propose_convex_corner_rim(
    source: &crate::Model, shell: usize, vertex: usize, requests: &[super::EdgeRadius],
    runout_mm: f64, tolerances: [f64; 3], max_work: usize,
) -> Result<Vec<Curve>> {
    Ok(convex_sections(source, shell, vertex, requests, runout_mm, tolerances, max_work, None)?.0)
}

pub struct ConvexEdgeStrip {
    pub edge: crate::TopoId,
    pub prescribed_radius_mm: f64,
    /// Sharp planar termination: v=0 shares the far strip section; v=1
    /// collapses onto the original affine edge at end_parameter.
    pub end_cap: nurbs_core::surface::Surface,
    pub end_parameter: f64,
    /// In section parameter order, u=0 then u=1.
    pub support_faces: [crate::TopoId; 2],
    pub surface: nurbs_core::surface::Surface,
    /// Radius of the transverse section at u=0.5 over the entire v interval.
    pub radius_mm: [f64; 2],
}

/// Extend each owned near section for the specified physical length.
pub fn propose_convex_corner_strips(
    source: &crate::Model, shell: usize, vertex: usize, requests: &[super::EdgeRadius],
    runout_mm: f64, length_mm: f64, tolerances: [f64; 3], max_work: usize,
) -> Result<(Vec<Curve>, Vec<ConvexEdgeStrip>)> {
    if !length_mm.is_finite() || length_mm <= 0. {
        return Err(refuse("Expected positive finite strip length"));
    }
    let (rim,strips,_) = convex_sections(source,shell,vertex,requests,runout_mm,tolerances,max_work,Some(length_mm))?;
    Ok((rim,strips))
}

/// Both children retain the original edge parameter direction. The retained
/// edge runs from the shared stop vertex toward the unmodified end.
pub struct ConvexStopBinding {
    pub strip: ConvexEdgeStrip,
    pub vertex: usize,
    pub corner_edge: crate::TopoId,
    pub retained_edge: crate::TopoId,
}

/// Ordered cut from one stop vertex to the other on a single original face.
pub struct ConvexFaceCutPath {
    pub face: crate::TopoId,
    pub partitioned_face: crate::TopoId,
    pub stop_vertices: [usize; 2],
    pub segments: Vec<(Curve, Curve)>, // world curve and its face-local pcurve
}

pub struct PartitionedConvexStops {
    pub model: crate::Model,
    pub bindings: Vec<ConvexStopBinding>,
    pub face_paths: Vec<ConvexFaceCutPath>,
}

pub struct ConvexRetainedBoundary {
    /// Traversal of the cut followed by the original boundary back to its start.
    pub cut_reversed: bool,
    pub original_coedges: Vec<crate::Coedge>,
    pub uv: Vec<Curve>,
    pub audit: nurbs_core::trim_region_audit::Report,
}

impl PartitionedConvexStops {
    pub fn retained_boundary(&self, index: usize, tolerance_uv: f64, max_work: usize)
        -> Result<ConvexRetainedBoundary> {
        let path = self.face_paths.get(index).ok_or_else(|| refuse("Missing convex cut path"))?;
        let face_index = self.model.1.faces.iter().position(|f| *f == path.partitioned_face)
            .ok_or_else(|| refuse("Missing cut support face"))?;
        let face = &self.model.faces[face_index];
        if !face.holes.is_empty() { return Err(refuse("Retained boundary requires a single original loop")); }
        let wire = &self.model.loops[face.outer].coedges;
        let stop_edges: std::collections::BTreeSet<_> = self.bindings.iter().map(|b| b.corner_edge).collect();
        let mut chain = None;
        for (i,co) in wire.iter().enumerate() {
            let start = self.model.edges[co.edge].vertices[usize::from(co.reversed)];
            if !path.stop_vertices.contains(&start) || stop_edges.contains(&self.model.1.edges[co.edge]) { continue; }
            let mut retained = Vec::new();
            let mut current = start;
            for co in wire.iter().cycle().skip(i).take(wire.len()) {
                let ends = self.model.edges[co.edge].vertices;
                if ends[usize::from(co.reversed)] != current || stop_edges.contains(&self.model.1.edges[co.edge]) {
                    return Err(refuse("Broken retained edge chain"));
                }
                retained.push(co.clone());
                current = ends[usize::from(!co.reversed)];
                if path.stop_vertices.contains(&current) { break; }
            }
            if current == start || !path.stop_vertices.contains(&current) || chain.is_some() {
                return Err(refuse("Ambiguous retained edge chain"));
            }
            chain = Some((start == path.stop_vertices[0],retained));
        }
        let (cut_reversed,original_coedges) = chain.ok_or_else(|| refuse("Missing retained edge chain"))?;
        let mut uv: Vec<Curve> = if cut_reversed {
            path.segments.iter().rev().map(|(_,pc)| pc.reverse()).collect::<Result<_>>()?
        } else { path.segments.iter().map(|(_,pc)| pc.clone()).collect() };
        uv.extend(original_coedges.iter().map(|co| co.pcurve.clone()));
        // Anchor projected cut endpoints to the original UV coedges at
        // both stops. Give each internal join one shared literal UV point,
        // then independently prove the modified pcurve on the support.
        let cut_count = path.segments.len();
        for j in 0..cut_count {
            let prev = (j+uv.len()-1)%uv.len();
            let start = uv[prev].control_points.last().unwrap().clone();
            uv[j].control_points[0] = start;
        }
        let end = uv[cut_count].control_points[0].clone();
        *uv[cut_count-1].control_points.last_mut().unwrap() = end;
        for (j,pc) in uv[..cut_count].iter().enumerate() {
            let original = if cut_reversed {cut_count-1-j} else {j};
            let proof = nurbs_core::curve_surface_agreement::verify(&path.segments[original].0,
                pc,&face.surface,cut_reversed,self.model.tolerance_mm,max_work)?;
            if proof.status != nurbs_core::curve_surface_agreement::Status::WithinTolerance {
                return Err(refuse("Retained cut no longer agrees with its source surface"));
            }
        }
        let audit = nurbs_core::trim_region_audit::inspect(std::slice::from_ref(&uv),
            tolerance_uv,max_work,max_work,max_work)?;
        Ok(ConvexRetainedBoundary {cut_reversed,original_coedges,uv,audit})
    }
}

/// Partition each selected root edge at its native strip stop, updating both
/// incident face loops. Publication is atomic even if a later split refuses.
pub fn partition_convex_corner_stops(
    source: &crate::Model, shell: usize, vertex: usize, requests: &[super::EdgeRadius],
    runout_mm: f64, length_mm: f64, tolerances: [f64;3], max_work: usize,
) -> Result<PartitionedConvexStops> {
    if !length_mm.is_finite() || length_mm <= 0. {
        return Err(refuse("Expected positive finite strip length"));
    }
    let (_, strips, connectors) = convex_sections(source, shell, vertex, requests,
        runout_mm, tolerances, max_work, Some(length_mm))?;
    let mut model = source.clone();
    let mut bindings = Vec::with_capacity(strips.len());
    for strip in strips {
        let edge = model.1.edges.iter().position(|&id| id == strip.edge)
            .ok_or_else(|| refuse("Missing original strip stop edge"))?;
        let corner = usize::from(model.edges[edge].vertices[1] == vertex);
        let split = crate::healing::edge_fix::partition_edge_uses(&model, edge, strip.end_parameter)?;
        let point = split.model.vertices[split.vertex].point;
        if strip.end_cap.control_points.iter().any(|row| row.last().map(Vec::as_slice) != Some(&point[..])) {
            return Err(refuse("Partition vertex differs from the strip stop"));
        }
        bindings.push(ConvexStopBinding {
            strip, vertex: split.vertex, corner_edge: split.child_identities[corner],
            retained_edge: split.child_identities[1-corner],
        });
        model = split.model;
    }
    let mut face_paths = Vec::with_capacity(connectors.len());
    let mut remaining = max_work;
    for connector in connectors {
        let [(a,ua),(b,ub)] = connector.ports;
        let first = &bindings[a];
        let last = &bindings[b];
        let side = |s:&nurbs_core::surface::Surface,u| s.iso(nurbs_core::surface::Axis::U,u as f64);
        let face = source.1.faces[connector.source_face];
        if first.strip.support_faces[ua] != face || last.strip.support_faces[ub] != face {
            return Err(refuse("Cut path refers to the wrong support face"));
        }
        let mut segments = Vec::with_capacity(5);
        let curves = [side(&first.strip.end_cap,ua)?.reverse()?,
            side(&first.strip.surface,ua)?.reverse()?,connector.curve,
            side(&last.strip.surface,ub)?,side(&last.strip.end_cap,ub)?];
        let mut previous = model.vertices[first.vertex].point.to_vec();
        for curve in curves {
            let [lo,hi] = curve.domain();
            if curve.evaluate(lo)?.point != previous {
                return Err(refuse("Disconnected source-face cut path"));
            }
            previous = curve.evaluate(hi)?.point;
            if remaining == 0 { return Err(refuse("Cut path projection budget exhausted")); }
            let projection = nurbs_core::curve_pullback::project(&curve,
                &source.faces[connector.source_face].surface,
                nurbs_core::curve_pullback::Limits { tolerance: source.tolerance_mm / 2.,
                    max_segments: 256, max_iterations: 32, agreement_cells: remaining.min(100000) })?;
            remaining = remaining.checked_sub(projection.agreement_cells)
                .ok_or_else(|| refuse("Cut path projection budget exceeded"))?;
            if !projection.within_tolerance { return Err(refuse("Cut path lift is unproven")); }
            let pc = projection.pcurve.ok_or_else(|| refuse("Missing cut path pcurve"))?;
            segments.push((curve,pc));
        }
        if previous != model.vertices[last.vertex].point {
            return Err(refuse("Cut path misses its terminal stop vertex"));
        }
        face_paths.push(ConvexFaceCutPath {face, partitioned_face:model.1.faces[connector.source_face], stop_vertices:[first.vertex,last.vertex], segments});
    }
    Ok(PartitionedConvexStops { model, bindings, face_paths })
}

fn convex_sections(
    source: &crate::Model, shell: usize, vertex: usize, requests: &[super::EdgeRadius],
    runout_mm: f64, tolerances: [f64; 3], max_work: usize, strip_length: Option<f64>,
) -> Result<(Vec<Curve>, Vec<ConvexEdgeStrip>,Vec<RimConnector>)> {
    let mut strips = Vec::new();
    if tolerances.iter().any(|v| !v.is_finite() || *v <= 0.) || tolerances[0] > source.tolerance_mm {
        return Err(refuse("Invalid corner rim tolerances"));
    }
    let plan = super::plan_convex_corner_setbacks(source,shell,vertex,requests,runout_mm,max_work)?;
    let origin = source.vertices[vertex].point;
    let mut sections = Vec::new();
    let mut faces = std::collections::BTreeMap::<usize, Vec<(usize,usize)>>::new();
    for edge in &plan.edges {
        let ends = source.edges[edge.edge].vertices;
        let far = source.vertices[if ends[0] == vertex { ends[1] } else { ends[0] }].point;
        let delta: [f64;3] = std::array::from_fn(|k| far[k]-origin[k]);
        let length = delta[0].hypot(delta[1]).hypot(delta[2]);
        let axis = delta.map(|x| x/length);
        let center: [f64;3] = std::array::from_fn(|k| origin[k]+axis[k]*edge.distance_mm);
        let mut ends = Vec::new();
        let mut owners = Vec::new();
        for port in &plan.ports {
            if let Some(side) = port.edges.iter().position(|e| *e == edge.edge) {
                let foot = port.feet_mm[side];
                let advance = edge.distance_mm-(foot[0]+foot[1])*0.5;
                let point: [f64;3] = std::array::from_fn(|k|
                    (port.position_mm[k][0]+port.position_mm[k][1])*0.5+advance*axis[k]);
                faces.entry(port.face).or_default().push((sections.len(),ends.len()));
                ends.push(point);
                owners.push(port.identity);
            }
        }
        let [a,b] = ends.as_slice() else { return Err(refuse("Missing corner section endpoints")); };
        let toward = |p: &[f64;3], t: f64| (0..3).map(|k| p[k]+t*(center[k]-p[k])).collect();
        let section = |handle: f64| Curve {
            degree: 5, periodic: false, knots: [vec![0.;6],vec![1.;6]].concat(), weights: vec![1.;6],
            control_points: vec![a.to_vec(),toward(a,handle),toward(a,2.*handle),
                                 toward(b,2.*handle),toward(b,handle),b.to_vec()],
        };
        // Larger handles bring the midpoint nearer the wedge apex and increase
        // its curvature. Admit only a measured radius interval of the saved poles.
        let mut lower = 0.;
        let mut upper = 0.5;
        let mut matched = None;
        for _ in 0..56 {
            let h = (lower+upper)*0.5;
            let curve = section(h);
            let k = nurbs_core::curve_differential::at(
                &curve, 0.5, nurbs_core::curve_differential::Side::Automatic,
            )?.curvature.ok_or_else(|| refuse("Unresolved section midpoint curvature"))?;
            let min_radius = (1./k[1]).next_down();
            let max_radius = (1./k[0]).next_up();
            if min_radius >= (edge.radius_mm-tolerances[0]).next_up()
                && max_radius <= (edge.radius_mm+tolerances[0]).next_down() {
                matched = Some(curve);
                break;
            }
            if min_radius > edge.radius_mm { lower = h; } else { upper = h; }
        }
        let section = matched.ok_or_else(|| refuse("Section midpoint radius outside tolerance"))?;
        if let Some(span) = strip_length {
            if edge.distance_mm + span >= length {
                return Err(refuse("Strip reaches the far vertex"));
            }
            let surface = nurbs_core::surface::extrude(&section, axis.map(|x| x*span))?;
            let radius = strip_radius(&surface)?;
            if radius[0] < (edge.radius_mm-tolerances[0]).next_up()
                || radius[1] > (edge.radius_mm+tolerances[0]).next_down() {
                return Err(refuse("Whole strip midpoint radius outside tolerance"));
            }
            let source_edge = &source.edges[edge.edge];
            let fraction = (edge.distance_mm + span) / length;
            let t = if source_edge.vertices[0] == vertex { fraction } else { 1.-fraction };
            let [lo,hi] = source_edge.curve.domain();
            let end_parameter = lo + (hi-lo)*t;
            if !(lo < end_parameter && end_parameter < hi) {
                return Err(refuse("Strip stop does not resolve inside the source edge"));
            }
            let tip = source_edge.curve.evaluate(end_parameter)?.point;
            let boundary = surface.iso(nurbs_core::surface::Axis::V,1.)?;
            // The section is polynomial. Its complete convex hull must fit
            // within the transverse plane tolerance about the source-edge tip.
            use nurbs_core::interval_eval::Interval as I;
            for pole in &boundary.control_points {
                let mut distance = I::point(0.);
                for k in 0..3 {
                    distance = distance.add(I::point(pole[k]).sub(I::point(tip[k]))?.mul(I::point(axis[k]))?)?;
                }
                if distance.lo < -tolerances[0] || distance.hi > tolerances[0] {
                    return Err(refuse("Strip stop misses its source-edge cross section"));
                }
            }
            let mut collapsed = boundary.clone();
            collapsed.control_points.fill(tip);
            let end_cap = nurbs_core::surface::ruled_surface(&boundary,&collapsed)?;
            strips.push(ConvexEdgeStrip {end_cap,end_parameter,edge:edge.identity, prescribed_radius_mm:edge.radius_mm, support_faces: owners.try_into()
                .map_err(|_| refuse("Expected two strip support faces"))?,surface,radius_mm:radius});
        }
        sections.push(section);
    }
    let (connectors,rim) = connect_sections(&sections,faces,tolerances, 0.65)?;
    Ok((rim,strips,connectors))
}

/// Construct a central proposal from original face connectors and strip end sections.
pub fn propose_convex_corner_center(
    source: &crate::Model, shell: usize, vertex: usize, requests: &[super::EdgeRadius],
    runout_mm: f64, length_mm: f64, tolerances: [f64;3], tolerance_uv: f64,
    max_work: usize, max_cells: usize, options: super::GraphOptions,
) -> Result<super::CentralGraph> {
    let bounds = convex_center_bounds(source,shell,vertex,requests,runout_mm,length_mm,
        tolerances,tolerance_uv,max_work,max_cells)?;
    super::central_graph::fit_transition_rim(&bounds,options)
}

/// Position-constrained alternative to a single graph. The graph supplies
/// only an interior point. The complete outside edges come from original
/// strip and support curves. Internal G2 and apex regularity require inspection.
pub fn propose_convex_center_panels(
    source: &crate::Model, shell: usize, vertex: usize, requests: &[super::EdgeRadius],
    runout_mm: f64, length_mm: f64, tolerances: [f64;3], tolerance_uv: f64,
    max_work: usize, max_cells: usize, options: super::GraphOptions,
) -> Result<Vec<nurbs_core::surface::Surface>> {
    let bounds = convex_center_bounds(source,shell,vertex,requests,runout_mm,length_mm,
        tolerances,tolerance_uv,max_work,max_cells)?;
    let guide = super::central_graph::fit_transition_rim(&bounds,options)?;
    let guide_center = guide.surface.evaluate(0.5,0.5)?.point;
    let apex = source.vertices[vertex].point;
    let normal = options.frame[2];
    let depth: f64 = (0..3).map(|k| (guide_center[k]-apex[k])*normal[k]).sum();
    let build = |center| build_convex_center_panels(&bounds, center, normal, runout_mm, length_mm);
    let mut panels = build(guide_center)?;
    let score = |fan: &[nurbs_core::surface::Surface]| -> Result<f64> {
        fan.iter().try_fold(0.0_f64, |peak,panel|
            Ok(peak.max(sampled_connector_curvature(panel)?)))
    };
    let mut best = score(&panels)?;
    // The pole is common to the whole fan. Rank each height with every
    // incident sector present, so improving one panel cannot hide a new peak.
    for fraction in [-0.5, -0.25, 0.25, 0.5] {
        let center = std::array::from_fn(|k|
            guide_center[k] + fraction*runout_mm*depth.signum()*normal[k]);
        let candidate = build(center)?;
        let peak = score(&candidate)?;
        if peak < best {
            best = peak;
            panels = candidate;
        }
    }
    for panel in &mut panels {
        if let Some(candidate) = super::panel_relaxation::improve(panel, runout_mm)? {
            *panel = candidate;
        }
    }
    Ok(panels)
}

fn build_convex_center_panels(
    bounds: &[(Curve,nurbs_core::surface::Surface,Curve)], center: [f64;3], normal: [f64;3],
    runout_mm: f64, length_mm: f64,
) -> Result<Vec<nurbs_core::surface::Surface>> {
    let count = bounds.len();
    // Even sides are near sections at v=0 of ruled strips. Continue the
    // transverse derivative toward the corner. The adjoining face connector
    // interpolates the same two directions within its support plane.
    let mut directions = vec![[0.;3];count];
    for i in (0..count).step_by(2) {
        let surface = &bounds[i].1;
        let first = &surface.control_points[0];
        let step = std::array::from_fn(|k| (first[0][k]-first[1][k])*runout_mm/length_mm);
        directions[i] = step;
        directions[(i+1)%count] = step;
    }
    let mut panels = Vec::with_capacity(count);
    for (i,(curve,_,_)) in bounds.iter().enumerate() {
        if curve.weights.iter().any(|w| *w != 1.) || curve.degree != 5 || curve.control_points.len() != 6 {
            return Err(refuse("Central continuation requires quintic polynomial Bezier sides"));
        }
        let mut poles = Vec::new();
        for (j,p) in curve.control_points.iter().enumerate() {
            // Repeating each endpoint direction at three quintic poles makes
            // its first and second u derivatives vanish at the shared spoke.
            // The neighbouring strip has constant transverse direction there.
            let d = if j < 3 { directions[i] } else { directions[(i+1)%count] };
            let h: f64 = (0..3).map(|k|(p[k]-center[k])*normal[k]).sum();
            let near = |s:f64| (0..3).map(|k|p[k]+s*d[k]).collect();
            let inner = |s:f64| (0..3).map(|k|center[k]+s*(p[k]-center[k]-h*normal[k])).collect();
            poles.push(vec![p.clone(),near(0.2),near(0.4),inner(0.5),inner(0.25),center.to_vec()]);
        }
        let panel = nurbs_core::surface::Surface {
            degree_u:curve.degree,degree_v:5,periodic_u:false,periodic_v:false,
            knots_u:curve.knots.clone(),knots_v:[vec![0.;6],vec![1.;6]].concat(),
            weights:vec![vec![1.;6];poles.len()],control_points:poles,
        };
        let mut panel = panel;
        if i % 2 == 1 {
            // A midpoint correction in the support plane changes the radial
            // speed without disturbing either spoke's first two derivatives.
            let a = directions[i];
            let b = directions[(i + 1) % count];
            let cross: [f64;3] = std::array::from_fn(|k|
                a[(k+1)%3]*b[(k+2)%3] - a[(k+2)%3]*b[(k+1)%3]);
            let norm_sq: f64 = cross.iter().map(|x| x*x).sum();
            if !(norm_sq > 0.) { return Err(refuse("Unresolved connector support plane")); }
            let mid = panel.evaluate(0.5,0.)?.point;
            let toward: [f64;3] = std::array::from_fn(|k| center[k]-mid[k]);
            let height = toward.iter().zip(cross).map(|(x,y)| x*y).sum::<f64>() / norm_sq;
            let original = panel;
            panel = nurbs_core::surface_edit::elevate(&original,nurbs_core::surface::Axis::U,6)?;
            let mut correction = [0.;3];
            for k in 0..3 {
                // The middle degree-six Bernstein basis value at 1/2 is 5/16.
                correction[k] = (toward[k]-height*cross[k]-(a[k]+b[k])*0.5)*16./5.;
            }
            for row in &mut panel.control_points {
                row[5] = center.to_vec();
                for k in 0..3 {
                    if normal[k].abs() == 1. && (0..3).all(|j| j == k || normal[j] == 0.) {
                        row[3][k] = center[k];
                        row[4][k] = center[k];
                    }
                }
            }
            let template = panel;
            panel = original;
            let mut best = sampled_connector_curvature(&panel)?;
            if best > 10. {
                for fraction in [1./64., 1./32., 1./16., 1./8.] {
                    let mut candidate = template.clone();
                    for row in 1..=2 {
                        for (k, delta) in correction.iter().enumerate() {
                            candidate.control_points[3][row][k] += fraction * row as f64 * delta / 5.;
                        }
                    }
                    let score = sampled_connector_curvature(&candidate)?;
                    if score < best {
                        panel = candidate;
                        best = score;
                    }
                }
            }
            if best > 10. && panel.degree_u == 6 {
                // The middle control in both degree-six directions changes
                // height only in the interior: the bump has triple zeros on
                // the outer rim, the two spokes, and at the collapsed pole.
                let mut seed = nurbs_core::surface_edit::elevate(&panel,nurbs_core::surface::Axis::V,6)?;
                for row in &mut seed.control_points {
                    row[6] = center.to_vec();
                    for k in 0..3 {
                        if normal[k].abs() == 1. && (0..3).all(|j| j == k || normal[j] == 0.) {
                            row[4][k] = center[k];
                            row[5][k] = center[k];
                        }
                    }
                }
                for scale in [-1., -0.5, -0.25, -0.125, -0.0625, 0.0625, 0.125, 0.25, 0.5, 1.] {
                    let mut candidate = seed.clone();
                    for k in 0..3 {
                        candidate.control_points[3][3][k] += scale * runout_mm * normal[k];
                    }
                    let score = sampled_connector_curvature(&candidate)?;
                    if score < best {
                        panel = candidate;
                        best = score;
                    }
                }
            }
            if best > 10. {
                use nurbs_core::{surface::Axis, surface_edit::elevate};
                // Separate the two interior directions so an asymmetric
                // peak can move independently of the opposite spoke.
                let angular = elevate(&panel, Axis::U, 7)?;
                let mut seed = elevate(&angular, Axis::V, 7)?;
                for row in &mut seed.control_points {
                    row[7] = center.to_vec();
                    for k in 0..3 {
                        if normal[k].abs() == 1. && (0..3).all(|j| j == k || normal[j] == 0.) {
                            row[5][k] = center[k];
                            row[6][k] = center[k];
                        }
                    }
                }
                // Each free basis function vanishes to at least third order
                // on every boundary. Search relative to the last accepted net.
                for (u,v) in [(4,4),(3,4),(4,3),(3,3)] {
                    let base = seed.clone();
                    for scale in [-1., -0.25, 0.25, 1.] {
                        let mut candidate = base.clone();
                        for k in 0..3 {
                            candidate.control_points[u][v][k] += scale*runout_mm*normal[k];
                        }
                        let score = sampled_connector_curvature(&candidate)?;
                        if score < best {
                            best = score;
                            seed = candidate;
                            panel = seed.clone();
                        }
                    }
                }
            }
        }
        panel.validate()?;
        panels.push(panel);
    }
    Ok(panels)
}

// Proposal ranking only. A sampled objective cannot certify a finished body.
fn sampled_connector_curvature(panel: &nurbs_core::surface::Surface) -> Result<f64> {
    let mut evaluator = nurbs_core::surface::SurfaceEvaluator::new(panel)?;
    let mut peak = 0.0_f64;
    for u in 0..=32 {
        for v in 0..32 {
            let station = evaluator.evaluate(f64::from(u)/32., f64::from(v)/32.)?;
            let Some((gaussian,mean)) = station.curvatures() else { return Ok(f64::INFINITY) };
            let principal = mean.abs() + (mean*mean-gaussian).max(0.).sqrt();
            if !principal.is_finite() { return Ok(f64::INFINITY); }
            peak = peak.max(principal);
        }
    }
    Ok(peak)
}

/// Compare the actual outer edges of the saved center panels against the
/// original source faces and near strip sections throughout their domains.
pub fn inspect_convex_center_rim_g2(
    source: &crate::Model, shell: usize, vertex: usize, requests: &[super::EdgeRadius],
    runout_mm: f64, length_mm: f64, tolerances: [f64;3], tolerance_uv: f64,
    max_work: usize, max_cells: usize, panels: &[nurbs_core::surface::Surface],
) -> Result<Vec<nurbs_core::surface_g2_pcurves::Report>> {
    use nurbs_core::surface_g2_pcurves::{inspect,G2PcurveTolerance,PcurveSeam};
    let bounds = convex_center_bounds(source,shell,vertex,requests,runout_mm,length_mm,
        tolerances,tolerance_uv,max_work,max_cells)?;
    if bounds.len()!=panels.len() { return Err(refuse("Missing central panels")); }
    let base=Curve::from_polyline(vec![vec![0.,0.],vec![1.,0.]])?;
    let mut reports=Vec::new();
    for ((curve,surface,uv),panel) in bounds.iter().zip(panels) {
        reports.push(inspect(PcurveSeam {curve,pcurves:[uv,&base],surfaces:[surface,panel],reversed:[false;2]},
            G2PcurveTolerance {position:tolerances[0],normal:tolerances[1],curvature:tolerances[2]},
            max_cells / panels.len(),1_000_000 / panels.len() as u64)?);
    }
    Ok(reports)
}

fn convex_center_bounds(
    source: &crate::Model, shell: usize, vertex: usize, requests: &[super::EdgeRadius],
    runout_mm: f64, length_mm: f64, tolerances: [f64;3], tolerance_uv: f64,
    max_work: usize, max_cells: usize,
) -> Result<Vec<(Curve,nurbs_core::surface::Surface,Curve)>> {
    if !length_mm.is_finite() || length_mm <= 0. || !tolerance_uv.is_finite()
        || tolerance_uv <= 0. || !(6..=100000).contains(&max_cells) || requests.len()>8 {
        return Err(refuse("Invalid central graph dimensions or inspection limits"));
    }
    let (rim,strips,connectors) = convex_sections(source,shell,vertex,requests,runout_mm,
        tolerances,max_work,Some(length_mm))?;
    let supports = inspect_support_curves(source,connectors.iter().map(|c|(c.source_face,&c.curve)),
        tolerance_uv,max_cells)?;
    let mut owners = Vec::new();
    for (c,pc) in connectors.into_iter().zip(supports.pcurves) {
        owners.push((c.curve,source.faces[c.source_face].surface.clone(),pc));
    }
    for strip in strips {
        let c = strip.surface.iso(nurbs_core::surface::Axis::V,0.)?;
        owners.push((c,strip.surface,Curve::from_polyline(vec![vec![0.,0.],vec![1.,0.]])?));
    }
    let mut bounds = Vec::new();
    for edge in rim {
        let mut found = None;
        for (i,(c,_,_)) in owners.iter().enumerate() {
            let reversed = *c != edge;
            if (!reversed || c.reverse()? == edge) && found.replace((i,reversed)).is_some() {
                return Err(refuse("Ambiguous central boundary support"));
            }
        }
        let (i,rev) = found.ok_or_else(|| refuse("Missing central boundary support"))?;
        let (_,surface,pc) = owners.swap_remove(i);
        bounds.push((edge,surface,if rev {pc.reverse()?} else {pc}));
    }
    Ok(bounds)
}

// A polynomial quintic ruled strip has affine-in-v transverse derivatives.
// Enclose the convex hull of the two endpoint jets before computing |v|³/|v×a|.
fn strip_radius(surface: &nurbs_core::surface::Surface) -> Result<[f64;2]> {
    use nurbs_core::interval_eval::Interval as I;
    let mut jets = [[I::point(0.);3];2];
    for (order, result) in jets.iter_mut().enumerate() {
        let weights: &[f64] = if order==0 { &[1.,4.,6.,4.,1.] } else { &[1.,3.,3.,1.] };
        for k in 0..3 {
            let mut ends = [I::point(0.);2];
            for (j,sum) in ends.iter_mut().enumerate() {
                let p = |i:usize| I::point(surface.control_points[i][j][k]);
                for (i,&w) in weights.iter().enumerate() {
                    let mut delta = p(i+1).sub(p(i))?;
                    if order==1 { delta = p(i+2).sub(p(i+1))?.sub(delta)?; }
                    *sum = sum.add(delta.mul(I::point(w * if order==0 {5./16.} else {20./8.}))?)?;
                }
            }
            result[k]=I::new(ends[0].lo.min(ends[1].lo), ends[0].hi.max(ends[1].hi))?;
        }
    }
    let [v,a]=jets;
    let cross = |i:usize,j:usize| v[i].mul(a[j])?.sub(v[j].mul(a[i])?);
    let norm = |x:[I;3]| -> Result<I> {
        let mut sum=I::point(0.);
        for t in x { sum=sum.add(t.mul(t)?)?; }
        I::new(sum.lo.max(0.).sqrt().next_down().max(0.),sum.hi.sqrt().next_up())
    };
    let speed=norm(v)?;
    let turn=norm([cross(1,2)?,cross(2,0)?,cross(0,1)?])?;
    let radius=speed.mul(speed)?.mul(speed)?.div(turn)?;
    Ok([radius.lo,radius.hi])
}

fn connect_sections(
    cross_sections: &[Curve], faces: std::collections::BTreeMap<usize,Vec<(usize,usize)>>,
    tolerances: [f64;3], tangent_scale: f64,
) -> Result<(Vec<RimConnector>,Vec<Curve>)> {
    if faces.len() != cross_sections.len()
        || faces
            .values()
            .any(|ports| ports.len() != 2 || ports[0].0 == ports[1].0)
    {
        return Err(refuse(
            "Corner rim needs distinct pairwise support faces",
        ));
    }
    let mut connectors = Vec::new();
    for (face, ports) in faces {
        let [(a, ae), (b, be)] = [ports[0], ports[1]];
        let (p, ta) = endpoint(&cross_sections[a], ae)?;
        let (q, tb) = endpoint(&cross_sections[b], be)?;
        let h = p
            .iter()
            .zip(&q)
            .map(|(a, b)| (a - b) * (a - b))
            .sum::<f64>()
            .sqrt()
            * tangent_scale / 5.;
        if !h.is_finite() || h <= tolerances[0] {
            return Err(refuse("Corner connector has no resolved span"));
        }
        let shift = |p: &Vec<f64>, t: &Vec<f64>, scale: f64| {
            p.iter()
                .zip(t)
                .map(|(x, v)| x + scale * v)
                .collect::<Vec<_>>()
        };
        let curve = Curve {
            degree: 5,
            knots: [vec![0.; 6], vec![1.; 6]].concat(),
            control_points: vec![
                p.clone(),
                shift(&p, &ta, h),
                shift(&p, &ta, 2. * h),
                shift(&q, &tb, 2. * h),
                shift(&q, &tb, h),
                q.clone(),
            ],
            weights: vec![1.; 6],
            periodic: false,
        };
        let ep = |e| {
            if e == 0 {
                Endpoint::Start
            } else {
                Endpoint::End
            }
        };
        let tol = || Tolerances {
            position: tolerances[0],
            tangent: tolerances[1],
            curvature: tolerances[2],
        };
        let joins = [
            curve_join::inspect(&cross_sections[a], ep(ae), &curve, Endpoint::Start, tol())?,
            curve_join::inspect(&curve, Endpoint::End, &cross_sections[b], ep(be), tol())?,
        ];
        if joins.iter().any(|r| r.g2 != Decision::WithinTolerance) {
            return Err(refuse(&format!("Central rim endpoint G2 is unproven: ports={:?}, joins={:?}",
                [(a,ae),(b,be)],joins.iter().map(|r|(r.g0,r.g1,r.g2,r.curvature_error)).collect::<Vec<_>>())));
        }
        connectors.push(RimConnector {
            source_face: face,
            ports: [(a, ae), (b, be)],
            curve,
            joins,
        });
    }
    let mut ordered = vec![cross_sections[0].clone()];
    let mut current = (0, 1);
    let mut visited = std::collections::BTreeSet::new();
    for step in 0..cross_sections.len() {
        let found = connectors
            .iter()
            .enumerate()
            .filter_map(|(i, c)| {
                c.ports
                    .iter()
                    .position(|p| *p == current)
                    .map(|end| (i, end))
            })
            .collect::<Vec<_>>();
        if found.len() != 1 {
            return Err(refuse("Ambiguous rim port incidence"));
        }
        let (i, end) = found[0];
        if !visited.insert(i) {
            return Err(refuse("Rim closes before visiting all connectors"));
        }
        let connector = &connectors[i];
        ordered.push(if end == 0 {
            connector.curve.clone()
        } else {
            connector.curve.reverse()?
        });
        let next = connector.ports[1 - end];
        if step + 1 == cross_sections.len() {
            if next != (0, 0) {
                return Err(refuse("Rim does not close on its original start"));
            }
        } else {
            if next.0 == 0 {
                return Err(refuse("Premature rim closure"));
            }
            ordered.push(if next.1 == 0 {
                cross_sections[next.0].clone()
            } else {
                cross_sections[next.0].reverse()?
            });
            current = (next.0, 1 - next.1);
        }
    }
    for i in 0..ordered.len() {
        if ordered[i].control_points.last()
            != ordered[(i + 1) % ordered.len()].control_points.first()
        {
            return Err(refuse("Oriented rim lost literal endpoint closure"));
        }
    }
    Ok((connectors, ordered))
}

pub struct RimSupports {
    pub pcurves: Vec<Curve>,
    pub cells: usize,
    pub projection_evaluations: usize,
}
/// Fresh full-interval lift agreement and whole-curve membership in each
/// ORIGINAL trimmed support. Numerical projection alone never admits a rim.
pub fn inspect_rim_supports(
    source: &crate::Model,
    rim: &TrihedralRim,
    tolerance_uv: f64,
    max_cells: usize,
) -> Result<RimSupports> {
    source.validate()?;
    if rim.connectors.len() != 3
        || !tolerance_uv.is_finite()
        || tolerance_uv <= 0.
        || !(6..=100000).contains(&max_cells)
    {
        return Err(refuse(
            "Need three connectors and bounded support membership work",
        ));
    }
    inspect_support_curves(source, rim.connectors.iter().map(|c| (c.source_face, &c.curve)),
        tolerance_uv, max_cells)
}

/// Recompute both longitudinal rails from the stored strip and pull them
/// back onto its original incident trimmed faces, under one shared budget.
pub fn inspect_convex_strip_supports(
    source: &crate::Model, shell: usize, strips: &[ConvexEdgeStrip], tolerance_uv: f64, max_cells: usize,
) -> Result<RimSupports> {
    use std::collections::BTreeSet;
    if !(3..=16).contains(&strips.len()) || !(6..=100000).contains(&max_cells)
        || !tolerance_uv.is_finite() || tolerance_uv <= 0. {
        return Err(refuse("Invalid strip count or support inspection limits"));
    }
    let indices = source.1.edges.iter().enumerate().map(|(i,id)| (*id,i))
        .collect::<std::collections::BTreeMap<_,_>>();
    let requests = strips.iter().map(|strip| {
        Ok(super::EdgeRadius {edge:*indices.get(&strip.edge).ok_or_else(|| refuse("Missing strip edge"))?,
                              radius_mm:strip.prescribed_radius_mm})
    }).collect::<Result<Vec<_>>>()?;
    let plan = super::plan_radius_network(source,shell,&requests,1_000_000)?;
    let mut rails = Vec::new();
    for strip in strips {
        let original = plan.edges.iter().find(|e| e.identity == strip.edge)
            .ok_or_else(|| refuse("Strip outside shell"))?;
        if BTreeSet::from(strip.support_faces) != BTreeSet::from(original.support_identities) {
            return Err(refuse("Strip supports disagree with original edge incidence"));
        }
        for (side,id) in strip.support_faces.iter().enumerate() {
            let index = original.supports[usize::from(original.support_identities[1]==*id)];
            let curve = strip.surface.iso(nurbs_core::surface::Axis::U, side as f64)?;
            rails.push((index, curve));
        }
    }
    inspect_support_curves(source, rails.iter().map(|(f,c)| (*f,c)), tolerance_uv, max_cells)
}

/// Check the complete shape operator on both stored rails of every strip,
/// after verifying their positions and material membership on the source.
pub fn inspect_convex_strip_g2(
    source: &crate::Model, shell: usize, strips: &[ConvexEdgeStrip], tolerance_uv: f64,
    tolerances: [f64;3], max_cells: usize, max_exact: u64,
) -> Result<Vec<nurbs_core::surface_g2_pcurves::Report>> {
    use nurbs_core::surface_g2_pcurves::{self, G2PcurveTolerance, PcurveSeam};
    if tolerances.iter().any(|t| !t.is_finite() || *t <= 0.)
        || tolerances[0] > source.tolerance_mm || max_exact > 1_000_000 {
        return Err(refuse("Invalid lateral G2 tolerances or exact budget"));
    }
    let supports = inspect_convex_strip_supports(source,shell,strips,tolerance_uv,max_cells)?;
    let mut cells = supports.cells;
    let mut exact = 0;
    let mut reports = Vec::new();
    for (i, strip) in strips.iter().enumerate() {
        for (side, id) in strip.support_faces.iter().enumerate() {
            let index = source.1.faces.iter().position(|f| f == id)
                .ok_or_else(|| refuse("Missing original strip support"))?;
            let u = side as f64;
            let curve = strip.surface.iso(nurbs_core::surface::Axis::U, u)?;
            let uv = Curve::from_polyline(vec![vec![u,0.],vec![u,1.]])?;
            if cells >= max_cells { return Err(refuse("Lateral seam work exhausted")); }
            let report = surface_g2_pcurves::inspect(PcurveSeam {
                curve: &curve, pcurves: [&uv,&supports.pcurves[2*i+side]],
                surfaces: [&strip.surface,&source.faces[index].surface], reversed:[false;2],
            },G2PcurveTolerance {position:tolerances[0],normal:tolerances[1],curvature:tolerances[2]},
                max_cells-cells,max_exact-exact)?;
            cells += report.geometric.cells;
            exact += report.positions.exact_work;
            reports.push(report);
        }
    }
    Ok(reports)
}

fn inspect_support_curves<'a>(
    source: &crate::Model, curves: impl Iterator<Item=(usize,&'a Curve)>,
    tolerance_uv: f64, max_cells: usize,
) -> Result<RimSupports> {
    let mut result = RimSupports {
        pcurves: Vec::new(),
        cells: 0,
        projection_evaluations: 0,
    };
    for (face_index, curve) in curves {
        let face = source
            .faces
            .get(face_index)
            .ok_or_else(|| refuse("Missing original rim support"))?;
        let remaining = max_cells.saturating_sub(result.cells);
        if remaining < 2 {
            return Err(refuse("Rim support work exhausted"));
        }
        let projection = nurbs_core::curve_pullback::project(
            curve,
            &face.surface,
            nurbs_core::curve_pullback::Limits {
                tolerance: source.tolerance_mm / 2.,
                max_segments: 256,
                max_iterations: 32,
                agreement_cells: remaining / 2,
            },
        )?;
        result.cells += projection.agreement_cells;
        result.projection_evaluations += projection.evaluations;
        if !projection.within_tolerance {
            return Err(refuse("Original support lift agreement is unproven"));
        }
        let pc = projection
            .pcurve
            .ok_or_else(|| refuse("Missing certified support pcurve"))?;
        let domain =
            crate::face_domain::FaceDomain::new(source, face_index, tolerance_uv)?;
        let mut pending = vec![pc.domain()];
        while let Some(range) = pending.pop() {
            if result.cells >= max_cells {
                return Err(refuse("Rim membership work exhausted"));
            }
            result.cells += 1;
            let bounds = nurbs_core::interval_eval::evaluate_interval(
                &pc,
                nurbs_core::interval_eval::Interval::new(range[0], range[1])?,
            )?;
            if result.cells >= max_cells {
                return Err(refuse("No rim classification work remains"));
            }
            let classified = domain.classify(
                [[bounds[0].lo, bounds[0].hi], [bounds[1].lo, bounds[1].hi]],
                (max_cells - result.cells).min(4096),
            )?;
            result.cells += classified.cells;
            match classified.location {
                nurbs_core::trim_domain::Location::Inside => {}
                nurbs_core::trim_domain::Location::Outside => {
                    return Err(refuse("Connector leaves original support material"));
                }
                nurbs_core::trim_domain::Location::Unresolved => {
                    let middle = range[0] * 0.5 + range[1] * 0.5;
                    if !(range[0] < middle && middle < range[1]) {
                        return Err(refuse("Rim membership precision exhausted"));
                    }
                    pending.push([range[0], middle]);
                    pending.push([middle, range[1]]);
                }
            }
        }
        result.pcurves.push(pc);
    }
    Ok(result)
}
