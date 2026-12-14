//! Regression cases for cancellation of internal seams with different charts.
use brep_core::{
    ChangeKind, Model,
    retained_uv_boolean::{
        build_uv_region_sheet, merge_same_surface_uv_faces, merge_same_surface_uv_faces_with_limits,
    },
    same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
};
use nurbs_core::{
    surface::{Axis, Surface},
    surface_edit,
};

fn region(a: f64, b: f64) -> UvRegion {
    UvRegion {
        outer: vec![[a, 0.], [b, 0.], [b, 1.], [a, 1.]],
        holes: vec![],
    }
}
fn carrier() -> Surface {
    Surface {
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
    }
}
fn sheet(regions: &[UvRegion]) -> Model {
    build_uv_region_sheet(
        &carrier(),
        regions,
        false,
        1e-7,
        SameSurfaceUvLimits::default(),
    )
    .unwrap()
}

#[test]
fn disconnected_islands_keep_their_own_parents_and_survive_permuted_input() {
    let input = sheet(&[
        region(0., 0.125),
        region(0.125, 0.25),
        region(0.75, 0.875),
        region(0.875, 1.),
    ]);
    let merged = merge_same_surface_uv_faces(&input, &[0, 2, 1, 3]).unwrap();
    assert_eq!(merged.faces.len(), 2);
    assert_eq!(merged.edges.len(), input.edges.len() - 2);
    let changes = merged
        .1
        .change_set
        .changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Merge && c.topo_kind == brep_core::TopoKind::Face)
        .collect::<Vec<_>>();
    assert_eq!(changes.len(), 2);
    for (i, indices) in [[0, 1], [2, 3]].into_iter().enumerate() {
        let mut pair = indices.map(|j| input.1.faces[j]);
        pair.sort();
        assert!(
            changes
                .iter()
                .any(|c| c.parents == pair && c.children == [merged.1.faces[i]])
        );
    }
    merged.validate_continuous(100_000).unwrap();
    assert_eq!(
        merged,
        merge_same_surface_uv_faces(&input, &[3, 1, 0, 2]).unwrap()
    );
    assert!(merge_same_surface_uv_faces(&input, &[0, 2]).is_err());
}

#[test]
fn reversed_refined_chart_keeps_the_material_normal_and_the_shared_world_curves() {
    let mut input = sheet(&[region(0., 0.5), region(0.5, 1.)]);
    let surface = &input.faces[1].surface;
    let refined = surface_edit::insert(surface, Axis::U, 0.5, 1).unwrap();
    input.faces[1].surface = surface_edit::reverse(&refined, Axis::U).unwrap();
    let wire = input.faces[1].outer;
    input.loops[wire].coedges.reverse();
    for c in &mut input.loops[wire].coedges {
        c.reversed = !c.reversed;
        c.pcurve = c.pcurve.reverse().unwrap();
        for uv in &mut c.pcurve.control_points {
            uv[0] = 1. - uv[0];
        }
    }
    input.shells[0].faces[1].reversed = true;
    input.rebuild_topology_ids();
    input.validate_continuous(100_000).unwrap();
    let result = merge_same_surface_uv_faces(&input, &[1, 0]).unwrap();
    assert_eq!(result.faces.len(), 1);
    assert_eq!(result.faces[0].surface, carrier());
    assert!(!result.shells[0].faces[0].reversed);
    assert_eq!(result.edges.len(), 6);
    assert!(
        result
            .edges
            .iter()
            .all(|e| input.edges.iter().any(|s| e.curve == s.curve))
    );
    let mut bad_orientation = input.clone();
    bad_orientation.shells[0].faces[1].reversed = false;
    assert!(merge_same_surface_uv_faces(&bad_orientation, &[0, 1]).is_err());
    assert!(
        merge_same_surface_uv_faces_with_limits(
            &input,
            &[0, 1],
            SameSurfaceUvLimits {
                max_work: 2,
                ..SameSurfaceUvLimits::default()
            }
        )
        .is_err()
    );
}

#[test]
fn adjacency_is_transitive_and_isolated_regions_are_untouched() {
    let input = sheet(&[
        region(0., 0.25),
        region(0.25, 0.5),
        region(0.5, 0.75),
        region(0.875, 1.),
    ]);
    let merged = merge_same_surface_uv_faces(&input, &[0, 2, 3, 1]).unwrap();
    assert_eq!(merged.faces.len(), 2);
    assert_eq!(merged.1.faces[1], input.1.faces[3]);
    let merge = merged
        .1
        .change_set
        .changes
        .iter()
        .find(|c| c.kind == ChangeKind::Merge && c.children == [merged.1.faces[0]])
        .unwrap();
    assert_eq!(merge.parents.len(), 3);
    assert!(!merge.parents.contains(&input.1.faces[3]));
    assert_eq!(merged.loops[merged.faces[0].outer].coedges.len(), 8);
}

#[test]
fn partition_conserves_boundary_and_finds_compensating_gaps_at_any_scale() {
    use brep_core::retained_uv_boolean::partition_face;
    let input = sheet(&[region(0., 1.)]);
    let before = input.clone();
    let split =
        |parts: &[UvRegion]| partition_face(&input, 0, parts, SameSurfaceUvLimits::default());
    let good = split(&[region(0., 0.5), region(0.5, 1.)]).unwrap();
    assert_eq!(good.faces.len(), 2);
    assert_eq!(good.edges.len(), 7);
    let merged = merge_same_surface_uv_faces(&good, &[0, 1]).unwrap();
    assert_eq!(merged.faces.len(), 1);
    assert!(!good.1.faces.contains(&merged.1.faces[0]));
    assert_ne!(merged.1.faces[0], input.1.faces[0]);
    for eps in [0.125, f64::EPSILON] {
        // Both variants have the right total area. The middle strip has
        // moved, producing equal areas of missing and duplicate material.
        for sign in [1., -1.] {
            let drift = sign * eps;
            assert!(
                split(&[
                    region(0., 0.25),
                    region(0.25 + drift, 0.75 + drift),
                    region(0.75, 1.)
                ])
                .is_err()
            );
        }
    }
    assert!(split(&[region(0., 0.5)]).is_err());
    assert_eq!(input, before);
}

#[test]
fn partition_and_merge_preserve_one_hole_and_its_orientation() {
    use brep_core::retained_uv_boolean::partition_face;
    let mut outer = region(0., 1.);
    let hole = vec![[0.25, 0.25], [0.25, 0.75], [0.75, 0.75], [0.75, 0.25]];
    outer.holes.push(hole);
    let input = sheet(&[outer]);
    let a = UvRegion {
        outer: vec![
            [0., 0.],
            [0.5, 0.],
            [0.5, 0.25],
            [0.25, 0.25],
            [0.25, 0.75],
            [0.5, 0.75],
            [0.5, 1.],
            [0., 1.],
        ],
        holes: vec![],
    };
    let b = UvRegion {
        outer: a
            .outer
            .iter()
            .copied()
            .rev()
            .map(|[u, v]| [1. - u, v])
            .collect(),
        holes: vec![],
    };
    let parts = partition_face(&input, 0, &[a, b], SameSurfaceUvLimits::default()).unwrap();
    assert_eq!(parts.faces.len(), 2);
    let merged = merge_same_surface_uv_faces(&parts, &[1, 0]).unwrap();
    assert_eq!(merged.faces.len(), 1);
    assert_eq!(merged.faces[0].holes.len(), 1);
    assert_eq!(merged.edges.len() + 2, parts.edges.len());
    assert_eq!(merged.loops[merged.faces[0].holes[0]].coedges.len(), 6);
    merged.validate_continuous(10000).unwrap();
    assert!(
        partition_face(
            &input,
            0,
            &[region(0., 0.5), region(0.5, 1.)],
            SameSurfaceUvLimits::default()
        )
        .is_err()
    );
}

#[test]
fn full_domain_metadata_survives_while_shifted_or_partial_intervals_are_never_cancelled() {
    let mut input = sheet(&[region(0., 0.5), region(0.5, 1.)]);
    let domains = input
        .edges
        .iter()
        .map(|e| e.curve.domain())
        .collect::<Vec<_>>();
    for c in input.loops.iter_mut().flat_map(|w| &mut w.coedges) {
        *c = c
            .clone()
            .with_trim(brep_topology::CoedgeTrim {
                curve_parameter: domains[c.edge],
                pcurve_parameter: c.pcurve.domain(),
                periodic_lift: [[0; 2]; 2],
            })
            .unwrap();
    }
    input.rebuild_topology_ids();
    let merged = merge_same_surface_uv_faces(&input, &[0, 1]).unwrap();
    assert!(merged.loops[0].coedges.iter().all(|c| c.trim().is_some()));
    for partial in [true, false] {
        let mut invalid = input.clone();
        let c = &mut invalid.loops[0].coedges[1];
        let mut trim = c.trim().unwrap();
        if partial {
            trim.pcurve_parameter[1] = 0.875;
        } else {
            trim.periodic_lift[1] = [1, 0];
        }
        *c = c.clone().with_trim(trim).unwrap();
        invalid.rebuild_topology_ids();
        assert!(merge_same_surface_uv_faces(&invalid, &[0, 1]).is_err());
    }
}
