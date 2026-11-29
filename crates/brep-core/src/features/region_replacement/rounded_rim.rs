//! Candidate reblend on a closed ring of four rational quadratic blend charts.
use super::refused;
use crate::Model;
use nurbs_core::Result;
use std::collections::{BTreeMap, BTreeSet};

/// Replace the meridian of an already rounded rim without moving its contact rails.
/// Check the four rebuilt fields, twelve contact seams, trim regions and shell closure.
pub fn rounded_rim_g2_candidate(source: &Model, edge: usize) -> Result<Model> {
    source.validate()?;
    let mut rails = BTreeMap::<usize, Vec<usize>>::new();
    let mut ends = BTreeMap::<usize, Vec<usize>>::new();
    let mut face_ends = BTreeMap::new();
    for (i, face) in source.faces.iter().enumerate() {
        let s = &face.surface;
        if s.degree_u != 2
            || s.degree_v != 2
            || s.knots_u != [0., 0., 0., 1., 1., 1.]
            || s.knots_v != s.knots_u
            || !face.holes.is_empty()
            || source.loops[face.outer].coedges.len() != 4
        {
            continue;
        }
        let mut sides = [None; 4];
        for co in &source.loops[face.outer].coedges {
            let pc = &co.pcurve;
            if pc.degree != 1 || pc.control_points.len() != 2 {
                break;
            }
            let p = &pc.control_points[0];
            let q = &pc.control_points[1];
            for axis in 0..2 {
                if p[axis] == q[axis]
                    && [0., 1.].contains(&p[axis])
                    && ((p[1 - axis] == 0. && q[1 - axis] == 1.)
                        || (p[1 - axis] == 1. && q[1 - axis] == 0.))
                {
                    sides[2 * axis + p[axis] as usize] = Some(co.edge);
                }
            }
        }
        if let [Some(a), Some(b), Some(c), Some(d)] = sides {
            face_ends.insert(i, [a, b]);
            for e in [a, b] {
                ends.entry(e).or_default().push(i);
            }
            for e in [c, d] {
                rails.entry(e).or_default().push(i);
            }
        }
    }
    let Some(&[first]) = rails.get(&edge).map(Vec::as_slice) else {
        return Err(refused("Select a contact rail of a rounded rim"));
    };
    let mut ring = BTreeSet::new();
    let mut pending = vec![first];
    let mut meridians = BTreeSet::new();
    while let Some(face) = pending.pop() {
        if !ring.insert(face) {
            continue;
        }
        for e in face_ends[&face] {
            let owners = &ends[&e];
            if owners.len() != 2 || owners[0] == owners[1] {
                return Err(refused(
                    "Rounded rim meridian must join two distinct patches",
                ));
            }
            meridians.insert(e);
            pending.extend(owners);
        }
    }
    if ring.len() != 4 || meridians.len() != 4 {
        return Err(refused("Expected a closed four-quarter rounded rim"));
    }
    let mut result = source.clone();
    let knots = vec![0., 0., 0., 0., 0., 1., 1., 1., 1., 1.];
    for &i in &ring {
        let s = &mut result.0.faces[i].surface;
        for (points, weights) in s.control_points.iter_mut().zip(&mut s.weights) {
            *points = quartic_meridian(points)?;
            *weights = vec![weights[0]; 5];
        }
        s.degree_v = 4;
        s.knots_v = knots.clone();
    }
    for &e in &meridians {
        let c = &mut result.0.edges[e].curve;
        if c.degree != 2 || c.knots != [0., 0., 0., 1., 1., 1.] {
            return Err(refused("Expected a quadratic boundary meridian"));
        }
        c.control_points = quartic_meridian(&c.control_points)?;
        c.degree = 4;
        c.knots = knots.clone();
        c.weights = vec![1.; 5];
    }
    result.validate()?;
    super::rounded_rim_support::verify(&result, &ring)?;
    for e in meridians {
        let [a, b] = ends[&e][..] else {
            return Err(refused("Missing meridian owners"));
        };
        let side = |face| usize::from(face_ends[&face][1] == e);
        if !super::rounded_rim_meridian::matches(
            &result.faces[a].surface,
            side(a),
            &result.faces[b].surface,
            side(b),
        ) {
            return Err(refused("Rounded rim meridian G2 jets do not match"));
        }
    }
    for i in ring {
        let limits = crate::face_curvature::Limits {
            cells: 50_000,
            domain_cells: 1_000_000,
            shape_cells: 1_000_000,
        };
        let report = crate::face_curvature::inspect(&result, i, 10., 1e-8, limits, &[])?;
        if report.decision != crate::face_curvature::Decision::Within || report.omitted_cells != 0 {
            return Err(refused(
                "Rounded rim curvature limit is unproven or exceeded",
            ));
        }
    }
    let closure = crate::watertight::inspect_with_exact(&result, 100_000, 1_000_000)?;
    let trims = crate::face_domain::audit_trim_regions(&result, 1e-8, 10_000, 100_000, 100_000)?;
    if closure.closure.status != crate::watertight::Closure::WithinTolerance || !trims.all_valid {
        return Err(refused("Rounded rim closure or trim regions unproven"));
    }
    Ok(result)
}

fn quartic_meridian(points: &[Vec<f64>]) -> Result<Vec<Vec<f64>>> {
    let [a, b, c] = points else {
        return Err(refused("Expected three meridian control points"));
    };
    let midpoint = |p: &[f64], q: &[f64]| p.iter().zip(q).map(|(x, y)| x * 0.5 + y * 0.5).collect();
    Ok(vec![
        a.clone(),
        midpoint(a, b),
        b.clone(),
        midpoint(b, c),
        c.clone(),
    ])
}
