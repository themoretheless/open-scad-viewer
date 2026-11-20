//! Recover a shared carrier after a source patch has been rebuilt.
use super::*;

fn owned_trace(surface: &Surface, co: &Coedge, domain: [f64; 2]) -> Option<Curve> {
    let pc = &co.pcurve;
    if pc.degree != 1
        || pc.periodic
        || pc.control_points.len() != 2
        || pc.weights[0] != pc.weights[1]
        || pc.knots[0] != pc.knots[1]
        || pc.knots[2] != pc.knots[3]
    {
        return None;
    }
    let a = &pc.control_points[usize::from(co.reversed)];
    let b = &pc.control_points[usize::from(!co.reversed)];
    for (axis, (knots, degree, periodic)) in [
        (&surface.knots_u, surface.degree_u, surface.periodic_u),
        (&surface.knots_v, surface.degree_v, surface.periodic_v),
    ]
    .into_iter()
    .enumerate()
    {
        if periodic || a[axis] != b[axis] || [a[1 - axis], b[1 - axis]] != domain {
            continue;
        }
        let high = a[axis] == *knots.last()? && a[axis] == knots[knots.len() - degree - 1];
        let low = a[axis] == knots[0] && a[axis] == knots[degree];
        if !high && !low {
            continue;
        }
        let side = match (axis, high) {
            (0, true) => 1,
            (0, false) => 3,
            (_, true) => 2,
            (_, false) => 0,
        };
        let (mut curve, _) = boundary(surface, side);
        if side >= 2 {
            curve.control_points.reverse();
            curve.weights.reverse();
        }
        let varying_periodic = if axis == 0 {
            surface.periodic_v
        } else {
            surface.periodic_u
        };
        if !varying_periodic && curve.domain() == domain {
            return Some(curve);
        }
    }
    None
}

/// Return a replacement in the original edge clock only after proving both
/// source traces. Callers retain the input on every refusal.
pub fn shared_source_edge(
    model: &Model,
    edge: usize,
    tolerance: f64,
    cells: usize,
) -> Result<Curve> {
    model.validate()?;
    let failure = || {
        refuse(
            "BREP_SOURCE_EDGE_UNPROVEN",
            "Shared carrier lacks two verified source traces",
        )
    };
    let original = model.edges.get(edge).ok_or_else(failure)?;
    if original.degenerate
        || !(tolerance > 0. && tolerance <= model.tolerance_mm)
        || !(2..=100000).contains(&cells)
    {
        return Err(failure());
    }
    let mut uses = Vec::new();
    for face in &model.faces {
        for wire in std::iter::once(&face.outer).chain(&face.holes) {
            for co in model.loops[*wire].coedges.iter().filter(|c| c.edge == edge) {
                if co.trim().is_some() || uses.len() == 2 {
                    return Err(failure());
                }
                uses.push((&face.surface, co));
            }
        }
    }
    if uses.len() != 2 || std::ptr::eq(uses[0].0, uses[1].0) {
        return Err(failure());
    }
    for &(surface, co) in &uses {
        let Some(candidate) = owned_trace(surface, co, original.curve.domain()) else {
            continue;
        };
        let mut verified = true;
        for &(support, usage) in &uses {
            let report = curve_surface_agreement::verify(
                &candidate,
                &usage.pcurve,
                support,
                usage.reversed,
                tolerance,
                cells / 2,
            )?;
            if report.status != curve_surface_agreement::Status::WithinTolerance {
                verified = false;
                break;
            }
        }
        if verified {
            return Ok(candidate);
        }
    }
    Err(failure())
}

/// Refresh an eligible natural boundary before shell closure, charging actual verification work.
pub(crate) fn refresh_source_edge(
    m: &mut Model,
    source_face: usize,
    edge: usize,
    budget: usize,
) -> Result<usize> {
    let mut cells = 0;
    let require = |ok, message| {
        if ok {
            Ok(())
        } else {
            Err(refuse("BREP_SOURCE_EDGE_UNPROVEN", message))
        }
    };
    let face = &m.faces[source_face];
    let usage = m.loops[face.outer]
        .coedges
        .iter()
        .find(|co| co.edge == edge)
        .ok_or_else(|| {
            refuse(
                "BREP_SOURCE_EDGE_UNPROVEN",
                "Final central edge lost its patch use",
            )
        })?;
    let Some(carrier) = owned_trace(&face.surface, usage, m.edges[edge].curve.domain()) else {
        return Ok(0);
    };
    if carrier == m.edges[edge].curve {
        return Ok(0);
    }
    let mut owners = 0;
    for adjacent in &m.faces {
        for wire in std::iter::once(&adjacent.outer).chain(&adjacent.holes) {
            for co in m.loops[*wire].coedges.iter().filter(|co| co.edge == edge) {
                require(
                    co.trim().is_none() && cells < budget,
                    "Final source carrier requires full uses and remaining proof work",
                )?;
                let proof = nurbs_core::curve_surface_agreement::verify(
                    &carrier,
                    &co.pcurve,
                    &adjacent.surface,
                    co.reversed,
                    m.tolerance_mm.min(1e-10),
                    budget - cells,
                )?;
                cells += proof.cells;
                require(
                    proof.status == nurbs_core::curve_surface_agreement::Status::WithinTolerance,
                    "Replacement source carrier disagrees with an incident surface",
                )?;
                owners += 1;
            }
        }
    }
    require(
        owners == 2,
        "Replacement source carrier requires two incident uses",
    )?;
    m.edges[edge].curve = carrier;
    Ok(cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sewing_replaces_drifted_carrier_only_after_neighbor_verification() {
        let mut m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let (source, edge, owned) = m
            .faces
            .iter()
            .enumerate()
            .find_map(|(index, face)| {
                m.loops[face.outer].coedges.iter().find_map(|co| {
                    owned_trace(&face.surface, co, m.edges[co.edge].curve.domain())
                        .map(|curve| (index, co.edge, curve))
                })
            })
            .unwrap();
        let mut drifted = owned.clone();
        let mut mid: Vec<_> = drifted.control_points[0]
            .iter()
            .zip(&drifted.control_points[1])
            .map(|(a, b)| (a + b) * 0.5)
            .collect();
        mid[2] += 1e-8;
        drifted.control_points.insert(1, mid);
        drifted.weights = vec![1.; 3];
        drifted.degree = 2;
        let [a, b] = owned.domain();
        drifted.knots = vec![a, a, a, b, b, b];
        m.edges[edge].curve = drifted.clone();
        assert!(refresh_source_edge(&mut m, source, edge, 1024).unwrap() > 0);
        assert_eq!(m.edges[edge].curve, owned);
        assert_eq!(refresh_source_edge(&mut m, source, edge, 0).unwrap(), 0);
        let other = m
            .faces
            .iter()
            .enumerate()
            .find(|(i, f)| {
                *i != source && m.loops[f.outer].coedges.iter().any(|co| co.edge == edge)
            })
            .unwrap()
            .0;
        for point in m.faces[other].surface.control_points.iter_mut().flatten() {
            point[2] += 1e-8;
        }
        m.edges[edge].curve = drifted.clone();
        assert!(refresh_source_edge(&mut m, source, edge, 1024).is_err());
        assert_eq!(m.edges[edge].curve, drifted);
    }
}
