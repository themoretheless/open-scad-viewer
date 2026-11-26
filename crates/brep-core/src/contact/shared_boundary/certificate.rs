use super::*;

#[derive(Clone, Debug)]
pub struct Certificate {
    pub edge: usize,
    pub planar_face: usize,
    pub sided_face: usize,
}
pub(crate) fn orient(points: &[&[f64]], projection: Option<[usize; 2]>) -> Option<Sign> {
    let values = points
        .iter()
        .flat_map(|p| p.iter().map(|x| AuthoredScalar::Binary64Bits(x.to_bits())))
        .collect();
    let source = SourceArena::authored("shared-boundary-control-net", 1, values).ok()?;
    let tolerance = ToleranceContext::default_valid();
    let mut ctx = PredicateContext::new(&source, &tolerance, Limits::default(), None);
    let outcome = if let Some(axes) = projection {
        let p = |i: usize| axes.map(|k| source.leaf(3 * i + k).unwrap());
        cad_predicates::orient2d(&mut ctx, p(0), p(1), p(2))
            .ok()?
            .outcome
    } else {
        let p = |i: usize| [0, 1, 2].map(|k| source.leaf(3 * i + k).unwrap());
        cad_predicates::orient3d(&mut ctx, p(0), p(1), p(2), p(3))
            .ok()?
            .outcome
    };
    match outcome {
        Outcome::Sign(s) => Some(s),
        _ => None,
    }
}
pub(super) fn clamped(k: &[f64], p: usize, n: usize) -> bool {
    k.len() == n + p + 1
        && k[..=p].iter().all(|x| *x == k[p])
        && k[n..].iter().all(|x| *x == k[n])
        && k[p] < k[n]
}
fn bezier(c: &Curve) -> bool {
    c.control_points.len() == c.degree + 1 && clamped(&c.knots, c.degree, c.control_points.len())
}
fn same_boundary(s: &Surface, axis: usize, row: usize, edge: &Curve, reverse: bool) -> bool {
    let count = if axis == 0 {
        s.control_points[0].len()
    } else {
        s.control_points.len()
    };
    let control = |i: usize| {
        let (u, v) = if axis == 0 { (row, i) } else { (i, row) };
        [
            s.control_points[u][v][0],
            s.control_points[u][v][1],
            s.control_points[u][v][2],
            s.weights[u][v],
        ]
    };
    let other = |i: usize| {
        let k = if reverse {
            edge.control_points.len() - 1 - i
        } else {
            i
        };
        [
            edge.control_points[k][0],
            edge.control_points[k][1],
            edge.control_points[k][2],
            edge.weights[k],
        ]
    };
    equal_bezier_poles(count, control, edge.control_points.len(), other)
}

fn equal_bezier_poles(count: usize, control: impl Fn(usize) -> [f64;4],
    other_count: usize, other: impl Fn(usize) -> [f64;4]) -> bool {
    if count == other_count && (0..count).all(|i| control(i) == other(i)) {
        return true;
    }
    if count > 33 || other_count > 33 {
        return false;
    }
    let values = (0..count)
        .map(control)
        .chain((0..other_count).map(other))
        .flatten()
        .map(|x| AuthoredScalar::Binary64Bits(x.to_bits()))
        .collect();
    let Ok(source) = SourceArena::authored("shared-boundary-bezier-identity", 1, values) else {
        return false;
    };
    let refs = |start: usize, n: usize| {
        (start..start + n)
            .map(|i| std::array::from_fn(|k| source.leaf(4 * i + k).unwrap()))
            .collect::<Vec<_>>()
    };
    let tolerance = ToleranceContext::default_valid();
    let mut ctx = PredicateContext::new(&source, &tolerance, Limits::default(), None);
    cad_predicates::rational_bezier_identity(
        &mut ctx,
        &refs(0, count),
        &refs(count, other_count),
    )
    .is_ok_and(|r| r.outcome == cad_predicates::BezierIdentity::Equal)
}

/// Match complete spatial section arcs bijectively to the shared edges of
/// the supplied face pairs. Each result is (edge index, reversed arc clock).
/// This verifies the represented arcs; completeness of the source section
/// must be established separately.
pub fn match_section_edges(
    model: &Model, pairs: &[[usize;2]], arcs: &[Curve],
) -> crate::Result<Option<Vec<(usize,bool)>>> {
    use std::collections::BTreeSet;
    model.validate()?;
    let mut shared = BTreeSet::new();
    for &[a,b] in pairs {
        if a == b || a >= model.faces.len() || b >= model.faces.len() {
            return Err(crate::Error::new("BREP_INVALID_INPUT", "Invalid section face pair"));
        }
        let edges = |id: usize| {
            let f = &model.faces[id];
            std::iter::once(f.outer).chain(f.holes.iter().copied())
                .flat_map(|w| &model.loops[w].coedges)
                .filter(|c| c.trim().is_none() && c.edge_interval().is_none())
                .map(|c| c.edge).collect::<BTreeSet<_>>()
        };
        shared.extend(edges(a).intersection(&edges(b)).copied());
    }
    if shared.len() != arcs.len() { return Ok(None); }
    let mut result = Vec::with_capacity(arcs.len());
    let pole = |c: &Curve, i: usize| {
        let p = &c.control_points[i];
        [p[0],p[1],p[2],c.weights[i]]
    };
    for arc in arcs {
        arc.validate()?;
        if arc.periodic || !bezier(arc) || arc.control_points[0].len() != 3 { return Ok(None); }
        let mut found = None;
        for &id in &shared {
            let edge = &model.edges[id].curve;
            if edge.periodic || !bezier(edge) { continue; }
            for reverse in [false,true] {
                let index = |i| if reverse { edge.degree-i } else { i };
                if arc.control_points[0] != edge.control_points[index(0)]
                    || arc.control_points[arc.degree] != edge.control_points[index(edge.degree)] { continue; }
                if equal_bezier_poles(arc.degree+1, |i| pole(arc,i), edge.degree+1,
                    |i| pole(edge,index(i))) && found.replace((id,reverse)).is_some() {
                    return Ok(None);
                }
            }
        }
        let Some(mate) = found else { return Ok(None); };
        shared.remove(&mate.0);
        result.push(mate);
    }
    Ok(Some(result))
}

/// Bound the intersection of each face pair with a supplied complete section.
/// Every arc must be owned by one pair. For all other pairs, exclude that
/// arc via the projected cap domains, allowing only projected endpoints of
/// their own edges. Requires independently proved edge lifts and section coverage.
pub fn section_edges_by_face_pair(
    model: &Model, pairs: &[[usize; 2]], arcs: &[Curve], axes: [usize; 2], max_cells: usize,
) -> crate::Result<Option<Vec<Vec<usize>>>> {
    if axes[0] >= 3 || axes[1] >= 3 || axes[0] == axes[1] {
        return Err(crate::Error::new("BREP_INVALID_INPUT", "Invalid section projection axes"));
    }
    let Some(matches) = match_section_edges(model, pairs, arcs)? else { return Ok(None); };
    let owns = |face: usize, edge: usize| {
        let face = &model.faces[face];
        std::iter::once(face.outer).chain(face.holes.iter().copied())
            .any(|wire| model.loops[wire].coedges.iter().any(|c| c.edge == edge
                && c.trim().is_none() && c.edge_interval().is_none()))
    };
    let mut edges = vec![Vec::new(); pairs.len()];
    for (edge, _) in matches {
        let mut owners = pairs.iter().enumerate().filter(|(_, [a,b])| owns(*a,edge) && owns(*b,edge));
        let Some((owner,_)) = owners.next() else { return Ok(None); };
        if owners.next().is_some() { return Ok(None); }
        edges[owner].push(edge);
    }
    for (i, pair) in pairs.iter().enumerate() {
        if edges[i].is_empty() { return Ok(None); }
        for (j, other) in pairs.iter().enumerate() {
            if j <= i { continue; }
            // Either support can separate the two arc owners. In a subtraction
            // both graph regions can bound holes on the very same cap.
            let mut separated = None;
            for k in 0..2 {
                if pair[k] == other[k] { continue; }
                if let Some(points) = crate::face_contacts::endpoint_contact_projection(
                    model, [pair[k], other[k]], axes, max_cells,
                )? {
                    separated = Some(points);
                    break;
                }
            }
            let Some(points) = separated else { return Ok(None); };
            // Each separating projection has a proved affine inverse. At a common
            // projected point an owned edge endpoint fixes that cap's unique
            // world point, including the omitted coordinate.
            for point in points {
                for group in [&edges[i], &edges[j]] {
                    if !group.iter().any(|&id| {
                        let c = &model.edges[id].curve;
                        [0,c.degree].iter().any(|&k| axes.map(|a| c.control_points[k][a]) == point)
                    }) { return Ok(None); }
                }
            }
        }
    }
    Ok(Some(edges))
}

/// Identify a complete natural boundary traversed by a straight pcurve and
/// verify that its rational Bezier image equals the shared authored edge.
pub(crate) fn boundary(s: &Surface, p: &Curve, edge: &Curve) -> Option<(usize, usize)> {
    if p.degree != 1 || !bezier(p) || !bezier(edge) || p.control_points.iter().any(|p| p.len() != 2)
    {
        return None;
    }
    let sizes = [s.control_points.len(), s.control_points[0].len()];
    let degrees = [s.degree_u, s.degree_v];
    let knots = [&s.knots_u, &s.knots_v];
    for axis in 0..2 {
        for end in 0..2 {
            if !clamped(knots[axis], degrees[axis], sizes[axis]) {
                continue;
            }
            let fixed = knots[axis][if end == 0 { degrees[axis] } else { sizes[axis] }];
            let free = 1 - axis;
            let range = [knots[free][degrees[free]], knots[free][sizes[free]]];
            let points = &p.control_points;
            if points[0][axis] != fixed
                || points[1][axis] != fixed
                || !((points[0][free] == range[0] && points[1][free] == range[1])
                    || (points[0][free] == range[1] && points[1][free] == range[0]))
            {
                continue;
            }
            if sizes[free] != degrees[free] + 1 || !clamped(knots[free], degrees[free], sizes[free])
            {
                continue;
            }
            let row = if end == 0 { 0 } else { sizes[axis] - 1 };
            for reverse in [false, true] {
                let matches = same_boundary(s, axis, row, edge, reverse);
                if matches {
                    return Some((axis, row));
                }
            }
        }
    }
    None
}
// Zero controls off the owned boundary need not be reachable surface points.
// Positive single-Bezier bases restrict support-plane contact to complete
// zero natural edges and zero corners. Extra collapsed edges are allowed only
// when all their controls equal an endpoint of the owned boundary curve.
pub(super) fn bezier_plane_edge_only(
    s: &Surface,
    plane: [&[f64]; 3],
    boundary: (usize, usize),
) -> bool {
    let sizes = [s.control_points.len(), s.control_points[0].len()];
    let degrees = [s.degree_u, s.degree_v];
    let knots = [&s.knots_u, &s.knots_v];
    if (0..2).any(|k| {
        degrees[k] == 0 || sizes[k] != degrees[k] + 1 || !clamped(knots[k], degrees[k], sizes[k])
    }) {
        return false;
    }
    let at = |fixed: usize, free: usize| {
        if boundary.0 == 0 {
            &s.control_points[fixed][free]
        } else {
            &s.control_points[free][fixed]
        }
    };
    let endpoints = [at(boundary.1, 0), at(boundary.1, sizes[1 - boundary.0] - 1)];
    let zero = |p: &[f64]| orient(&[plane[0], plane[1], plane[2], p], None) == Some(Sign::Zero);
    for u in [0, sizes[0] - 1] {
        for v in [0, sizes[1] - 1] {
            if [u, v][boundary.0] != boundary.1
                && zero(&s.control_points[u][v])
                && !endpoints.contains(&&s.control_points[u][v])
            {
                return false;
            }
        }
    }
    for axis in 0..2 {
        for fixed in [0, sizes[axis] - 1] {
            if axis == boundary.0 && fixed == boundary.1 {
                continue;
            }
            let controls = (0..sizes[1 - axis])
                .map(|free| {
                    if axis == 0 {
                        &s.control_points[fixed][free]
                    } else {
                        &s.control_points[free][fixed]
                    }
                })
                .collect::<Vec<_>>();
            if controls.iter().all(|p| zero(p))
                && !endpoints
                    .iter()
                    .any(|endpoint| controls.iter().all(|p| *p == *endpoint))
            {
                return false;
            }
        }
    }
    true
}

pub(super) fn sided(first: &Surface, second: &Surface, boundary: (usize, usize)) -> bool {
    let points: Vec<_> = second
        .control_points
        .iter()
        .flatten()
        .map(|p| p.as_slice())
        .collect();
    let p0 = points[0];
    let Some(p1) = points.iter().copied().find(|p| *p != p0) else {
        return false;
    };
    let Some(p2) = points.iter().copied().find(|p| {
        [[0, 1], [0, 2], [1, 2]].iter().any(|&axes| {
            matches!(
                orient(&[p0, p1, p], Some(axes)),
                Some(Sign::Positive | Sign::Negative)
            )
        })
    }) else {
        return false;
    };
    if !points
        .iter()
        .all(|p| orient(&[p0, p1, p2, p], None) == Some(Sign::Zero))
    {
        return false;
    }
    let mut side = None;
    for (u, row) in first.control_points.iter().enumerate() {
        for (v, p) in row.iter().enumerate() {
            let s = orient(&[p0, p1, p2, p], None);
            if [u, v][boundary.0] == boundary.1 {
                if s != Some(Sign::Zero) {
                    return false;
                }
            } else {
                if s==Some(Sign::Zero){continue;}
                if !matches!(s, Some(Sign::Positive | Sign::Negative)) {return false;}
                if side.is_some() && side != s {
                    return false;
                }
                side = s;
            }
        }
    }
    let size=[first.control_points.len(),first.control_points[0].len()][boundary.0];
    let opposite=if boundary.1==0{size-1}else{0};
    let mut zeros=false;
    for (u,row) in first.control_points.iter().enumerate(){for (v,p) in row.iter().enumerate(){
        if [u,v][boundary.0]==boundary.1{continue;}
        if orient(&[p0,p1,p2,p],None)==Some(Sign::Zero){zeros=true;if [u,v][boundary.0]==opposite{return side.is_some()&&bezier_plane_edge_only(first,[p0,p1,p2],boundary);}}
    }}
    if zeros&&size!=[first.degree_u,first.degree_v][boundary.0]+1{return false;}
    side.is_some()
}
/// Validate the diagnostic input and try the sufficient shared-edge criterion.
/// None means unproven, never an intersection or validity conclusion.
pub fn inspect_pair(model: &Model, faces: [usize; 2]) -> crate::Result<Option<Certificate>> {
    model.validate_boundary_diagnostic_inputs()?;
    if faces[0] == faces[1] || faces.iter().any(|&f| f >= model.faces.len()) {
        return Err(crate::Error::new(
            "BREP_BOUNDARY_INPUT",
            "Choose two distinct existing faces",
        ));
    }
    Ok(certify(model, faces))
}

/// Returns no certificate on insufficient precision, periodic charts, oversized
/// nets, unsupported boundary representations or additional plane contacts.
/// Callers must structurally validate the model first.
pub(crate) fn certify(model: &Model, faces: [usize; 2]) -> Option<Certificate> {
    let a = model.faces.get(faces[0])?;
    let b = model.faces.get(faces[1])?;
    for s in [&a.surface, &b.surface] {
        if s.periodic_u
            || s.periodic_v
            || s.control_points
                .len()
                .checked_mul(s.control_points[0].len())?
                > 4096
        {
            return None;
        }
    }
    let uses = |f: &crate::Face| {
        std::iter::once(f.outer)
            .chain(f.holes.iter().copied())
            .flat_map(|l| model.loops[l].coedges.iter())
            .collect::<Vec<_>>()
    };
    for ca in uses(a) {
        for cb in uses(b) {
            if ca.edge != cb.edge {
                continue;
            }
            let edge = &model.edges[ca.edge].curve;
            for (first, second, first_use, second_use, fi, si) in [
                (&a.surface, &b.surface, ca, cb, faces[0], faces[1]),
                (&b.surface, &a.surface, cb, ca, faces[1], faces[0]),
            ] {
                let Some(bound) = boundary(first, &first_use.pcurve, edge) else {
                    continue;
                };
                if !sided(first, second, bound) {
                    continue;
                }
                // The planar face may have a curved trim rather than a natural
                // rectangle side. Prove its complete lift exactly; proximity
                // or a shared topological index cannot establish this boundary.
                let exact = boundary(second, &second_use.pcurve, edge).is_some()
                    || nurbs_core::curve_surface_agreement::verify_exact(
                        edge,
                        &second_use.pcurve,
                        second,
                        second_use.reversed,
                        32768,
                    )
                    .ok()
                    .flatten()
                    .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal);
                if exact {
                    return Some(Certificate {
                        edge: ca.edge,
                        sided_face: fi,
                        planar_face: si,
                    });
                }
            }
        }
    }
    None
}
/// Restrict contact to a subdivided natural row after joint exact lift and
/// trim admission. The opposite face must own every edge covering the row.
pub(crate) fn certify_partitioned_planar_row(
    model: &Model, faces: [usize; 2],
) -> Option<crate::boundary_hull_contact::Certificate> {
    let uses = |face: usize| {
        let face = &model.faces[face];
        std::iter::once(face.outer).chain(face.holes.iter().copied())
            .flat_map(|wire| &model.loops[wire].coedges)
            .collect::<Vec<_>>()
    };
    for side in 0..2 {
        let [sided_face, planar_face] = [faces[side], faces[1 - side]];
        let first = &model.faces[sided_face].surface;
        let second = &model.faces[planar_face].surface;
        if [first, second].into_iter().any(|surface| {
            surface.periodic_u || surface.periodic_v
                || surface.control_points.len() * surface.control_points[0].len() > 4096
        }) {
            continue;
        }
        let owned = uses(sided_face);
        let shared: std::collections::BTreeSet<_> = uses(planar_face).into_iter()
            .filter(|coedge| coedge.trim().is_none()).map(|coedge| coedge.edge).collect();
        let sizes = [first.control_points.len(), first.control_points[0].len()];
        let degrees = [first.degree_u, first.degree_v];
        let knots = [&first.knots_u, &first.knots_v];
        for axis in 0..2 {
            if !clamped(knots[axis], degrees[axis], sizes[axis]) {
                continue;
            }
            let free = 1 - axis;
            let range = [knots[free][degrees[free]], knots[free][sizes[free]]];
            for (fixed, row) in [
                (knots[axis][degrees[axis]], 0),
                (knots[axis][sizes[axis]], sizes[axis] - 1),
            ] {
                let mut pieces = Vec::new();
                for coedge in &owned {
                    if coedge.trim().is_some() || !shared.contains(&coedge.edge)
                        || model.edges[coedge.edge].degenerate
                        || coedge.pcurve.degree != 1 || !bezier(&coedge.pcurve)
                    {
                        continue;
                    }
                    let points = &coedge.pcurve.control_points;
                    if points[0][axis] == fixed && points[1][axis] == fixed {
                        let mut interval = [points[0][free], points[1][free]];
                        interval.sort_by(f64::total_cmp);
                        if interval[0] < interval[1] {
                            pieces.push((interval, coedge.edge));
                        }
                    }
                }
                if pieces.is_empty() {
                    continue;
                }
                pieces.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
                let start = pieces[0].0[0];
                let mut cursor = start;
                if !pieces.iter().all(|([lo, hi], _)| {
                    let follows = *lo == cursor;
                    cursor = *hi;
                    follows
                }) || !sided(first, second, (axis, row))
                {
                    continue;
                }
                if [start, cursor] != range {
                    // A compact trimmed region can meet the extremal parameter
                    // line only on its boundary. On that line a positive-weight
                    // spline uses only poles on the line. Bound those poles for
                    // every outer/hole use, including neighbouring endpoints.
                    let lower = row == 0;
                    if owned.iter().any(|c| c.pcurve.control_points.iter().any(|p| {
                        (if lower { p[axis] < fixed } else { p[axis] > fixed })
                            || (p[axis] == fixed && !(start..=cursor).contains(&p[free]))
                    })) {
                        continue;
                    }
                }
                let edges: Vec<_> = pieces.into_iter().map(|(_, edge)| edge).collect();
                let mut enclosure = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
                for &edge in &edges {
                    for point in &model.edges[edge].curve.control_points {
                        for (range, &value) in enclosure.iter_mut().zip(point) {
                            range[0] = range[0].min(value);
                            range[1] = range[1].max(value);
                        }
                    }
                }
                return Some(crate::boundary_hull_contact::Certificate {
                    faces, contact_enclosure: enclosure, edges,
                    vertex: None, joined_proof: None, polar_join: None, source_join: None,
                });
            }
        }
    }
    None
}

#[derive(Clone, Debug)]
pub struct OppositeSidesCertificate {
    pub edge: usize,
    pub faces: [usize; 2],
}
/// A positive result proves that the two authored face images meet only along
/// the identified shared edge. It does not assert either face is injective.
pub fn inspect_opposite_pair(
    model: &Model,
    faces: [usize; 2],
) -> crate::Result<Option<OppositeSidesCertificate>> {
    model.validate_boundary_diagnostic_inputs()?;
    if faces[0] == faces[1] || faces.iter().any(|&f| f >= model.faces.len()) {
        return Err(crate::Error::new(
            "BREP_BOUNDARY_INPUT",
            "Choose two distinct existing faces",
        ));
    }
    certify_opposite(model, faces)
}

pub(crate) fn certify_opposite_with_budget(
    model: &Model,
    faces: [usize; 2],
    max_cells: usize,
) -> (Option<OppositeSidesCertificate>, usize) {
    let mut used = 0;
    let a = &model.faces[faces[0]];
    let b = &model.faces[faces[1]];
    let uses = |face: &crate::Face| {
        std::iter::once(face.outer)
            .chain(face.holes.iter().copied())
            .flat_map(|l| model.loops[l].coedges.iter())
            .collect::<Vec<_>>()
    };
    let others = uses(b);
    for ca in uses(a) {
        for cb in others.iter().filter(|c| c.edge == ca.edge) {
            if max_cells.saturating_sub(used) < 6 {
                return (None, used);
            }
            if let Some(report) = curved_natural_boundary_report(
                &a.surface,
                &b.surface,
                &ca.pcurve,
                &cb.pcurve,
                &model.edges[ca.edge].curve,
                max_cells - used,
            ) {
                used += report.spans;
                if report.proven {
                    return (
                        Some(OppositeSidesCertificate {
                            edge: ca.edge,
                            faces,
                        }),
                        used,
                    );
                }
            }
        }
    }
    (None, used)
}

fn curved_natural_boundary_report(
    a: &Surface,
    b: &Surface,
    pa: &Curve,
    pb: &Curve,
    edge: &Curve,
    max_cells: usize,
) -> Option<nurbs_core::analysis::surface_injectivity::Report> {
    let (Some(ba), Some(bb)) = (boundary(a, pa, edge), boundary(b, pb, edge)) else {
        return None;
    };
    // Pure control-net permutation preserves the original rational image.
    // It permits the same proof for station (V) and profile (U) boundaries,
    // including a pair whose natural axes differ; no fitting is performed.
    let transposed_a;
    let transposed_b;
    let a = if ba.0 == 1 {
        let Ok(s) = nurbs_core::surface_edit::transpose(a) else {
            return None;
        };
        transposed_a = s;
        &transposed_a
    } else {
        a
    };
    let b = if bb.0 == 1 {
        let Ok(s) = nurbs_core::surface_edit::transpose(b) else {
            return None;
        };
        transposed_b = s;
        &transposed_b
    } else {
        b
    };
    nurbs_core::analysis::surface_injectivity::certify_shared_natural_boundary(
        a,
        b,
        [ba.1 != 0, bb.1 != 0],
        max_cells,
    )
    .ok()
}
