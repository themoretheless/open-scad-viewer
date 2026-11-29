use super::*;

fn roundoff_equal(a: f64, b: f64) -> bool {
    roundoff_equal_at(a, b, a.abs().max(b.abs()))
}
/// Roundoff-level equality where the error budget follows `scale`, the
/// magnitude of the quantities the compared values were derived from.
fn roundoff_equal_at(a: f64, b: f64, scale: f64) -> bool {
    (a - b).abs() <= 32. * f64::EPSILON * scale.max(1.)
}
fn same_curve(a: &Curve, b: &Curve) -> bool {
    let a = normalized(a);
    let b = normalized(b);
    // Control points are the outcome of rigid placements of the whole curve;
    // each coordinate carries roundoff proportional to the curve's extent,
    // not to its own possibly near-zero magnitude.
    let extent = a
        .control_points
        .iter()
        .chain(&b.control_points)
        .flatten()
        .fold(0., |m: f64, x| m.max(x.abs()));
    a.degree == b.degree
        && a.periodic == b.periodic
        && a.knots.len() == b.knots.len()
        && a.control_points.len() == b.control_points.len()
        && a.knots
            .iter()
            .zip(&b.knots)
            .all(|(x, y)| roundoff_equal(*x, *y))
        && a.weights
            .iter()
            .zip(&b.weights)
            .all(|(x, y)| roundoff_equal(*x / a.weights[0], *y / b.weights[0]))
        && a.control_points
            .iter()
            .zip(&b.control_points)
            .all(|(p, q)| {
                p.len() == q.len()
                    && p.iter()
                        .zip(q)
                        .all(|(x, y)| roundoff_equal_at(*x, *y, extent))
            })
}
pub(crate) fn directed_edge(model: &Model, c: &Coedge) -> Result<Curve> {
    let curve = &model.edges[c.edge].curve;
    Ok(normalized(&if c.reversed {
        curve.reverse()?
    } else {
        curve.clone()
    }))
}
fn surface_domain(surface: &Surface) -> [[f64; 2]; 2] {
    [
        [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ],
        [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ],
    ]
}
pub(crate) fn planar_cap_z(surface: &Surface) -> Option<f64> {
    if surface.degree_u != 1
        || surface.degree_v != 1
        || surface.control_points.len() != 2
        || surface.control_points[0].len() != 2
        || surface.periodic_u
        || surface.periodic_v
        || surface
            .weights
            .iter()
            .flatten()
            .any(|w| *w != surface.weights[0][0])
    {
        return None;
    }
    let z = surface.control_points[0][0][2];
    if surface.control_points.iter().flatten().any(|p| p[2] != z) {
        return None;
    }
    let a = &surface.control_points[0][0];
    let b = &surface.control_points[1][0];
    let c = &surface.control_points[0][1];
    let d = &surface.control_points[1][1];
    if (0..3).any(|i| !roundoff_equal(a[i] + d[i], b[i] + c[i])) {
        return None;
    }
    Some(z)
}
// Periodic source curves and surface shores are compared on the original
// clocks. In particular, a stored seam is not an extra material boundary.
fn periodic_boundary_agrees(model: &Model, c: &Coedge, surface: &Surface) -> Result<bool> {
    let curve = &model.edges[c.edge].curve;
    if let Some(trim) = c.trim() {
        if trim.curve_parameter != curve.domain()
            || trim.pcurve_parameter != c.pcurve.domain()
            || crate::boundary_agreement::periodic_lifts(surface, &c.pcurve, trim.pcurve_parameter)?
                != trim.periodic_lift
        {
            return Ok(false);
        }
    }
    let proof = nurbs_core::curve_surface_agreement::verify_exact(
        curve, &c.pcurve, surface, c.reversed, 100000,
    )?;
    Ok(proof.is_some_and(|p| p.outcome == cad_predicates::BezierIdentity::Equal))
}

fn cap_is_proven(model: &Model, usage: &FaceUse, z_min: f64, z_max: f64) -> Result<bool> {
    let Some(z) = planar_cap_z(&model.faces[usage.face].surface) else {
        return Ok(false);
    };
    if z != z_min && z != z_max {
        return Ok(false);
    }
    cap_plane_is_proven(model, usage, z, z == z_max)
}
/// Full affine cap/carrier agreement with a specified physical orientation.
/// Callers must validate the model before using these indexed proof helpers.
pub(crate) fn cap_plane_is_proven(
    model: &Model,
    usage: &FaceUse,
    z: f64,
    upward: bool,
) -> Result<bool> {
    let face = &model.faces[usage.face];
    let surface = &face.surface;
    if planar_cap_z(surface) != Some(z) {
        return Ok(false);
    }
    let a = &surface.control_points[0][0];
    let b = &surface.control_points[1][0];
    let c = &surface.control_points[0][1];
    let orientation = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let physical_orientation = orientation * if usage.reversed { -1. } else { 1. };
    if if upward {
        physical_orientation <= 0.
    } else {
        physical_orientation >= 0.
    } {
        return Ok(false);
    }
    let domain = surface_domain(surface);
    for &wire in std::iter::once(&face.outer).chain(&face.holes) {
        for coedge in &model.loops[wire].coedges {
            let edge = &model.edges[coedge.edge];
            if edge.degenerate || edge.curve.control_points.iter().any(|p| p[2] != z) {
                return Ok(false);
            }
            if edge.curve.periodic || coedge.pcurve.periodic {
                if !periodic_boundary_agrees(model, coedge, surface)? {
                    return Ok(false);
                }
                continue;
            }
            // Affine substitution in the complete rational pcurve control net
            // proves carrier agreement, including portions between samples.
            let mut mapped = coedge.pcurve.clone();
            for p in &mut mapped.control_points {
                let u = (p[0] - domain[0][0]) / (domain[0][1] - domain[0][0]);
                let v = (p[1] - domain[1][0]) / (domain[1][1] - domain[1][0]);
                *p = (0..3)
                    .map(|i| a[i] + u * (b[i] - a[i]) + v * (c[i] - a[i]))
                    .collect();
            }
            if !same_curve(&mapped, &directed_edge(model, coedge)?) {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
fn extrusion_axis(surface: &Surface, z_min: f64, z_max: f64) -> Option<usize> {
    (0..2).find(|&axis| {
        let (degree, count, periodic) = if axis == 0 {
            (
                surface.degree_u,
                surface.control_points.len(),
                surface.periodic_u,
            )
        } else {
            (
                surface.degree_v,
                surface.control_points[0].len(),
                surface.periodic_v,
            )
        };
        if degree != 1 || count != 2 || periodic {
            return false;
        }
        let profile_count = if axis == 0 {
            surface.control_points[0].len()
        } else {
            surface.control_points.len()
        };
        (0..profile_count).all(|i| {
            let (a, b, wa, wb) = if axis == 0 {
                (
                    &surface.control_points[0][i],
                    &surface.control_points[1][i],
                    surface.weights[0][i],
                    surface.weights[1][i],
                )
            } else {
                (
                    &surface.control_points[i][0],
                    &surface.control_points[i][1],
                    surface.weights[i][0],
                    surface.weights[i][1],
                )
            };
            a[0] == b[0]
                && a[1] == b[1]
                && wa == wb
                && ((a[2] == z_min && b[2] == z_max) || (a[2] == z_max && b[2] == z_min))
        })
    })
}

pub(crate) fn side_is_proven(
    model: &Model,
    usage: &FaceUse,
    z_min: f64,
    z_max: f64,
) -> Result<bool> {
    use nurbs_core::surface::Axis;
    let face = &model.faces[usage.face];
    let surface = &face.surface;
    if !face.holes.is_empty() || !(4..=256).contains(&model.loops[face.outer].coedges.len()) {
        return Ok(false);
    }
    let Some(axis) = extrusion_axis(surface, z_min, z_max) else {
        return Ok(false);
    };
    // Every extrusion column must use the same Z direction; otherwise the
    // control net contains a fold or twist rather than a prism side.
    let first_direction = surface.control_points[0][0][2];
    if if axis == 0 {
        surface.control_points[0]
            .iter()
            .any(|p| p[2] != first_direction)
    } else {
        surface
            .control_points
            .iter()
            .any(|r| r[0][2] != first_direction)
    } {
        return Ok(false);
    }
    let carrier_domain = surface_domain(surface);
    // STEP may retain a complete cylindrical carrier for a rectangular trim
    // spanning only part of its profile direction. Prove that trim rectangle
    // against exact restricted isocurves, not the whole carrier boundaries.
    let mut domain = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    for coedge in &model.loops[face.outer].coedges {
        for p in &coedge.pcurve.control_points {
            for i in 0..2 {
                domain[i][0] = domain[i][0].min(p[i]);
                domain[i][1] = domain[i][1].max(p[i]);
            }
        }
    }
    if (0..2).any(|i| {
        domain[i][0] >= domain[i][1]
            || domain[i][0] < carrier_domain[i][0]
            || domain[i][1] > carrier_domain[i][1]
    }) || domain[axis] != carrier_domain[axis]
    {
        return Ok(false);
    }
    let periodic_profile = surface.periodic_u || surface.periodic_v;
    let mut boundaries = BTreeMap::<(usize,usize),Vec<[f64;2]>>::new();
    for coedge in &model.loops[face.outer].coedges {
        let pcurve = &coedge.pcurve;
        if coedge.trim().is_some_and(|t| t.curve_parameter != model.edges[coedge.edge].curve.domain()
            || t.pcurve_parameter != pcurve.domain() || (!periodic_profile && t.periodic_lift != [[0;2];2])) || pcurve.degree != 1
            || pcurve.control_points.len() != 2
            || pcurve.weights[0] != pcurve.weights[1]
            || pcurve.periodic
        {
            return Ok(false);
        }
        let a = &pcurve.control_points[0];
        let b = &pcurve.control_points[1];
        let constant = if a[0] == b[0] {
            0
        } else if a[1] == b[1] {
            1
        } else {
            return Ok(false);
        };
        let varying = 1 - constant;
        let side = if a[constant] == domain[constant][0] {
            0
        } else if a[constant] == domain[constant][1] {
            1
        } else {
            return Ok(false);
        };
        if a[varying] == b[varying] || a[varying].min(b[varying]) < domain[varying][0]
            || a[varying].max(b[varying]) > domain[varying][1] { return Ok(false); }
        boundaries.entry((constant,side)).or_default().push([a[varying],b[varying]]);
        if periodic_profile {
            if model.edges[coedge.edge].degenerate || !periodic_boundary_agrees(model, coedge, surface)? {
                return Ok(false);
            }
            continue;
        }
        let mut iso = surface.iso(if constant == 0 { Axis::U } else { Axis::V }, a[constant])?;
        if [a[varying].min(b[varying]),a[varying].max(b[varying])] != carrier_domain[varying] {
            iso = iso.trim(a[varying].min(b[varying]), a[varying].max(b[varying]))?;
        }
        if a[varying] > b[varying] {
            iso = iso.reverse()?;
        }
        if model.edges[coedge.edge].degenerate || !same_curve(&iso, &directed_edge(model, coedge)?)
        {
            return Ok(false);
        }

    }
    // Subdivision does not change a rectangular carrier. Each side must have
    // one consistently directed, exact, gap-free and nonoverlapping coverage.
    if boundaries.len()!=4 { return Ok(false); }
    for ((constant,_),segments) in &mut boundaries {
        let forward=segments[0][0]<segments[0][1];
        if segments.iter().any(|s|(s[0]<s[1])!=forward) { return Ok(false); }
        for s in segments.iter_mut() { if s[0]>s[1] {s.swap(0,1);} }
        segments.sort_by(|a,b|a[0].total_cmp(&b[0]));
        let varying=1-*constant;
        if segments[0][0]!=domain[varying][0] || segments.last().unwrap()[1]!=domain[varying][1]
            || segments.windows(2).any(|s|s[0][1]!=s[1][0]) {return Ok(false);}
    }
    Ok(true)
}
/// Recognize only when every retained cap and side definition proves an XY
/// extrusion. Deformed control nets and merely similar display meshes do not
/// qualify. Equivalent but structurally different parameterizations may return
/// None; no geometric approximation is used to force a positive recognition.
pub fn recognize(model: &Model) -> Result<Option<ProfilePrism>> {
    model.validate()?;
    if model.vertices.is_empty()
        || model.bodies.is_empty()
        || model.bodies.len() != model.shells.len()
        || model.bodies.iter().any(|b| !b.inner_shells.is_empty())
    {
        return Ok(None);
    }
    let z_min = model
        .vertices
        .iter()
        .map(|v| v.point[2])
        .fold(f64::INFINITY, f64::min);
    let z_max = model
        .vertices
        .iter()
        .map(|v| v.point[2])
        .fold(f64::NEG_INFINITY, f64::max);
    if z_max <= z_min
        || model
            .vertices
            .iter()
            .any(|v| v.point[2] != z_min && v.point[2] != z_max)
    {
        return Ok(None);
    }
    let mut loops = Vec::new();
    let mut cap_edges = BTreeMap::<usize, usize>::new();
    let mut side_edges = BTreeMap::<usize, usize>::new();
    for shell in &model.shells {
        if !shell.closed {
            return Ok(None);
        }
        let mut bottom_count = 0;
        let mut top_count = 0;
        for usage in &shell.faces {
            let face = &model.faces[usage.face];
            if let Some(z) = planar_cap_z(&face.surface) {
                if !cap_is_proven(model, usage, z_min, z_max)? {
                    return Ok(None);
                }
                if z == z_min {
                    bottom_count += 1;
                } else {
                    top_count += 1;
                }
                for &wire in std::iter::once(&face.outer).chain(&face.holes) {
                    for c in &model.loops[wire].coedges {
                        *cap_edges.entry(c.edge).or_default() += 1;
                    }
                    if z == z_max {
                        let mut profile = Vec::new();
                        let mut coedges: Vec<_> = model.loops[wire].coedges.iter().collect();
                        if usage.reversed {
                            coedges.reverse();
                        }
                        for c in coedges {
                            let original = &model.edges[c.edge].curve;
                            if original.periodic {
                                if !nurbs_core::curve_partition_agreement::verify_periodic_source_closure(original)? {
                                    return Ok(None);
                                }
                                let Some(mut spans) =
                                    nurbs_core::curve_partition_agreement::exact_bezier_span_partition(original)?
                                else {
                                    return Ok(None);
                                };
                                let reversed = c.reversed ^ usage.reversed;
                                if reversed {
                                    spans.reverse();
                                }
                                for piece in spans {
                                    let mut piece = normalized(&piece);
                                    if reversed {
                                        piece = piece.reverse()?;
                                    }
                                    for p in &mut piece.control_points {
                                        p.pop();
                                    }
                                    profile.push(piece);
                                }
                                continue;
                            }
                            let mut curve = directed_edge(model, c)?;
                            if usage.reversed {
                                curve = curve.reverse()?;
                            }
                            for p in &mut curve.control_points {
                                p.pop();
                            }
                            profile.push(curve);
                        }
                        loops.push(profile);
                    }
                }
            } else {
                if !side_is_proven(model, usage, z_min, z_max)? {
                    return Ok(None);
                }
                for c in &model.loops[face.outer].coedges {
                    *side_edges.entry(c.edge).or_default() += 1;
                }
            }
        }
        if bottom_count != 1 || top_count != 1 {
            return Ok(None);
        }
    }
    // Cap rims must each be shared with exactly one proven ruled side; other
    // side edges must join two sides. This also rejects hidden extra surfaces.
    for edge in 0..model.edges.len() {
        let caps = cap_edges.get(&edge).copied().unwrap_or(0);
        let sides = side_edges.get(&edge).copied().unwrap_or(0);
        if !((caps == 1 && sides == 1) || (caps == 0 && sides == 2)) {
            return Ok(None);
        }
    }
    Ok(Some(ProfilePrism {
        loops,
        z_min,
        z_max,
    }))
}
