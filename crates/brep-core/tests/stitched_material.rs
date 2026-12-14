//! Independent planar patches → bounded sewing → material admission. Each
//! face starts as a separate shell, including duplicate vertex coordinates.
use brep_core::{
    Model,
    closed_solid::{self, AdmissionPolicy, ShellRepairPolicy},
    healing::edge_sew::{FreeSewBudget, sew_free_edges_bounded},
    retained_uv_boolean::build_uv_region_sheet,
    same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
};
use nurbs_core::surface::Surface;

fn policy() -> ShellRepairPolicy {
    let p = AdmissionPolicy::standard(1e-8);
    ShellRepairPolicy {
        establish_forest: p,
        establish_orientation: p,
        readmit: p,
    }
}
fn patches(lo: f64, hi: f64) -> Vec<Model> {
    let mut parts = Vec::new();
    for axis in 0..3 {
        for positive in [false, true] {
            let point = |u, v| {
                let mut p = vec![lo; 3];
                p[axis] = if positive { hi } else { lo };
                p[(axis + 1) % 3] = u;
                p[(axis + 2) % 3] = v;
                p
            };
            let s = Surface {
                degree_u: 1,
                degree_v: 1,
                knots_u: vec![0., 0., 1., 1.],
                knots_v: vec![0., 0., 1., 1.],
                control_points: vec![
                    vec![point(lo, lo), point(lo, hi)],
                    vec![point(hi, lo), point(hi, hi)],
                ],
                weights: vec![vec![1.; 2]; 2],
                periodic_u: false,
                periodic_v: false,
            };
            let region = UvRegion {
                outer: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                holes: vec![],
            };
            parts.push(
                build_uv_region_sheet(
                    &s,
                    &[region],
                    !positive,
                    1e-7,
                    SameSurfaceUvLimits::default(),
                )
                .unwrap(),
            );
        }
    }
    parts
}
fn sew(parts: Vec<Model>) -> Model {
    let (parts, _) = Model::sheet_compound(parts).unwrap();
    let (result, report) = sew_free_edges_bounded(
        &parts,
        FreeSewBudget {
            user_cap_mm: 1e-7,
            cumulative_cap_mm: 0.,
            max_candidates: 256,
            max_pair_checks: 1_000_000,
            require_closed: true,
        },
        None,
    )
    .unwrap();
    assert_eq!(report.stage.remaining, 0);
    assert_eq!(report.stage.fixed, parts.edges.len() / 2);
    assert!(result.bodies.is_empty());
    assert!(result.shells.iter().all(|s| s.closed));
    assert_eq!(result.1.sewed_edges.len(), result.edges.len());
    result
}
#[test]
fn one_stitched_box_keeps_naming_and_audited_limits() {
    let mut model = sew(patches(0., 4.));
    let edge = model.1.edges[0];
    model.1.local_tolerances_mm.insert(edge, 1e-8);
    let repair = closed_solid::rebuild_even_odd_shells(&model, policy());
    let solid = repair
        .solid()
        .unwrap_or_else(|| panic!("{:?}", repair.refusal()));
    assert_eq!(repair.parents().unwrap(), [None]);
    assert!(repair.flipped_shells().is_empty());
    assert_eq!(solid.model().1.edges, model.1.edges);
    assert_eq!(solid.model().1.shells, model.1.shells);
    assert_eq!(solid.model().1.sewed_edges, model.1.sewed_edges);
    assert_eq!(
        solid.model().1.local_tolerances_mm,
        model.1.local_tolerances_mm
    );
    assert_eq!(solid.model().1.lineage, model.1.lineage);
    assert!(solid.model().persistent_naming_complete());
    let repeated = closed_solid::rebuild_even_odd_shells(solid.model(), policy());
    assert!(repeated.solid().is_some());
    assert_eq!(repeated.model(), solid.model());
}

#[test]
fn two_nested_shells_recover_a_void_and_measure_disjoint_wall_intervals() {
    let mut parts = patches(0., 4.);
    parts.extend(patches(1., 3.));
    let model = sew(parts);
    let before = model.clone();
    let repair = closed_solid::rebuild_even_odd_shells(&model, policy());
    let solid = repair
        .solid()
        .unwrap_or_else(|| panic!("{:?}", repair.refusal()));
    assert_eq!(repair.parents().unwrap(), [None, Some(0)]);
    assert_eq!(repair.flipped_shells(), [1]);
    assert_eq!(solid.model().bodies.len(), 1);
    assert_eq!(solid.model().bodies[0].inner_shells, [1]);
    assert_eq!(solid.model().1.faces, model.1.faces);
    assert_eq!(solid.model().1.sewed_edges, model.1.sewed_edges);
    let direction = [2., 0., 0.];
    let ray = solid
        .measure_material_ray([-1., 2., 2.], direction, 3., 100000, 200000)
        .unwrap();
    assert_eq!(ray.intervals.len(), 2);
    for (range, expected) in ray.intervals.iter().flatten().zip([0.5, 1., 2., 2.5]) {
        assert!(range[0] <= expected && expected <= range[1]);
    }
    let [a, b] = ray.segment_length_mm;
    assert!(a <= 2. && b >= 2. && b - a < 1e-6);
    for (x, inside) in [(-1., false), (0.5, true), (2., false), (3.5, true)] {
        let result = solid
            .classify_point([x, 2., 2.], &[direction], 100000, 200000)
            .unwrap();
        assert_eq!(result.parity, Some(inside));
    }
    let mut tiny = policy();
    tiny.readmit.geometry.boundary.exact_work = 1;
    let refused = closed_solid::rebuild_even_odd_shells(&model, tiny);
    assert!(refused.solid().is_none());
    assert_eq!(refused.model(), &before);
    assert_eq!(model, before);
}
