//! Coalescing distinct full tensor charts does not alter the exact surface.
use brep_core::{
    ChangeKind, Model,
    analytic::{cylinder, frustum, sphere_pole_charts, torus},
    retained_uv_boolean::merge_surface_grid_faces as join,
    solid_audit::audit_solid,
};

fn joined(m: &Model, indices: &[usize]) -> Model {
    let saved = m.clone();
    let out = join(m, indices, 1_000_000).unwrap();
    assert_eq!(m, &saved);
    assert_eq!(
        out.model.faces.len() + indices.len() - out.grids.len(),
        m.faces.len()
    );
    assert_eq!(m.bodies.len(), out.model.bodies.len());
    out.model.validate_continuous(1_000_000).unwrap();
    assert!(audit_solid(&out.model).unwrap().ok);
    assert!(
        out.model
            .1
            .change_set
            .changes
            .iter()
            .any(|c| c.kind == ChangeKind::Merge && c.parents.len() >= 2 && c.children.len() == 1)
    );
    for edge in &out.model.edges {
        assert!(m.edges.iter().any(|e| e.curve == edge.curve));
    }
    out.model
}

#[test]
fn cylinder_open_strip() {
    let original = cylinder(3., 5.).unwrap();
    let merged = joined(&original, &[0, 1]);
    assert_eq!(merged.edges.len(), 11);
    assert_eq!(
        merged.faces[0].surface.knots_u,
        [0., 0., 0., 1., 1., 2., 2., 2.]
    );
}

#[test]
fn full_wall_seam_remains_a_pair_of_boundary_uses() {
    for original in [
        cylinder(3., 5.).unwrap(),
        frustum(2., 8., 8.).unwrap(),
        frustum(4., 0., 6.).unwrap(),
    ] {
        let merged = joined(&original, &[0, 1, 2, 3]);
        assert_eq!(merged, joined(&original, &[3, 2, 1, 0]));
        assert_eq!(merged.edges.len() + 3, original.edges.len());
    }
}

#[test]
fn torus_both_closed_axes() {
    let original = torus(3., 1.).unwrap();
    let merged = joined(&original, &(0..16).collect::<Vec<_>>());
    assert_eq!(merged.faces.len(), 1);
}

#[test]
fn spherical_atlas_keeps_the_two_collapsed_sides() {
    let original = sphere_pole_charts(2.).unwrap();
    let merged = joined(&original, &(0..8).collect::<Vec<_>>());
    assert_eq!(merged.faces.len(), 1);
    assert_eq!(merged.edges.iter().filter(|e| e.degenerate).count(), 2);
}

#[test]
fn unequal_knots_transpose_and_changed_projective_gauge() {
    use nurbs_core::{
        surface::Axis,
        surface_edit::{insert, transpose},
    };
    let mut m = cylinder(2., 8.).unwrap();
    let s = &m.faces[1].surface;
    let mut staged = transpose(&insert(s, Axis::V, 0.25, 1).unwrap()).unwrap();
    for w in staged.weights.iter_mut().flatten() {
        *w *= 8.;
    }
    m.faces[1].surface = staged;
    let id = m.faces[1].outer;
    let wire = &mut m.loops[id].coedges;
    wire.reverse();
    for c in wire {
        c.pcurve = c.pcurve.reverse().unwrap();
        c.reversed = !c.reversed;
        for p in &mut c.pcurve.control_points {
            p.swap(0, 1)
        }
    }
    for u in &mut m.shells[0].faces {
        if u.face == 1 {
            u.reversed = !u.reversed;
        }
    }
    m.rebuild_topology_ids();
    let result = join(&m, &[0, 1], 1_000_000).unwrap();
    assert_eq!(result.grids[0].dimensions, [2, 1]);
    assert_eq!(result.checked_seams, 1);
    assert_eq!(result.max_jet_gap_mm, 0.);
    assert_eq!(result.inserted_knots, 1);
    let merged = &result.model.faces[0].surface;
    for i in 0..=20 {
        for j in 0..=20 {
            let (u, v) = (i as f64 / 20., j as f64 / 20.);
            let a = m.faces[1].surface.evaluate(v, u).unwrap().point;
            let b = merged.evaluate(1. + u, v).unwrap().point;
            assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-12));
        }
    }
}

#[test]
fn direct_product_cells_keep_their_holes() {
    use brep_core::{
        retained_uv_boolean::build_uv_region_sheet,
        same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
    };
    use nurbs_core::{
        surface::{Axis, Surface},
        surface_edit,
    };
    let s = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: (0..3)
            .map(|i| {
                (0..2)
                    .map(|j| vec![i as f64, j as f64, if i == 1 { 0.5 } else { 0. }])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 2]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    let region = |x: f64| UvRegion {
        outer: vec![[x, 0.], [x + 0.5, 0.], [x + 0.5, 1.], [x, 1.]],
        holes: vec![vec![
            [x + 0.125, 0.25],
            [x + 0.125, 0.75],
            [x + 0.375, 0.75],
            [x + 0.375, 0.25],
        ]],
    };
    let mut m = build_uv_region_sheet(
        &s,
        &[region(0.), region(0.5)],
        false,
        1e-7,
        SameSurfaceUvLimits::default(),
    )
    .unwrap();
    for (f, half) in m
        .faces
        .iter_mut()
        .zip(surface_edit::split(&s, Axis::U, 0.5).unwrap())
    {
        f.surface = half;
    }
    m.rebuild_topology_ids();
    let r = join(&m, &[0, 1], 1_000_000).unwrap();
    assert_eq!(r.model.faces[0].holes.len(), 2);
    assert_eq!(r.model.loops.len(), 3);
    assert_eq!(r.model.edges.len() + 1, m.edges.len());
}

#[test]
fn malformed_layout_partial_coverage_and_small_work_never_publish_a_prefix() {
    let m = torus(3., 1.).unwrap();
    let old = m.clone();
    for ids in [vec![1, 1], vec![0, 2], vec![0, 1, 4], vec![0, 1, 16]] {
        assert!(join(&m, &ids, 1_000_000).is_err());
    }
    assert_eq!(
        join(&m, &[0, 1], 2).unwrap_err().code,
        "BREP_RESOURCE_LIMIT"
    );
    assert_eq!(m, old);
}

#[test]
fn adjacent_orthogonal_faces_retain_their_crease() {
    let cube = brep_core::cuboid([-1.; 3], [2.; 3]).unwrap();
    let original = cube.clone();
    for i in 0..6 {
        for j in 0..i {
            assert!(join(&cube, &[i, j], 1_000_000).is_err());
        }
    }
    assert_eq!(cube, original);
}

#[test]
fn json_zero_normalization_does_not_rename_new_spherical_faces() {
    let mut s = sphere_pole_charts(2.).unwrap();
    let ids = (0..8).collect::<Vec<_>>();
    let a = join(&s, &ids, 1_000_000).unwrap();
    for f in &mut s.faces {
        for x in f.surface.control_points.iter_mut().flatten().flatten() {
            if *x == 0. {
                *x = 0.;
            }
        }
    }
    let b = join(&s, &ids, 1_000_000).unwrap();
    assert_eq!(a.model.1.faces, b.model.1.faces);
    assert_eq!(a.model.1.change_set, b.model.1.change_set);
}
