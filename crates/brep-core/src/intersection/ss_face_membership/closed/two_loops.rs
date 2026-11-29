use super::*;
use nurbs_core::{
    editing::exact_surface_knot_insertion::tile_tensor_surface, ss_intersection as ss,
    surface::Surface,
};
pub(super) fn volume_limits() -> crate::volume_validity::Limits {
    crate::volume_validity::Limits {
        boundary: crate::boundary_embedding::Limits {
            exact_work: 1000000,
            trim_pairs: 10000,
            trim_cells: 100000,
            trim_domain_cells: 1000000,
            spans: 1000,
            contacts: crate::face_contacts::Limits {
                pairs: 10000,
                cells: 100000,
                domain_cells: 1000000,
                cells_per_pair: 1000,
                domain_cells_per_pair: 10000,
            },
        },
        nesting_pairs: 100,
        nesting_cells: 100000,
        nesting_domain_cells: 1000000,
        orientation_cells: 100000,
        orientation_domain_cells: 1000000,
        orientation_spans: 100,
    }
}

// Recover the original filled column from its roof and floor, including the
// actual edge curves, pcurves, wall orientation and shell ownership.
fn roof(m: &Model) -> Option<(&Surface, f64)> {
    if m.faces.len() != 6 || m.bodies.len() != 1 {
        return None;
    }
    let s = &m.faces[0].surface;
    if s.degree_u != 2
        || s.degree_v != 2
        || s.periodic_u
        || s.periodic_v
        || s.control_points.len() <= 3
        || s.weights.iter().flatten().any(|&w| w != 1.)
    {
        return None;
    }
    let floor = m.faces[1].surface.control_points[0][0][2];
    if s.control_points.iter().flatten().any(|p| p[2] <= floor) {
        return None;
    }
    let fresh = crate::graph_body::column_at_floor(s.clone(), floor, m.tolerance_mm).ok()?;
    (fresh.0 == m.0).then_some((s, floor))
}

// A full-multiplicity V seam separates Bezier rows. Replacing the clocks
// on these rows by increasing physical Y breaks is an exact piecewise affine
// change of parameter: each Bernstein polynomial keeps its poles and weights.
// At a shared break both sides retain the very same row, including its UV end.
fn canonical_v(s: &Surface) -> Option<Surface> {
    let mut net = s.clone();
    let k = &s.knots_v;
    let last = s.control_points[0].len();
    if k[..3].iter().any(|&t| t != k[2]) || k[last..].iter().any(|&t| t != k[last]) {
        return None;
    }
    if last == 3 || last % 2 == 0 || !k[3..last].chunks_exact(2).all(|w| w[0] == w[1]) {
        return Some(net);
    }
    if (2..last).step_by(2).any(|i| k[i] >= k[i + 1]) {
        return None;
    }
    let mut breaks = Vec::new();
    for j in (0..last).step_by(2) {
        let y = s.control_points[0][j][1];
        if s.control_points.iter().any(|row| row[j][1] != y)
            || breaks.last().is_some_and(|&previous| previous >= y)
        {
            return None;
        }
        breaks.push(y);
    }
    net.knots_v.clear();
    for (i, &y) in breaks.iter().enumerate() {
        let count = if i == 0 || i + 1 == breaks.len() {
            3
        } else {
            2
        };
        net.knots_v.extend(std::iter::repeat_n(y, count));
    }
    net.validate().ok()?;
    Some(net)
}

fn pieces(s: &Surface, work: &mut u64) -> Option<Vec<Surface>> {
    use nurbs_core::{editing::exact_surface_knot_removal, surface::Axis};
    // Original UV clocks are identical across a removed V seam: every
    // homogeneous row and its denominator are checked, including endpoints.
    let v = exact_surface_knot_removal::simplify(&canonical_v(s)?, Axis::V, *work).ok()?;
    *work -= v.work_used;
    let s = v.surface;
    if s.control_points[0].len() != 3 || *work == 0 {
        return None;
    }
    let k = &s.knots_u;
    let breaks = &k[3..k.len() - 3];
    let &cut = breaks.first()?;
    if breaks.len() > 2 || !breaks.iter().all(|&t| t == cut) {
        return None;
    }
    let grid = tile_tensor_surface(&s, &[cut], &[], *work).ok()?;
    *work -= grid.work_used;
    let mut patches = grid.patches?;
    if patches.len() != 2 {
        return None;
    }
    for p in &mut patches {
        // Positive affine reparameterization on each tensor cell.
        p.knots_u = vec![0., 0., 0., 1., 1., 1.];
        p.knots_v = p.knots_u.clone();
        p.validate().ok()?;
    }
    Some(patches)
}

fn lens(a: Surface, b: Surface, floor: f64, tolerance: f64) -> Result<Model> {
    let sources = ss::FiberSources::new(&a, &b)?;
    let proof = ss::qualify_quadratic_graph_ss(&sources, Default::default())?;
    if proof.kind() != ss::QuadraticGraphSSKind::ClosedEllipse
        || proof.branches().len() != 1
        || !proof.branches()[0].closed
    {
        return Err(unproven(
            "Cell does not contain exactly one isolated interior ellipse",
        ));
    }
    let curves = proof.construct_graph_curves_with_dyadic_proposals(
        ss::GraphCurveTolerances {
            world: tolerance,
            uv: 1e-9,
        },
        Default::default(),
    )?;
    let first = crate::graph_body::column_at_floor(a, floor, tolerance)?;
    let second = crate::graph_body::column_at_floor(b, floor, tolerance)?;
    let budget = crate::graph_body::Limits::default();
    let bodies = [
        crate::graph_body::qualify(&first, 0, 1, &budget)?,
        crate::graph_body::qualify(&second, 0, 1, &budget)?,
    ];
    let member = qualify(
        &curves,
        [(&first, 0), (&second, 0)],
        1e-8,
        Default::default(),
    )?;
    let partition = partition_closed_branches(&member, Default::default())?;
    let sides = qualify_closed_graph_sides(&partition, Default::default())?;
    let material =
        qualify_closed_graph_material(&sides, [&bodies[0], &bodies[1]], Default::default())?;
    let solid = assemble_closed_graph_lens(
        &material,
        0,
        GraphLensLimits {
            operations: 1_000_000,
            tolerance_uv: 1e-8,
            face: crate::trimmed_face_recipe::Limits {
                pairs: 10000,
                region_cells: 100000,
                domain_cells: 100000,
                agreement_cells: 100000,
            },
        },
    )?;
    let qualified = solid
        .audit_volume(1e-8, volume_limits())?
        .into_qualified()
        .map_err(|_| unproven("Lens volume unproved"))?;
    Ok(qualified.model().clone())
}

pub(crate) fn two_loop_difference(a: &Model, b: &Model) -> Result<Option<Model>> {
    let (Some((sa, za)), Some((sb, zb))) = (roof(a), roof(b)) else {
        return Ok(None);
    };
    if za != zb || a.tolerance_mm != b.tolerance_mm {
        return Ok(None);
    }
    let mut work = 1_000_000;
    let (Some(first), Some(second)) = (pieces(sa, &mut work), pieces(sb, &mut work)) else {
        return Ok(None);
    };
    // The four graph patches have two disjoint open X intervals. On their
    // common plane the stock roof lies strictly below the cutter everywhere
    // by the Bernstein hull of the shared row; no retained material touches it.
    let seam = first[0].control_points[2][0][0];
    for pair in [&first, &second] {
        if !(pair[0].control_points[0][0][0] < seam && seam < pair[1].control_points[2][0][0])
            || pair[0].control_points[2]
                .iter()
                .chain(&pair[1].control_points[0])
                .any(|p| p[0] != seam)
            || pair[0].control_points[2] != pair[1].control_points[0]
        {
            return Ok(None);
        }
    }
    if first[0].control_points[2]
        .iter()
        .zip(&second[0].control_points[2])
        .any(|(p, q)| p[..2] != q[..2])
    {
        return Ok(None);
    }
    // Subdivide the quadratic height gap at one half. Positive scaled
    // Bernstein coefficients on both halves certify a strictly separated seam.
    let gap = |j: usize| {
        let z = |v| num_rational::BigRational::from_float(v).unwrap();
        z(second[0].control_points[2][j][2]) - z(first[0].control_points[2][j][2])
    };
    let (left, middle, right) = (gap(0), gap(1), gap(2));
    let lm = &left + &middle;
    let mr = &middle + &right;
    if [left, right, &lm + &mr, lm, mr]
        .iter()
        .any(|v| v <= &Default::default())
    {
        return Ok(None);
    }
    let mut parts = Vec::new();
    for (pa, pb) in first.into_iter().zip(second) {
        let part = lens(pa, pb, za, a.tolerance_mm)?;
        parts.push(part);
    }
    let mut result = crate::boolean_support::concatenate_bodies(&parts[0], &parts[1])?;
    result.inherit_topology_ids(&[a, b]);
    result.validate()?;
    Ok(Some(result))
}

#[cfg(all(test, feature = "codec"))]
#[test]
fn two_lenses_cross_knot_seams_and_replay_standard_difference() {
    use nurbs_core::{editing::exact_surface_knot_insertion::insert, surface::Axis};
    let make = |tool: bool| {
        let q = [0.25, -0.25, 0.25, -0.25, 0.25];
        let s = Surface {
            degree_u: 2,
            degree_v: 2,
            periodic_u: false,
            periodic_v: false,
            knots_u: vec![0., 0., 0., 1., 1., 2., 2., 2.],
            knots_v: vec![0., 0., 0., 1., 1., 1.],
            weights: vec![vec![1.; 3]; 5],
            control_points: (0..5)
                .map(|i| {
                    (0..3)
                        .map(|j| {
                            let base = 2. + (i as f64 - 2.).abs() * 0.125;
                            vec![
                                i as f64 * 0.5,
                                j as f64 * 0.5,
                                if tool {
                                    base + q[i] + q[j] - 0.0625
                                } else {
                                    base
                                },
                            ]
                        })
                        .collect()
                })
                .collect(),
        };
        let edit = insert(&s, Axis::V, 0.5, 2, 1_000_000).unwrap();
        assert_eq!(edit.inserted, 2);
        let mut edit = edit;
        for knot in &mut edit.surface.knots_v {
            if *knot == 0.5 {
                *knot = if tool { 0.375 } else { 0.625 };
            }
        }
        crate::graph_body::column_at_floor(edit.surface, 0., 1e-7).unwrap()
    };
    let a = make(false);
    let b = make(true);
    let load =
        |m: &Model| value_codec::from_str::<Model>(&value_codec::to_string(m).unwrap()).unwrap();
    let cut = |a, b| crate::boolean(a, b, "difference").unwrap();
    let proved = two_loop_difference(&a, &b)
        .unwrap()
        .expect("admitted original columns and seams");
    let direct = cut(&a, &b);
    assert_eq!(direct.faces, proved.faces);
    assert_eq!(direct, cut(&load(&a), &load(&b)));
    assert_eq!(direct, load(&direct));
    assert_eq!(
        (direct.bodies.len(), direct.shells.len(), direct.faces.len()),
        (2, 2, 4)
    );
    assert_ne!(direct.bodies[0].outer_shell, direct.bodies[1].outer_shell);
    assert!(direct.shells.iter().all(|s| s.closed && s.faces.len() == 2));
    assert_eq!(direct.validate().unwrap().boundary_edge_count, 0);
    for (i, shell) in direct.shells.iter().enumerate() {
        let wire = &direct.loops[direct.faces[shell.faces[0].face].outer];
        assert_eq!(wire.coedges.len(), 4);
        let mut above = false;
        let mut below = false;
        for c in &wire.coedges {
            let p = direct.vertices[direct.edges[c.edge].vertices[0]].point;
            assert!(
                ((p[0] - i as f64 - 0.5).powi(2) + (p[1] - 0.5).powi(2) - 0.0625).abs() < 1e-12
            );
            above |= p[1] > 0.5;
            below |= p[1] < 0.5;
        }
        assert!(above && below);
    }
    let mut absent = b.faces[0].surface.clone();
    for p in &mut absent.control_points[3] {
        p[2] += 1.;
    }
    let absent = crate::graph_body::column_at_floor(absent, 0., 1e-7).unwrap();
    assert!(two_loop_difference(&a, &absent).is_err());
}
