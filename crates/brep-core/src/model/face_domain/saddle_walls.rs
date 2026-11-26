//! Cut a vertical wall by restricting a bilinear graph to its support plane.
use super::*;
use crate::closed_solid::{
    BooleanFaceSeedLimits, BooleanMaterialOp, BooleanSourceSide, QualifiedClosedSolid,
};
use num_rational::BigRational as Q;
use num_traits::ToPrimitive;

fn trace_plane(cap: &Surface, wall: &Surface) -> Result<([f64; 3], f64)> {
    let fail = || {
        Error::new(
            "BREP_FACE_CUT_UNPROVEN",
            "Wall section needs an exact bilinear graph trace",
        )
    };
    nurbs_core::surface_injectivity::affine_graph_frame(cap, [0, 1])?;
    if cap.degree_u != 1
        || cap.degree_v != 1
        || cap.control_points.len() != 2
        || cap.control_points[0].len() != 2
        || cap
            .weights
            .iter()
            .flatten()
            .any(|w| *w != cap.weights[0][0])
    {
        return Err(fail());
    }
    let q = |x: f64| Q::from_float(x).ok_or_else(fail);
    let binary = |q: &Q| {
        q.to_f64()
            .filter(|v| Q::from_float(*v).as_ref() == Some(q))
            .ok_or_else(fail)
    };
    let p = &cap.control_points;
    // The interpolation below uses x as the u clock and y as the v clock.
    // An invertible but sheared chart need not restrict to a straight line.
    if (0..2).any(|i| p[i][0][0] != p[i][1][0] || p[0][i][1] != p[1][i][1])
        || p[0][0][0] == p[1][0][0]
        || p[0][0][1] == p[0][1][1]
    {
        return Err(fail());
    }
    let extent = [0, 1].map(|k| [p[0][0][k], p[1][1][k]]);
    if !wall.control_points.iter().flatten().all(|p| {
        (0..2).all(|k| {
            let [a, b] = extent[k];
            a.min(b) <= p[k] && p[k] <= a.max(b)
        })
    }) {
        return Err(fail());
    }
    let k = (0..2)
        .find(|&k| {
            wall.control_points
                .iter()
                .flatten()
                .all(|p| p[k] == wall.control_points[0][0][k])
        })
        .ok_or_else(fail)?;
    let [a, b] = extent[k];
    let t = (q(wall.control_points[0][0][k])? - q(a)?) / (q(b)? - q(a)?);
    let height = |i: usize| -> Result<Q> {
        let (a, b) = if k == 0 {
            (&p[0][i], &p[1][i])
        } else {
            (&p[i][0], &p[i][1])
        };
        Ok(q(a[2])? + &t * (q(b[2])? - q(a[2])?))
    };
    let k = 1 - k;
    let [a, b] = extent[k];
    let z = height(0)?;
    let dz = &z - height(1)?;
    let span = q(b)? - q(a)?;
    let mut normal = [0.; 3];
    normal[k] = binary(&dz)?;
    normal[2] = binary(&span)?;
    Ok((normal, binary(&(span * z + dz * q(a)?))?))
}

pub fn sew_shared_graph_intersection(
    target: &QualifiedClosedSolid,
    opposing: &QualifiedClosedSolid,
    face: usize,
    ids: &[usize],
    cap: Model,
    opposite: Vec<Model>,
    tolerance: f64,
) -> Result<Model> {
    let mut patches = vec![cap];
    patches.extend(opposite);
    sew_graph_patches(
        target,
        opposing,
        face,
        ids,
        patches,
        tolerance,
        BooleanMaterialOp::Intersection,
        false,
    )
}

fn sew_graph_patches(
    target: &QualifiedClosedSolid,
    opposing: &QualifiedClosedSolid,
    face: usize,
    ids: &[usize],
    mut patches: Vec<Model>,
    tolerance: f64,
    op: BooleanMaterialOp,
    swapped: bool,
) -> Result<Model> {
    let rays = [[0., 0., 1.], [1., 0.317, 0.173], [0.239, 1., 0.419]];
    let solids = [target, opposing];
    for [a, b] in crate::mixed_root_model::MixedBrep::contact_candidates(solids, 4096)? {
        if a != face {
            return Err(Error::new(
                "BREP_FACE_CUT_UNPROVEN",
                "Additional target carrier requires a joint section",
            ));
        }
        if ids.contains(&b) {
            continue;
        }
        let wall = &opposing.model().faces[b].surface;
        let plane = trace_plane(&target.model().faces[a].surface, wall)?;
        let arrangement =
            ruled_face_plane_arrangement(opposing.model(), b, &[plane], 100_000, tolerance)?
                .ok_or_else(|| {
                    Error::new(
                        "BREP_FACE_CUT_UNPROVEN",
                        "Missing bounded saddle wall arrangement",
                    )
                })?;
        patches.extend(arrangement.boolean_sheets(
            target,
            op,
            if swapped {
                BooleanSourceSide::First
            } else {
                BooleanSourceSide::Second
            },
            &rays,
            BooleanFaceSeedLimits::default(),
            tolerance,
            opposing.model().tolerance_mm,
        )?);
    }
    patches.extend(crate::mixed_root_model::MixedBrep::uncut_boolean_patches(
        if swapped { [opposing, target] } else { solids },
        op,
        &rays,
        4096,
        Default::default(),
        4096,
    )?);
    crate::shell_thickness::contact_pair::cap::sewing::sew_material_sheets(
        &patches.iter().collect::<Vec<_>>(),
        Default::default(),
    )
}

/// Discover, trim and sew both sides using the original qualified operands.
pub(crate) fn boolean_shared_graphs(
    target: &QualifiedClosedSolid,
    other: &QualifiedClosedSolid,
    id: usize,
    ids: &[usize],
    tolerance: f64,
    op: BooleanMaterialOp,
    swapped: bool,
) -> Result<Model> {
    use crate::closed_solid::BooleanFaceDisposition;
    let cycles = shared_singular_face_cycles(target.model(), id, other.model(), ids, tolerance)?;
    let directions = [[0., 0., 1.], [1., 0.317, 0.173], [0.239, 1., 0.419]];
    let decisions = other.projected_plane_sector_dispositions(
        target,
        id,
        &cycles,
        [0, 1],
        op,
        if swapped {
            BooleanSourceSide::Second
        } else {
            BooleanSourceSide::First
        },
        &directions,
        Default::default(),
    )?;
    let mut patches = Vec::new();
    for wanted in [
        BooleanFaceDisposition::Keep,
        BooleanFaceDisposition::Reverse,
    ] {
        let selected: Vec<_> = decisions.iter().map(|d| *d == wanted).collect();
        if selected.contains(&true) {
            let mut cap =
                projected_graph_sector_sheet(target.model(), id, &cycles, &selected, 1_000_000)?;
            if wanted == BooleanFaceDisposition::Reverse {
                for u in cap.shells.iter_mut().flat_map(|s| &mut s.faces) {
                    u.reversed = !u.reversed;
                }
            }
            patches.push(cap);
        }
        if op == BooleanMaterialOp::Intersection && wanted == BooleanFaceDisposition::Reverse {
            continue;
        }
        for &j in ids {
            let side = if swapped {
                BooleanSourceSide::First
            } else {
                BooleanSourceSide::Second
            };
            let sheet = opposing_section_sheet(other, j, target, id, tolerance, op, side, wanted)?;
            if !sheet.faces.is_empty() {
                patches.push(sheet);
            }
        }
    }
    sew_graph_patches(target, other, id, ids, patches, tolerance, op, swapped)
}

/// Match a complete original surface section to actual shared edges after sewing.
pub(crate) fn shared_graph_edge_owners<'a>(
    sewn: &Model,
    cap: &Surface,
    graphs: impl Iterator<Item = &'a Surface>,
    max_cells: usize,
) -> Result<std::collections::BTreeMap<[usize; 2], Vec<usize>>> {
    use nurbs_core::ss_intersection as ss;
    let (projected_cap, _) = projected_graph_carrier(cap)?;
    let mut owners = std::collections::BTreeMap::new();
    for graph in graphs {
        let pair = ss::FiberSources::new(graph, cap)?;
        let coverage = ss::discover_stratified_ss_coverage(&pair, Default::default(), 64)?;
        let [
            ss::SsCoveragePart::CurvedDiameterSection {
                ideal,
                graph: network,
                ..
            },
        ] = coverage.as_slice()
        else {
            return Err(Error::new(
                "BREP_FACE_CUT_UNPROVEN",
                "Missing full original graph section",
            ));
        };
        let mut arcs = Vec::new();
        let mut remaining = 1_000_000;
        for uv in network.projected_pcurves(ideal, 1, [0, 1])? {
            let lift = nurbs_core::editing::exact_projective::lift_pcurve_to_surface(
                &projected_cap,
                &uv,
                remaining,
            )?;
            remaining -= lift.work_used;
            arcs.extend(
                lift.pieces.ok_or_else(|| {
                    Error::new("BREP_FACE_CUT_UNPROVEN", "Incomplete section lift")
                })?,
            );
        }
        let rim_edges = |id: usize| {
            let face = &sewn.faces[id];
            std::iter::once(face.outer).chain(face.holes.iter().copied())
                .flat_map(|wire| sewn.loops[wire].coedges.iter().map(|co| co.edge))
                .collect::<std::collections::BTreeSet<_>>()
        };
        let mut pairs = Vec::new();
        for shell in &sewn.shells {
            for a in shell
                .faces
                .iter()
                .filter(|u| sewn.faces[u.face].surface == projected_cap)
            {
                for b in shell
                    .faces
                    .iter()
                    .filter(|u| sewn.faces[u.face].surface == *graph)
                {
                    // Pairs without a sewn edge remain subject to the independent
                    // contact census. Only arc owners participate in this binding.
                    if !rim_edges(a.face).is_disjoint(&rim_edges(b.face)) {
                        pairs.push([a.face, b.face]);
                    }
                }
            }
        }
        let matches = crate::shared_boundary::section_edges_by_face_pair(
            sewn,
            &pairs,
            &arcs,
            [0, 1],
            max_cells,
        )?
        .ok_or_else(|| {
            Error::new(
                "BREP_FACE_CUT_UNPROVEN",
                "Sewn edge ownership does not cover the original graph section",
            )
        })?;
        for (mut faces, edges) in pairs.into_iter().zip(matches) {
            faces.sort_unstable();
            owners.insert(faces, edges);
        }
    }
    Ok(owners)
}

/// On an injective vertical wall the restriction of the graph equation is
/// a nonconstant linear functional. Its extrema on a valid bounded trim
/// occur on the rims. The caller has already proved trim/world agreement.
pub(crate) fn wall_graph_boundary_contact(model: &Model, faces: [usize; 2]) -> bool {
    use num_traits::{Signed, Zero};
    for [wall, cap] in [faces, [faces[1], faces[0]]] {
        let Ok((n, d)) = trace_plane(&model.faces[cap].surface, &model.faces[wall].surface) else {
            continue;
        };
        let rims = |id: usize| {
            let f = &model.faces[id];
            std::iter::once(f.outer)
                .chain(f.holes.iter().copied())
                .flat_map(|k| &model.loops[k].coedges)
                .collect::<Vec<_>>()
        };
        let other = rims(cap);
        let rims = rims(wall);
        let height = |p: &[f64]| {
            (0..3).fold(-Q::from_float(d).unwrap(), |v, k| {
                v + Q::from_float(n[k]).unwrap() * Q::from_float(p[k]).unwrap()
            })
        };
        for sign in [1, -1] {
            if rims.iter().all(|co| {
                if co.trim().is_some() || co.edge_interval().is_some() {
                    return false;
                }
                let e = &model.edges[co.edge];
                let c = &e.curve;
                if c.periodic
                    || c.degree > 32
                    || c.control_points.len() != c.degree + 1
                    || c.weights.iter().any(|w| *w <= 0.)
                    || !c.knots[..=c.degree].iter().all(|k| *k == c.knots[0])
                    || !c.knots[c.degree + 1..]
                        .iter()
                        .all(|k| *k == c.knots[c.degree + 1])
                {
                    return false;
                }
                let mut h: Vec<_> = c
                    .control_points
                    .iter()
                    .zip(&c.weights)
                    .map(|(p, w)| {
                        height(p) * Q::from_float(*w).unwrap() * Q::from_integer(sign.into())
                    })
                    .collect();
                if h.iter().all(Zero::is_zero) {
                    return other.iter().any(|o| {
                        o.edge == co.edge && o.trim().is_none() && o.edge_interval().is_none()
                    });
                }
                if [0, c.degree].into_iter().zip(e.vertices).any(|(k, v)| {
                    h[k].is_zero()
                        && !other.iter().any(|o| {
                            o.trim().is_none()
                                && o.edge_interval().is_none()
                                && model.edges[o.edge].vertices.contains(&v)
                        })
                }) {
                    return false;
                }
                if h.iter().all(|v| !v.is_negative()) {
                    return true;
                }
                // Exact midpoint subdivision: each de Casteljau row shares
                // a positive denominator, irrelevant for the sign test.
                while h.len() > 1 {
                    if h.first().unwrap().is_negative() || h.last().unwrap().is_negative() {
                        return false;
                    }
                    h = h.windows(2).map(|v| &v[0] + &v[1]).collect();
                }
                h[0].is_positive()
            }) {
                return true;
            }
        }
    }
    false
}
