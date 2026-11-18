use brep_core::{closed_solid as solid, healing_report::{AutoRepairOperation, HealingStatus}};

#[path = "common/full_periodic_cylinder.rs"]
mod full_periodic_cylinder;

#[path = "support/open_ss_operands.rs"]
mod open_ss_operands;
use open_ss_operands::open_ss_intersection_operands;

#[test]
fn closed_ss_search_skips_pairs_whose_world_bounds_meet_only_on_a_line() {
    let first = full_periodic_cylinder::source();
    let second = brep_core::transform::affine(&first, [
        [1., 0., 0., 2.],
        [0., 1., 0., 2.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ]).unwrap();
    let first = solid::qualify(first, policy()).unwrap().into_solid().unwrap();
    let second = solid::qualify(second, policy()).unwrap().into_solid().unwrap();
    let search = brep_core::mixed_root_model::QualifiedInteriorSsCensus::discover_closed_branches_between(
        [&first, &second], Default::default(), 1,
    );
    let Err(error) = search else { panic!("A line cannot contain a closed SS branch") };
    assert_eq!(error.message, "No overlapping face pair qualified for closed SS discovery");
}

#[test]
fn periodic_cylinder_qualifies_as_closed_material_through_its_owned_rims() {
    let mut model = full_periodic_cylinder::source();
    let edge = &model.loops[0].coedges[1];
    let trim = brep_topology::CoedgeTrim {
        curve_parameter: model.edges[edge.edge].curve.domain(),
        pcurve_parameter: edge.pcurve.domain(),
        periodic_lift: [[1, 0]; 2],
    };
    model.loops[0].coedges[1] = edge.clone().with_trim(trim).unwrap();
    model.rebuild_topology_ids();
    let limited = solid::qualify(model.clone(), solid::AdmissionPolicy {
        max_linear_cells: 1,
        ..policy()
    }).unwrap();
    assert!(!limited.geometry().boundary.intersections.faces.faces[0].periodic_quotient);
    let audit = solid::qualify(model, policy()).unwrap();
    let boundary = &audit.geometry().boundary;
    assert!(boundary.trim.all_valid);
    assert!(boundary.agreement.all_joins_exact);
    assert!(boundary.agreement.all_equal, "{:?}", boundary.agreement.uses);
    assert!(boundary.intersections.faces.faces[0].periodic_quotient);
    assert!(boundary.intersections.faces.all_faces_injective);
    assert!(
        boundary.intersections.pairs.all_pairs_classified,
        "{:?}",
        boundary.intersections.pairs.pairs
    );
    for (faces, edge) in [([0, 1], 0), ([0, 2], 1)] {
        let contact = boundary.hull_contacts.iter().find(|proof| proof.faces == faces).unwrap();
        assert_eq!(contact.edges, [edge]);
    }
    let body = audit.into_solid().expect("periodic cylinder admits closed material");
    let directions = [[0., 0., 1.], [1., 0.317, 0.173]];
    for (point, inside) in [([0., 0., 1.], true), ([2., 0., 1.], false)] {
        assert_eq!(
            body.classify_point(point, &directions, 10000, 100000).unwrap().parity,
            Some(inside)
        );
    }
}

#[test]
fn sews_independent_periodic_cylinder_patches_before_boolean() {
    let source = full_periodic_cylinder::source();
    let patches = [
        open_patch(&source, &[0]),
        open_patch(&source, &[1]),
        open_patch(&source, &[2]),
    ];
    let admission = policy();
    let repair = solid::ShellRepairPolicy {
        establish_forest: admission,
        establish_orientation: admission,
        readmit: admission,
    };
    assert!(brep_core::ss_face_membership::assemble_exact_patch_solid(
        &patches[..2], 64, repair,
    ).is_err());
    let cylinder = brep_core::ss_face_membership::assemble_exact_patch_solid(
        &patches, 64, repair,
    ).unwrap();
    cylinder.reverify().unwrap();
    assert_eq!(cylinder.model().bodies.len(), 1);
    assert_eq!(cylinder.model().faces.len(), 3);
    assert!(brep_topology::explorer::boundary_edges(&cylinder.model().0).is_empty());
    assert!(cylinder.geometry().boundary.intersections.faces.faces[0].periodic_quotient);

    let cutter = brep_core::cuboid([0., -2., -1.], [2., 2., 3.]).unwrap();
    for (operation, kept_x) in [("intersection", 0.5), ("difference", -0.5)] {
        let clipped = brep_core::operations::boolean(cylinder.model(), &cutter, operation)
            .unwrap_or_else(|error| panic!("{operation}: {error}"));
        let body = solid::qualify(clipped, admission).unwrap().into_solid().unwrap();
        body.reverify().unwrap();
        let volume = body.volume_bounds(solid::VolumeLimits {
            axis: 2, origin: 1., absolute_error: 0.06,
            cells: 100_000, spans: 200_000, domain_cells: 200_000,
            algebra: Default::default(),
        }).unwrap();
        let [lo, hi] = volume.positive_volume.expect(volume.reason);
        assert!(lo <= std::f64::consts::PI && std::f64::consts::PI <= hi);
        for (x, inside) in [(kept_x, true), (-kept_x, false)] {
            let classification = body.classify_point(
                [x, 0., 1.], &[[0., 0., 1.]], 10_000, 100_000,
            ).unwrap();
            assert_eq!(classification.parity, Some(inside), "{operation}: x={x}");
        }
    }

    let stock = brep_core::cuboid([0., -2., 0.], [2., 2., 2.]).unwrap();
    let union = brep_core::operations::boolean(cylinder.model(), &stock, "union").unwrap();
    assert_eq!(union.bodies.len(), 1);
    assert!(brep_topology::explorer::boundary_edges(&union.0).is_empty());
    assert!(union.edges.iter().any(|edge| edge.curve.degree == 2));
    let audit = solid::qualify(union, admission).unwrap();
    let boundary = &audit.geometry().boundary;
    let union = audit.solid().unwrap_or_else(|| {
        panic!(
            "union admission: trim={}, exact={}, charts={}, pairs={:?}",
            boundary.trim.all_valid,
            boundary.agreement.all_equal,
            boundary.intersections.faces.all_faces_injective,
            boundary.intersections.pairs.pairs.iter().map(|p| (p.faces, p.reason)).collect::<Vec<_>>(),
        )
    });
    let volume = union.volume_bounds(solid::VolumeLimits {
        axis: 0, origin: 0., absolute_error: 0.06,
        cells: 100_000, spans: 200_000, domain_cells: 200_000,
        algebra: Default::default(),
    }).unwrap();
    let [lo, hi] = volume.positive_volume.expect(volume.reason);
    assert!((lo..=hi).contains(&(16. + std::f64::consts::PI)));
    for (point, inside) in [
        ([-0.5, 0., 1.], true),
        ([1.5, 0., 1.], true),
        ([-0.5, 1.5, 1.], false),
    ] {
        assert_eq!(
            union.classify_point(point, &[[0., 0., 1.]], 10_000, 100_000).unwrap().parity,
            Some(inside),
        );
    }

    let xor = brep_core::operations::boolean(cylinder.model(), &stock, "xor").unwrap();
    assert!(brep_topology::explorer::boundary_edges(&xor.0).is_empty());
    let material = solid::qualify_material_set(xor, admission).unwrap();
    assert_eq!(material.components().len(), 2);
    for (point, expected_components) in [
        ([-0.5, 0., 1.], 1),
        ([1.5, 0., 1.], 1),
        ([0.5, 0., 1.], 0),
    ] {
        let inside = material.components().iter().filter(|component| {
            component.classify_point(point, &[[0., 0., 1.]], 10_000, 100_000)
                .unwrap().parity.expect("XOR material classification")
        }).count();
        assert_eq!(inside, expected_components, "XOR material at {point:?}");
    }
    let mut volumes = Vec::new();
    for component in material.components() {
        component.reverify().unwrap();
        let volume = component.volume_bounds(solid::VolumeLimits {
            axis: 0, origin: 0., absolute_error: 0.06,
            cells: 100_000, spans: 200_000, domain_cells: 200_000,
            algebra: Default::default(),
        }).unwrap();
        volumes.push(volume.positive_volume.expect(volume.reason));
    }
    volumes.sort_by(|a, b| a[0].total_cmp(&b[0]));
    for ([lo, hi], expected) in volumes.into_iter().zip([
        std::f64::consts::PI,
        16. - std::f64::consts::PI,
    ]) {
        assert!((lo..=hi).contains(&expected), "XOR volume {lo}..{hi}, expected {expected}");
    }
}

#[path = "common/full_periodic_frustum.rs"]
mod full_periodic_frustum;

#[test]
fn stepped_boolean_preserves_the_periodic_cylinder_profile() {
    let cylinder = full_periodic_cylinder::source();
    let stock = brep_core::cuboid([0., -2., 1.], [2., 2., 3.]).unwrap();
    let retained_cylinder_volume = 1.5 * std::f64::consts::PI;
    for (operation, expected) in [
        ("union", 16. + retained_cylinder_volume),
        ("difference", retained_cylinder_volume),
    ] {
        let model = brep_core::operations::boolean(&cylinder, &stock, operation)
            .unwrap_or_else(|error| panic!("{operation}: {error}"));
        assert_eq!(model.bodies.len(), 1);
        assert!(brep_topology::explorer::boundary_edges(&model.0).is_empty());
        let audit = solid::qualify(model, policy()).unwrap();
        let boundary = &audit.geometry().boundary;
        let body = audit.solid().unwrap_or_else(|| panic!(
            "{operation}: trim={}, exact={}, charts={}, pairs={:?}",
            boundary.trim.all_valid,
            boundary.agreement.all_equal,
            boundary.intersections.faces.all_faces_injective,
            boundary.intersections.pairs.pairs.iter()
                .filter(|p| p.reason == "pair-unresolved")
                .map(|p| (p.faces, p.faces.map(|face| {
                    let face = &audit.candidate().faces[face];
                    face.surface.control_points.clone()
                }))).collect::<Vec<_>>(),
        ));
        let volume = body.volume_bounds(solid::VolumeLimits {
            axis: 0, origin: 0., absolute_error: 0.1,
            cells: 200_000, spans: 400_000, domain_cells: 400_000,
            algebra: Default::default(),
        }).unwrap();
        let [lo, hi] = volume.positive_volume.expect(volume.reason);
        assert!((lo..=hi).contains(&expected), "{operation}: [{lo}, {hi}]");
    }
}

#[test]
fn periodic_profile_xor_keeps_independent_closed_shells() {
    let cylinder = full_periodic_cylinder::source();
    for (low, retained) in [(0., 1.), (1., 1.5)] {
        let stock = brep_core::cuboid([0., -2., low], [2., 2., low + 2.]).unwrap();
        let result = brep_core::operations::boolean(&cylinder, &stock, "xor")
            .unwrap_or_else(|error| panic!("stock starts at {low}: {error}"));
        assert_eq!(result.bodies.len(), 2);
        assert!(brep_topology::explorer::boundary_edges(&result.0).is_empty());
        brep_core::solid_audit::audit_solid(&result).unwrap();
        let set = solid::qualify_material_set(result, policy()).unwrap();
        assert_eq!(set.components().len(), 2);
        for (solid, expected) in set.components().iter().zip([
            retained * std::f64::consts::PI,
            16. - (2. - retained) * std::f64::consts::PI,
        ]) {
            let volume = solid.volume_bounds(solid::VolumeLimits {
                axis: 0, origin: 0., absolute_error: 0.1,
                cells: 200_000, spans: 400_000, domain_cells: 400_000,
                algebra: Default::default(),
            }).unwrap();
            let [lo, hi] = volume.positive_volume.expect(volume.reason);
            assert!((lo..=hi).contains(&expected), "stock starts at {low}: [{lo}, {hi}]");
        }
    }
    // Keep independent ownership and introduce a positive-volume overlap.
    let mut model = brep_core::operations::boolean(
        &cylinder, &brep_core::cuboid([10., -2., 1.], [12., 2., 3.]).unwrap(), "union",
    ).unwrap();
    translate_lump_x(&mut model, 1, -10.);
    let error = solid::qualify_material_set(model, policy()).err().expect("overlap must refuse");
    assert_eq!(error.message, "Component material interiors overlap");
}

#[test]
fn material_set_preserves_cavity_and_admits_an_independent_insert() {
    let outer = brep_core::cuboid([0.; 3], [4.; 3]).unwrap();
    let inner = brep_core::cuboid([1.; 3], [3.; 3]).unwrap();
    let hollow = brep_core::minkowski3d::curved::certify_enclosed_difference(&outer, &inner, 0)
        .unwrap().into_model();
    let insert = brep_core::cuboid([11., 1.5, 1.5], [12., 2.5, 2.5]).unwrap();
    let mut model = brep_core::operations::boolean(&hollow, &insert, "union").unwrap();
    assert_eq!(model.bodies.len(), 2);
    assert_eq!(model.bodies[0].inner_shells.len(), 1);
    translate_lump_x(&mut model, 1, -10.);
    let set = solid::qualify_material_set(model.clone(), policy()).unwrap();
    assert_eq!(set.components()[0].model().bodies[0].inner_shells, [1]);
    for (component, expected) in set.components().iter().zip([56., 1.]) {
        let volume = component.volume_bounds(solid::VolumeLimits {
            axis: 0, origin: 0., absolute_error: 0.01,
            cells: 100_000, spans: 200_000, domain_cells: 200_000,
            algebra: Default::default(),
        }).unwrap();
        let [lo, hi] = volume.positive_volume.expect(volume.reason);
        assert!((lo..=hi).contains(&expected));
    }
    translate_lump_x(&mut model, 1, -0.5);
    let error = solid::qualify_material_set(model, policy()).err().expect("overlap must refuse");
    assert_eq!(error.message, "Component material interiors overlap");

    let tilted = brep_core::transform::affine(
        &brep_core::cuboid([0.; 3], [0.5; 3]).unwrap(),
        [
            [1., 0., 0.5, 11.5],
            [0., 1., 0., 1.5],
            [0.5, 0., 1., 1.5],
            [0., 0., 0., 1.],
        ],
    ).unwrap();
    let mut model = brep_core::operations::boolean(&hollow, &tilted, "union").unwrap();
    translate_lump_x(&mut model, 1, -10.);
    let set = solid::qualify_material_set(model.clone(), policy()).unwrap();
    assert_eq!(set.components().len(), 2);
    translate_lump_x(&mut model, 1, -1.);
    assert_eq!(
        solid::qualify_material_set(model, policy()).err().expect("overlap must refuse").code,
        "BREP_MATERIAL_SET_UNPROVED",
    );
}

#[test]
fn public_boolean_preserves_a_periodic_insert_inside_a_void() {
    let outer = brep_core::cuboid([0.; 3], [4.; 3]).unwrap();
    let inner = brep_core::cuboid([1.; 3], [3.; 3]).unwrap();
    let hollow = brep_core::minkowski3d::curved::certify_enclosed_difference(&outer, &inner, 0)
        .unwrap().into_model();
    let insert = brep_core::transform::affine(
        &full_periodic_cylinder::source(),
        [
            [0.25, 0., 0.125, 2.],
            [0., 0.25, 0., 2.],
            [0., 0., 0.5, 1.5],
            [0., 0., 0., 1.],
        ],
    ).unwrap();
    for (operation, bodies) in [("union", 2), ("xor", 2), ("difference", 1), ("intersection", 0)] {
        let result = brep_core::operations::boolean(&hollow, &insert, operation)
            .unwrap_or_else(|error| panic!("{operation}: {error}"));
        assert_eq!(result.bodies.len(), bodies, "{operation}");
        assert!(brep_topology::explorer::boundary_edges(&result.0).is_empty());
        if let Some(body) = result.bodies.first() {
            assert_eq!(body.inner_shells.len(), 1);
        }
        if bodies == 2 {
            assert!(result.faces.iter().any(|f| f.surface == insert.faces[0].surface));
        }
        if operation == "difference" {
            assert_eq!(result.0, hollow.0);
        }
    }
    let reverse = brep_core::operations::boolean(&insert, &hollow, "difference").unwrap();
    assert_eq!(reverse.0, insert.0);
}

#[test]
fn public_boolean_creates_an_exact_periodic_cavity_in_material() {
    let outer = brep_core::cuboid([0.; 3], [4.; 3]).unwrap();
    let tool = brep_core::transform::affine(
        &full_periodic_cylinder::source(),
        [
            [0.25, 0., 0.125, 2.],
            [0., 0.25, 0., 2.],
            [0., 0., 0.5, 1.5],
            [0., 0., 0., 1.],
        ],
    ).unwrap();
    let boolean = |a, b, operation| brep_core::operations::boolean(a, b, operation)
        .unwrap_or_else(|e| panic!("{operation}: {e}"));
    assert_eq!(boolean(&outer, &tool, "union").0, outer.0);
    assert_eq!(boolean(&outer, &tool, "intersection").0, tool.0);
    assert!(boolean(&tool, &outer, "difference").is_empty());
    let result = boolean(&outer, &tool, "difference");
    assert_eq!(result.0, boolean(&tool, &outer, "xor").0);
    assert_eq!(result.bodies[0].inner_shells.len(), 1);
    assert!(result.faces.iter().any(|face| face.surface == tool.faces[0].surface));
    let body = solid::qualify(result, policy()).unwrap().into_solid().unwrap();
    let volume = body.volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 2., absolute_error: 0.025,
        cells: 200_000, spans: 300_000, domain_cells: 300_000,
        algebra: Default::default(),
    }).unwrap();
    let [lo, hi] = volume.positive_volume.expect(volume.reason);
    assert!((lo..=hi).contains(&(64. - std::f64::consts::PI / 16.)));

    let block = brep_core::cuboid([1.; 3], [3.; 3]).unwrap();
    let hollow_tool = boolean(&block, &tool, "difference");
    let retained = boolean(&outer, &hollow_tool, "difference");
    assert_eq!(retained.0, boolean(&hollow_tool, &outer, "xor").0);
    assert_eq!(retained.bodies.len(), 2);
    assert_eq!(retained.bodies[0].inner_shells.len(), 1);
    assert!(retained.bodies[1].inner_shells.is_empty());
    assert!(retained.faces.iter().any(|face| face.surface == tool.faces[0].surface));
    let body = solid::qualify(retained, policy()).unwrap().into_solid().unwrap();
    for (point, expected) in [([0.5; 3], true), ([1.25; 3], false), ([2.125, 2., 2.], true)] {
        assert_eq!(
            body.classify_point(point, &[[0., 0., 1.]], 10_000, 100_000).unwrap().parity,
            Some(expected),
        );
    }
    let volume = body.volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 2., absolute_error: 0.025,
        cells: 200_000, spans: 300_000, domain_cells: 300_000,
        algebra: Default::default(),
    }).unwrap();
    let [lo, hi] = volume.positive_volume.expect(volume.reason);
    assert!((lo..=hi).contains(&(56. + std::f64::consts::PI / 16.)));

    let core = brep_core::cuboid([2.0625, 1.9375, 1.9375], [2.1875, 2.0625, 2.0625]).unwrap();
    let nested_tool = boolean(&hollow_tool, &core, "union");
    assert_eq!(nested_tool.bodies.len(), 2);
    let mut nested_policy = policy();
    nested_policy.geometry.boundary.contacts.cells_per_pair = 128;
    let admission = solid::qualify(nested_tool.clone(), nested_policy).unwrap();
    assert!(admission.solid().is_some(), "nested tool boundary={}, pairs={:?}, roles={:?}",
        admission.geometry().boundary.proven,
        admission.geometry().boundary.intersections.pairs.pairs.iter()
            .filter(|pair| pair.reason != "pair-disjoint" && pair.boundary.is_none())
            .map(|pair| (pair.faces, pair.reason)).collect::<Vec<_>>(),
        admission.geometry().nesting.as_ref().and_then(|nesting| nesting.roles_consistent),
    );
    let retained = boolean(&outer, &nested_tool, "difference");
    assert_eq!(retained.0, boolean(&nested_tool, &outer, "xor").0);
    assert_eq!(retained.bodies.len(), 2);
    assert!(retained.bodies.iter().all(|body| body.inner_shells.len() == 1));
    let body = solid::qualify(retained, nested_policy).unwrap().into_solid().unwrap();
    assert_eq!(
        body.classify_point([2.125, 2., 2.], &[[0., 0., 1.]], 10_000, 100_000).unwrap().parity,
        Some(false),
    );
    let volume = body.volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 2., absolute_error: 0.025,
        cells: 200_000, spans: 300_000, domain_cells: 300_000,
        algebra: Default::default(),
    }).unwrap();
    let [lo, hi] = volume.positive_volume.expect(volume.reason);
    assert!((lo..=hi).contains(&(56. + std::f64::consts::PI / 16. - 1. / 512.)));
}

fn translate_lump_x(model: &mut brep_core::Model, body: usize, dx: f64) {
    let shell = model.bodies[body].outer_shell;
    let edges = model.shells[shell].faces.iter()
        .flat_map(|usage| &model.loops[model.faces[usage.face].outer].coedges)
        .map(|coedge| coedge.edge).collect::<std::collections::BTreeSet<_>>();
    let vertices = edges.iter().flat_map(|&edge| model.edges[edge].vertices)
        .collect::<std::collections::BTreeSet<_>>();
    for vertex in vertices { model.vertices[vertex].point[0] += dx; }
    for edge in edges {
        for p in &mut model.edges[edge].curve.control_points { p[0] += dx; }
    }
    let faces: Vec<_> = model.shells[shell].faces.iter().map(|usage| usage.face).collect();
    for face in faces {
        for p in model.faces[face].surface.control_points.iter_mut().flatten() { p[0] += dx; }
    }
    model.rebuild_topology_ids();
}

#[test]
fn contained_boolean_assigns_tools_to_distinct_bodies() {
    let boolean = |a, b, op| brep_core::operations::boolean(a, b, op).unwrap();
    let left = brep_core::cuboid([0.; 3], [4.; 3]).unwrap();
    let right = brep_core::cuboid([6., 0., 0.], [10., 4., 4.]).unwrap();
    let stock = boolean(&left, &right, "union");
    let curved = brep_core::transform::affine(&full_periodic_cylinder::source(), [
        [0.25, 0., 0.125, 2.],
        [0., 0.25, 0., 2.],
        [0., 0., 0.5, 1.5],
        [0., 0., 0., 1.],
    ]).unwrap();
    let block = brep_core::cuboid([7., 1., 1.], [9., 3., 3.]).unwrap();
    // Reverse tool order to catch assignment based on body indices.
    let tools = boolean(&block, &curved, "union");
    assert_eq!(boolean(&stock, &tools, "union").0, stock.0);
    assert_eq!(boolean(&stock, &tools, "intersection").0, tools.0);
    let result = boolean(&stock, &tools, "difference");
    assert_eq!(result.0, boolean(&tools, &stock, "xor").0);
    assert_eq!(result.bodies.len(), 2);
    assert_eq!(result.bodies[0].inner_shells, [3]);
    assert_eq!(result.bodies[1].inner_shells, [2]);
    let body = solid::qualify(result, policy()).unwrap().into_solid().unwrap();
    let volume = body.volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 2., absolute_error: 0.025,
        cells: 200_000, spans: 300_000, domain_cells: 300_000,
        algebra: Default::default(),
    }).unwrap();
    let [lo, hi] = volume.positive_volume.expect(volume.reason);
    assert!((lo..=hi).contains(&(120. - std::f64::consts::PI / 16.)));
}

#[test]
fn mixed_containment_boolean_selects_material_and_void_independently() {
    let outer = brep_core::cuboid([0.; 3], [8.; 3]).unwrap();
    let void = brep_core::cuboid([3.; 3], [5.; 3]).unwrap();
    let stock = brep_core::operations::boolean(&outer, &void, "difference").unwrap();
    let cutter = brep_core::cuboid([1.; 3], [2.; 3]).unwrap();
    let curved = brep_core::transform::affine(&full_periodic_cylinder::source(), [
        [0.25, 0., 0.125, 4.],
        [0., 0.25, 0., 4.],
        [0., 0., 0.5, 3.5],
        [0., 0., 0., 1.],
    ]).unwrap();
    let tools = brep_core::operations::boolean(&cutter, &curved, "union").unwrap();
    for (op, bodies, expected) in [
        ("intersection", 1, 1.),
        ("union", 2, 504. + std::f64::consts::PI / 16.),
        ("difference", 1, 503.),
        ("xor", 2, 503. + std::f64::consts::PI / 16.),
    ] {
        let model = brep_core::operations::boolean(&stock, &tools, op)
            .unwrap_or_else(|e| panic!("{op}: {e}"));
        assert_eq!(model.bodies.len(), bodies, "{op}");
        assert_eq!(model.faces.iter().any(|face| face.surface == curved.faces[0].surface), bodies == 2);
        let solid = solid::qualify(model, policy()).unwrap().into_solid().unwrap();
        let volume = solid.volume_bounds(solid::VolumeLimits {
            axis: 2, origin: 4., absolute_error: 0.025,
            cells: 200_000, spans: 300_000, domain_cells: 300_000,
            algebra: Default::default(),
        }).unwrap();
        let [lo, hi] = volume.positive_volume.expect(volume.reason);
        assert!((lo..=hi).contains(&expected), "{op}: [{lo}, {hi}]");
    }
    let reverse = brep_core::operations::boolean(&tools, &stock, "difference").unwrap();
    assert_eq!(reverse.bodies.len(), 1);
    assert_eq!(reverse.faces, curved.faces);
}

#[test]
fn material_set_checks_actual_shells_when_both_enclosures_cross() {
    let make_body = |x| {
        brep_core::transform::affine(
            &brep_core::cuboid([0.; 3], [1., 1., 2.]).unwrap(),
            [
                [1., 0., 1., x],
                [0., 1., 0., 0.],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.],
            ],
        ).unwrap()
    };
    let mut model = brep_core::operations::boolean(
        &make_body(0.), &make_body(11.25), "union",
    ).unwrap();
    assert_eq!(model.bodies.len(), 2);
    translate_lump_x(&mut model, 1, -10.);
    // Each axis-aligned enclosure includes a point in the other body's
    // interior. The separation is along the oblique x-z planes.
    let set = solid::qualify_material_set(model.clone(), policy()).unwrap();
    for (component, inside) in set.components().iter().zip([[2., 0.5, 1.75], [2., 0.5, 0.5]]) {
        assert_eq!(
            component.classify_point(inside, &[[0., 1., 0.]], 10_000, 100_000).unwrap().parity,
            Some(true),
        );
    }
    translate_lump_x(&mut model, 1, -0.5);
    assert!(solid::qualify_material_set(model, policy()).is_err());
}

#[test]
fn public_boolean_preserves_curved_operands_separated_by_an_oblique_plane() {
    let shear = [
        [1., 0., 1., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ];
    let cylinder = brep_core::transform::affine(&full_periodic_cylinder::source(), shear).unwrap();
    let stock = brep_core::transform::affine(
        &brep_core::cuboid([1.25, -1., 0.], [2.25, 1., 2.]).unwrap(), shear,
    ).unwrap();
    for (operation, bodies) in [("union", 2), ("xor", 2), ("difference", 1), ("intersection", 0)] {
        let result = brep_core::operations::boolean(&cylinder, &stock, operation)
            .unwrap_or_else(|error| panic!("{operation}: {error}"));
        assert_eq!(result.bodies.len(), bodies, "{operation}");
        assert!(brep_topology::explorer::boundary_edges(&result.0).is_empty());
        if operation == "difference" {
            assert_eq!(result.0, cylinder.0);
        }
        if bodies == 2 {
            assert_eq!(result.faces.len(), cylinder.faces.len() + stock.faces.len());
            assert!(result.faces.iter().any(|f| f.surface == cylinder.faces[0].surface));
        }
    }
}

#[test]
fn periodic_frusta_and_cone_admit_affine_material() {
    use brep_core::transform::affine;
    let transform = [
        [1., 0., 1., 5.],
        [0., 1., 1., -3.],
        [1., 2., 4., 2.],
        [0., 0., 0., 1.],
    ];
    for (scale, inverted) in [(1., false), (0.5, false), (0.5, true), (0., false)] {
        let model = affine(&full_periodic_frustum::source(scale, inverted), transform).unwrap();
        let audit = solid::qualify(model, policy()).unwrap();
        let b = &audit.geometry().boundary;
        let body = audit.solid().unwrap_or_else(|| {
            let pairs = b.intersections.pairs.pairs.iter().map(|p| p.reason).collect::<Vec<_>>();
            panic!(
                "scale={scale}, inverted={inverted}, trim={}, exact={}, charts={}, pairs={pairs:?}",
                b.trim.all_valid, b.agreement.all_equal, b.intersections.faces.all_faces_injective,
            );
        });
        let directions = [[1., 1., 4.], [0.239, 1., 0.419]];
        for (point, inside) in [([6., -2., 6.], true), ([8., -2., 8.], false)] {
            assert_eq!(
                body.classify_point(point, &directions, 10000, 100000).unwrap().parity,
                Some(inside),
                "scale={scale}, inverted={inverted}, point={point:?}"
            );
        }
    }
}

#[path = "common/perforated_periodic_cylinder.rs"]
mod perforated_periodic_cylinder;

#[test]
fn a_partitioned_periodic_wall_admits_its_retained_curved_patch() {
    let model = perforated_periodic_cylinder::source([1., 2.], [0.25, 0.75]);
    let audit = solid::qualify(model, policy()).unwrap();
    let b = &audit.geometry().boundary;
    assert!(b.trim.all_valid);
    assert!(b.agreement.all_joins_exact);
    assert!(b.agreement.all_equal, "{:?}", b.agreement.uses);
    assert!(b.intersections.faces.all_faces_injective);
    assert!(b.intersections.pairs.all_pairs_classified, "{:?}", b.intersections.pairs.pairs);
    let contact = b.hull_contacts.iter().find(|contact| contact.faces == [0, 3]).unwrap();
    assert_eq!(contact.edges, [6, 5, 4, 3]);
    for cap in [1, 2] {
        assert!(b.intersections.pairs.pairs.iter().any(|p| p.faces == [cap, 3] && p.hull_disjoint));
    }
    let body = audit.into_solid().expect("partitioned periodic cylinder admits closed material");
    let directions = [[0., 0., 1.], [1., 0.317, 0.173]];
    for (point, inside) in [([0., 0., 1.], true), ([2., 0., 1.], false)] {
        assert_eq!(
            body.classify_point(point, &directions, 10000, 100000).unwrap().parity,
            Some(inside),
        );
    }
}

#[test]
fn exact_periodic_edge_lift_crosses_the_native_seam_in_both_directions() {
    use cad_predicates::BezierIdentity::{Different, Equal};
    use nurbs_core::{curve::Curve, curve_surface_agreement::verify_exact};

    let model = full_periodic_cylinder::source();
    let surface = &model.faces[0].surface;
    let profile = &model.edges[0].curve;
    let mut edge = Curve {
        degree: 2,
        knots: vec![3., 3., 3., 4., 4., 5., 5., 5.],
        control_points: [6, 7, 0, 1, 2].map(|i| {
            let mut p = profile.control_points[i].clone();
            p[2] = 1.;
            p
        }).to_vec(),
        weights: [6, 7, 0, 1, 2].map(|i| profile.weights[i]).to_vec(),
        periodic: false,
    };
    let pcurve = Curve::from_polyline(vec![vec![3., 0.5], vec![5., 0.5]]).unwrap();
    for tile in [-1., 0., 1.] {
        let mut lifted = pcurve.clone();
        for uv in &mut lifted.control_points {
            uv[0] += 4. * tile;
        }
        for reversed in [false, true] {
            let trace = if reversed { lifted.reverse().unwrap() } else { lifted.clone() };
            let proof = verify_exact(&edge, &trace, surface, reversed, 100000).unwrap().unwrap();
            assert_eq!(proof.outcome, Equal, "tile={tile}, reversed={reversed}");
        }
    }
    let proof = nurbs_core::curve_surface_agreement::verify_exact_trimmed(
        &edge, &pcurve, surface, false, [3.5, 4.5], [0.25, 0.75], 100000,
    ).unwrap().unwrap();
    assert_eq!(proof.outcome, Equal);
    let ruling = Curve::from_polyline(vec![vec![0., 1., 0.5], vec![0., 1., 1.5]]).unwrap();
    let lifted = Curve::from_polyline(vec![vec![5., 0.25], vec![5., 0.75]]).unwrap();
    let proof = verify_exact(&ruling, &lifted, surface, false, 100000).unwrap().unwrap();
    assert_eq!(proof.outcome, Equal);
    edge.control_points[3][2] += 0.25;
    let proof = verify_exact(&edge, &pcurve, surface, false, 100000).unwrap().unwrap();
    assert_eq!(proof.outcome, Different);
}

#[test]
fn paired_outer_seam_preserves_a_periodic_hole_across_both_sides() {
    use brep_core::face_domain::{FaceDomain, audit_trim_regions};
    use nurbs_core::trim_domain::Location;

    let model = perforated_periodic_cylinder::source([3., 5.], [0.25, 0.75]);
    let audit = audit_trim_regions(&model, 1e-8, 1000, 10000, 100000).unwrap();
    assert!(audit.all_valid, "{:?}", audit.faces.iter().map(|entry|
        entry.as_ref().map(|r| (r.valid, r.reason))).collect::<Vec<_>>());
    let exact = brep_core::boundary_agreement::verify_exact(&model, 1_000_000).unwrap();
    assert!(exact.all_equal && exact.all_joins_exact, "{:?}", exact.uses);
    let wall = FaceDomain::new(&model, 0, 1e-8).unwrap();
    let patch = FaceDomain::new(&model, 3, 1e-8).unwrap();
    for u in [0.5, 3.5] {
        let uv = [[u; 2], [0.5; 2]];
        assert_eq!(wall.classify(uv, 10000).unwrap().location, Location::Outside);
        assert_eq!(patch.classify(uv, 10000).unwrap().location, Location::Inside);
    }
    let uv = [[2.; 2], [0.5; 2]];
    assert_eq!(wall.classify(uv, 10000).unwrap().location, Location::Inside);
    assert_eq!(patch.classify(uv, 10000).unwrap().location, Location::Outside);
    assert!(!wall.on_linear_boundary([[4.; 2], [0., 0.25]]));
    let solid = solid::qualify(model.clone(), policy()).unwrap();
    let boundary = &solid.geometry().boundary;
    assert!(solid.solid().is_some(), "charts={:?}, pairs={:?}, orientation={:?}",
        boundary.intersections.faces.faces.iter().map(|f| f.absence_proven()).collect::<Vec<_>>(),
        boundary.intersections.pairs.pairs.iter().map(|p| (p.faces, p.reason)).collect::<Vec<_>>(),
        solid.geometry().orientations.iter().map(|o| o.outward).collect::<Vec<_>>());
    let rim = boundary.hull_contacts.iter().find(|contact| contact.faces == [0, 3]).unwrap();
    assert_eq!(rim.edges, [6, 5, 4, 3]);
    let body = solid.solid().unwrap();
    for (point, inside) in [([0., 0., 1.], true), ([2., 0., 1.], false)] {
        // The oblique ray exits through the lifted patch and avoids the UV seam.
        let report = body.classify_point(point, &[[1., 0.317, 0.173]], 10000, 100000).unwrap();
        assert_eq!(report.parity, Some(inside), "{report:?}");
    }
    let mut unpaired = model.clone();
    unpaired.loops[0].coedges[1].edge = 0;
    let err = FaceDomain::new(&unpaired, 0, 1e-8).err().unwrap();
    assert_eq!(err.code, "BREP_TRIM_DOMAIN");
}

#[test]
fn periodic_cylinder_intersects_a_stock_box_between_two_original_planes() {
    use brep_core::{root_model::{QualifiedRootShellPositiveFlux, RootPeriodicBandLimits, RootShellFluxLimits}, source_box};
    let policy = policy();
    let cylinder = solid::qualify(full_periodic_cylinder::source(), policy).unwrap().into_solid().unwrap();
    let stock_limits = source_box::Limits {
        operations: 100000,
        body: brep_core::source_body_restore::Limits {
            shell: brep_core::source_shell_restore::Limits {
                regions: brep_core::source_region_restore::Limits {
                    region: brep_core::trimmed_face_recipe::Limits {
                        pairs: 1000, region_cells: 10000, domain_cells: 100000, agreement_cells: 10000,
                    },
                    search_cells: 10000, point_checks: 10000, mapping_cells: 10000,
                    driver_cells: 10000, membership_cells: 10000, controls: 10000,
                    winding_cells: 10000, steps: 16,
                },
                exact_work: 1000000, driver_cells: 10000,
            },
            embedding: brep_core::source_shell_geometry::Limits {
                tolerance_uv: 1e-8, corners: 1000, spans: 10000, linear_cells: 10000,
                pairs: policy.geometry.boundary.contacts, exact_work: 1000000, driver_cells: 10000,
            },
            volume: brep_core::source_volume::Limits {
                axis: 2, origin: 0., absolute_error: 1e-6, tolerance_uv: 1e-8,
                cells: 10000, spans: 10000, domain_cells: 100000,
            },
        },
    };
    let stock_model = brep_core::cuboid([-2., -2., 0.5], [2., 2., 1.5]).unwrap();
    let stock = source_box::qualify(&stock_model, &stock_limits).unwrap();
    let limits = RootPeriodicBandLimits {
        max_chart_attempts: 64,
        max_orientation_probes: 128,
        max_chart_spans: 8192,
        max_contact_cells: 4096,
        flux: RootShellFluxLimits {
            axis: 2, origin: 0.5, max_cells: 2048, max_spans: 8192, max_depth: 16,
            winding: Default::default(),
        },
    };
    let result = QualifiedRootShellPositiveFlux::intersect_periodic_stock_band(
        &cylinder, &stock, Default::default(), limits,
    ).unwrap();
    let (model, mixed_bounds) = result.to_mixed_body_with_volume(
        brep_core::mixed_root_model::RootBoundaryVolumeLimits {
            axis: 2, origin: 1., absolute_error: 0.4,
            arc_subdivisions: 32, cells: 32768, spans: 131072,
            ..Default::default()
        },
    ).unwrap();
    let topology = model.topology();
    assert_eq!(topology.bodies.len(), 1);
    assert_eq!(topology.faces.len(), 3);
    assert_eq!(topology.edges.len(), 8);
    assert!(topology.boundary_edges().is_empty());
    assert!(topology.edges.iter().all(|edge| matches!(
        edge.curve, brep_core::mixed_root_model::MixedEdge::Root(_)
    )));
    let original = result.to_body().unwrap();
    let round_trip = model.to_root().unwrap();
    for (before, after) in original.topology().edges.iter().zip(&round_trip.topology().edges) {
        assert!(std::sync::Arc::ptr_eq(before.curve.curve(), after.curve.curve()));
        assert_eq!(before.curve.start().phase(), after.curve.start().phase());
        assert_eq!(before.curve.end().phase(), after.curve.end().phase());
    }
    let [lo, hi] = result.report().signed_bounds;
    assert!(lo > 0. && lo <= std::f64::consts::PI && std::f64::consts::PI <= hi);
    assert!(mixed_bounds[0] <= std::f64::consts::PI && std::f64::consts::PI <= mixed_bounds[1]);
    let lateral_model = brep_core::cuboid([0., -2., 0.5], [2., 2., 1.5]).unwrap();
    let lateral = source_box::qualify(&lateral_model, &stock_limits).unwrap();
    assert!(QualifiedRootShellPositiveFlux::intersect_periodic_stock_band(
        &cylinder, &lateral, Default::default(), limits,
    ).is_err());
}

#[test]
fn public_boolean_clips_an_original_periodic_cylinder_at_a_lateral_box_face() {
    let source = full_periodic_cylinder::source();
    let cutter = brep_core::cuboid([0., -2., -1.], [2., 2., 3.]).unwrap();
    for op in ["intersection", "difference"] {
        let result = brep_core::boolean::operations::boolean(&source, &cutter, op)
            .unwrap_or_else(|e| panic!("{op}: {e:?}"));
        let audit = solid::qualify(result, policy()).unwrap();
        let b = &audit.geometry().boundary;
        let body = audit.solid().unwrap_or_else(|| panic!(
            "{op}: trim={}, exact={}, charts={}, pairs={:?}, uses={:?}, orientation={:?}",
            b.trim.all_valid, b.agreement.all_equal, b.intersections.faces.all_faces_injective,
            b.intersections.pairs.pairs.iter().map(|p| (p.faces,p.reason)).collect::<Vec<_>>(),
            b.agreement.uses.iter().filter(|r| !r.decision.as_ref().is_some_and(|d|
                d.outcome == cad_predicates::BezierIdentity::Equal)).map(|r| (r.face,r.coedge,r.edge)).collect::<Vec<_>>(),
            audit.geometry().orientations.iter().map(|r| r.outward).collect::<Vec<_>>(),
        ));
        let expected = std::f64::consts::PI;
        let volume = body.volume_bounds(solid::VolumeLimits {
            axis: 2, origin: 1., absolute_error: 0.06,
            cells: 100000, spans: 200000, domain_cells: 200000,
            algebra: Default::default(),
        }).unwrap();
        let [lo, hi] = volume.positive_volume
            .unwrap_or_else(|| panic!("{op} volume: {} {:?}", volume.reason, volume.signed_bounds));
        assert!(lo <= expected && expected <= hi, "{op}: [{lo}, {hi}]");
        for (x, inside) in [(0.5, op == "intersection"), (-0.5, op == "difference")] {
            assert_eq!(
                body.classify_point([x, 0., 1.], &[[0., 0., 1.]], 10000, 100000).unwrap().parity,
                Some(inside),
            );
        }
    }
}

#[test]
fn compound_boolean_clips_one_periodic_body_and_preserves_the_other() {
    let source = full_periodic_cylinder::source();
    let remote = brep_core::transform::affine(&source, [
        [1., 0., 0., 10.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ]).unwrap();
    let stock = brep_core::operations::boolean(&source, &remote, "union").unwrap();
    let cutter = brep_core::cuboid([0., -2., 0.], [2., 2., 2.]).unwrap();
    let pi = std::f64::consts::PI;
    for (op, bodies, expected) in [
        ("intersection", 1, pi),
        ("difference", 2, 3. * pi),
        ("union", 2, 16. + 3. * pi),
        ("xor", 3, 16. + 2. * pi),
    ] {
        let result = brep_core::operations::boolean(&stock, &cutter, op)
            .unwrap_or_else(|error| panic!("{op}: {error}"));
        assert_eq!(result.bodies.len(), bodies, "{op}");
        assert!(brep_topology::explorer::boundary_edges(&result.0).is_empty());
        assert_eq!(result.faces.iter().any(|face| face.surface == remote.faces[0].surface), bodies > 1);
        let set = solid::qualify_material_set(result, policy()).unwrap();
        let mut total = [0., 0.];
        for body in set.components() {
            let volume = body.volume_bounds(solid::VolumeLimits {
                axis: 0, origin: 0., absolute_error: 0.1,
                cells: 200_000, spans: 300_000, domain_cells: 300_000,
                algebra: Default::default(),
            }).unwrap();
            let [lo, hi] = volume.positive_volume.expect(volume.reason);
            total[0] = (total[0] + lo).next_down();
            total[1] = (total[1] + hi).next_up();
        }
        assert!((total[0]..=total[1]).contains(&expected), "{op}: {total:?}");
    }
}

#[test]
fn compound_boolean_excludes_an_oblique_neighbor_with_overlapping_bounds() {
    let cylinder = full_periodic_cylinder::source();
    let oblique = brep_core::transform::affine(
        &brep_core::cuboid([11., -0.5, 0.], [12., 0.5, 3.]).unwrap(),
        [
            [1., 0., -4., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    ).unwrap();
    let stock = brep_core::operations::boolean(&cylinder, &oblique, "union").unwrap();
    let cutter = brep_core::cuboid([0., -2., 0.], [2., 2., 2.]).unwrap();
    for (op, bodies, expected) in [
        ("intersection", 1, std::f64::consts::PI),
        ("difference", 2, 3. + std::f64::consts::PI),
        ("union", 2, 19. + std::f64::consts::PI),
        ("xor", 3, 19.),
    ] {
        let result = brep_core::operations::boolean(&stock, &cutter, op)
            .unwrap_or_else(|error| panic!("{op}: {error}"));
        assert_eq!(result.bodies.len(), bodies, "{op}");
        assert_eq!(result.faces.iter().any(|face| face.surface == oblique.faces[0].surface), bodies > 1);
        let set = solid::qualify_material_set(result, policy()).unwrap();
        let mut total = [0., 0.];
        for body in set.components() {
            let volume = body.volume_bounds(solid::VolumeLimits {
                axis: 0, origin: 0., absolute_error: 0.1,
                cells: 200_000, spans: 300_000, domain_cells: 300_000,
                algebra: Default::default(),
            }).unwrap();
            let [lo, hi] = volume.positive_volume.expect(volume.reason);
            total[0] = (total[0] + lo).next_down();
            total[1] = (total[1] + hi).next_up();
        }
        assert!((total[0]..=total[1]).contains(&expected), "{op}: {total:?}");
    }
}

#[test]
fn lateral_boolean_preserves_a_dyadic_interior_cut_on_periodic_quadratics() {
    let mut source = full_periodic_cylinder::source();
    for edge in &mut source.edges {
        edge.curve.weights.fill(1.);
    }
    for face in &mut source.faces {
        for row in &mut face.surface.weights {
            row.fill(1.);
        }
    }
    for wire in &mut source.loops {
        for coedge in &mut wire.coedges {
            coedge.pcurve.weights.fill(1.);
        }
    }
    let cutter = brep_core::cuboid([0.75, -2., -1.], [2., 2., 3.]).unwrap();
    let result = brep_core::operations::boolean(&source, &cutter, "intersection").unwrap();
    let audit = solid::qualify(result, policy()).unwrap();
    let boundary = &audit.geometry().boundary;
    let body = audit.solid().unwrap_or_else(|| panic!(
        "trim={}, exact={}, pairs={:?}", boundary.trim.all_valid, boundary.agreement.all_equal,
        boundary.intersections.pairs.pairs.iter().map(|p| p.reason).collect::<Vec<_>>(),
    ));
    let mass = brep_core::analysis::mass_properties(body.model(), 1e-6, 200000).unwrap();
    assert!((mass.signed_volume_mm3 - 13. / 24.).abs() < 1e-6);
    for (x, inside) in [(0.875, true), (0.5, false)] {
        assert_eq!(
            body.classify_point([x, 0., 1.], &[[0., 0., 1.]], 10000, 100000).unwrap().parity,
            Some(inside),
        );
    }
}

fn policy() -> solid::AdmissionPolicy {
    solid::AdmissionPolicy {
        tolerance_uv: 1e-8,
        max_linear_cells: 100000,
        geometry: brep_core::volume_validity::Limits {
            boundary: brep_core::boundary_embedding::Limits {
                exact_work: 1000000,
                trim_pairs: 1000,
                trim_cells: 10000,
                trim_domain_cells: 100000,
                spans: 100,
                contacts: brep_core::face_contacts::Limits {
                    pairs: 1000,
                    cells: 10000,
                    domain_cells: 100000,
                    cells_per_pair: 16,
                    domain_cells_per_pair: 1000,
                },
            },
            nesting_pairs: 100,
            nesting_cells: 10000,
            nesting_domain_cells: 100000,
            orientation_cells: 10000,
            orientation_domain_cells: 100000,
            orientation_spans: 100,
        },
    }
}


#[test]
fn independent_open_ss_networks_complete_both_intersection_bodies() {
    use brep_core::ss_face_membership as trim;
    use nurbs_core::ss_intersection as ss;

    let originals = open_ss_intersection_operands();
    let solids = originals.each_ref().map(|model| {
        let translated = brep_core::transform::affine(model, [
            [1., 0., 0., 4.], [0., 1., 0., 0.],
            [0., 0., 1., 0.], [0., 0., 0., 1.],
        ]).unwrap();
        let combined = brep_core::operations::boolean(model, &translated, "union").unwrap();
        let mut admission_policy = policy();
        admission_policy.geometry.boundary.contacts.cells_per_pair = 1024;
        admission_policy.geometry.boundary.contacts.domain_cells_per_pair = 10_000;
        let admission = solid::qualify(combined, admission_policy).unwrap();
        assert_eq!(admission.candidate().bodies.len(), 2);
        let geometry = admission.geometry();
        admission.solid().unwrap_or_else(|| {
            panic!(
                "Multi-body source admission failed: trim={}, edges={}, pairs={:?}, orientation={:?}",
                geometry.boundary.trim.all_valid,
                geometry.boundary.agreement.all_equal,
                geometry.boundary.intersections.pairs.pairs.iter()
                    .map(|pair| (pair.faces, pair.reason)).collect::<Vec<_>>(),
                geometry.orientations.iter().map(|shell| shell.outward).collect::<Vec<_>>(),
            )
        }).clone()
    });
    let operands = solids.each_ref();
    let face_pairs = [[1, 1], [7, 7]];
    let sources = face_pairs.map(|[a, b]| ss::FiberSources::new(
        &solids[0].model().faces[a].surface, &solids[1].model().faces[b].surface,
    ).unwrap());
    let branches = sources.each_ref().map(|source| {
        ss::qualify_quadratic_graph_ss(source, Default::default()).unwrap()
    });
    let roots = std::array::from_fn::<_, 2, _>(|i| {
        trim::qualify_coedge_roots(
            &branches[i],
            [(solids[0].model(), face_pairs[i][0]), (solids[1].model(), face_pairs[i][1])],
            1e-8, Default::default(),
        ).unwrap()
    });
    let representatives = roots.each_ref().map(|roots| {
        trim::qualify_cut_representatives(roots, Default::default()).unwrap()
    });
    let inputs = representatives.each_ref().map(|reps| {
        trim::partition_cut_representatives(reps, Default::default()).unwrap()
    });
    let networks = inputs.each_ref().map(|input| {
        trim::discover_open_ss_network(input, 0, Default::default(), Default::default())
            .unwrap().unwrap()
    });
    let directions = [[0., 0., 1.], [1., 0.317, 0.173], [0.239, 1., 0.419]];
    let repair = solid::ShellRepairPolicy {
        establish_forest: policy(), establish_orientation: policy(), readmit: policy(),
    };
    let results = networks[0].complete_source_intersection_with_networks(
        &[&networks[1]], operands, &directions, Default::default(),
        trim::OpenSSIntersectionCompletionLimits {
            face_pairs: 100, polygon_tests_per_pair: 256, rim_pairs: 128,
        },
        repair,
    ).unwrap();
    assert_eq!(results.len(), 2);
    for result in results {
        let model = result.model();
        assert_eq!(model.bodies.len(), 1);
        assert_eq!(model.faces.len(), 7);
        assert!(brep_topology::explorer::boundary_edges(&model.0).is_empty());
        let volume = result.volume_bounds(solid::VolumeLimits {
            axis: 2, origin: 0., absolute_error: 1e-4, cells: 100_000, spans: 100_000,
            domain_cells: 100_000, algebra: Default::default(),
        }).unwrap().positive_volume.unwrap();
        assert!(volume[0] <= 0.875 && 0.875 <= volume[1]);
    }
}

#[test]
fn open_ss_network_selects_boolean_material_inside_its_actual_descendants() {
    use brep_core::ss_face_membership as trim;
    use nurbs_core::ss_intersection as ss;
    let [a, b] = open_ss_intersection_operands();
    let [a, b] = [a, b].map(|model| solid::qualify(model, policy()).unwrap().into_solid().unwrap());
    let face = 1;
    let source = ss::FiberSources::new(&a.model().faces[face].surface, &b.model().faces[face].surface).unwrap();
    let branches = ss::qualify_quadratic_graph_ss(&source, Default::default()).unwrap();
    let roots = trim::qualify_coedge_roots(
        &branches, [(a.model(), face), (b.model(), face)], 1e-8, Default::default(),
    ).unwrap();
    let reps = trim::qualify_cut_representatives(&roots, Default::default()).unwrap();
    let input = trim::partition_cut_representatives(&reps, Default::default()).unwrap();
    let network = trim::discover_open_ss_network(&input, 0, Default::default(), Default::default())
        .unwrap().unwrap();
    let directions = [[0., 0., 1.], [1., 0.317, 0.173], [0.239, 1., 0.419]];
    let query = solid::BooleanFace {
        solids: [&a, &b], face,
        side: solid::BooleanSourceSide::First, operation: solid::BooleanMaterialOp::Intersection,
    };
    assert_eq!(network.faces()[0].len(), 2);
    let automatic = network.discover_boolean_descendants(query, &directions, Default::default()).unwrap();
    let xor = solid::BooleanFace { operation: solid::BooleanMaterialOp::Xor, ..query };
    let automatic_xor = network.discover_boolean_descendants(xor, &directions, Default::default()).unwrap();
    assert_eq!(automatic.iter().map(|&(piece, _)| piece).collect::<Vec<_>>(), network.faces()[0]);
    assert_eq!(automatic_xor.len(), 2);
    assert!(network.discover_boolean_descendants(query, &directions, solid::BooleanFaceSeedLimits {
        domain_cells: 1, ..Default::default()
    }).is_err());
    for (u, expected) in [([0.125, 0.25], false), ([0.75, 0.875], true)] {
        let area = [u, [0.25, 0.75]];
        let reports: Vec<_> = network.faces()[0].iter().map(|&piece| {
            network.qualify_boolean_rectangle(query, piece, area, &directions, Default::default())
        }).collect();
        let mut proved = reports.iter().filter_map(|result| result.as_ref().ok());
        let report = proved.next().unwrap_or_else(|| panic!(
            "No material proof for {area:?}: {:?}",
            reports.iter().filter_map(|result| result.as_ref().err()).collect::<Vec<_>>(),
        ));
        assert!(proved.next().is_none());
        assert_eq!(report.retain(), expected);
        report.reverify().unwrap();
        let region: Vec<_> = network.faces()[0].iter().filter_map(|&piece| {
            network.qualify_boolean_descendant(query, piece, area, &directions, Default::default()).ok()
        }).collect();
        let disposition = if expected {
            solid::BooleanFaceDisposition::Keep
        } else {
            solid::BooleanFaceDisposition::Discard
        };
        assert_eq!(region, [disposition]);
        let piece = automatic.iter().find(|&&(_, result)| result == disposition).unwrap().0;
        assert_eq!(
            network.qualify_boolean_descendant(query, piece, area, &directions, Default::default()).unwrap(),
            disposition,
        );
        let xor_regions: Vec<_> = network.faces()[0].iter().filter_map(|&piece| {
            network.qualify_boolean_descendant(xor, piece, area, &directions, Default::default()).ok()
        }).collect();
        let xor_disposition = if expected {
            solid::BooleanFaceDisposition::Reverse
        } else {
            solid::BooleanFaceDisposition::Keep
        };
        assert_eq!(xor_regions, [xor_disposition]);
        assert!(automatic_xor.contains(&(piece, xor_disposition)));
    }
    for &piece in &network.faces()[0] {
        assert!(network.qualify_boolean_rectangle(
            query, piece, [[0.375, 0.625], [0.25, 0.75]], &directions, Default::default(),
        ).is_err());
    }
    let other = solid::BooleanFace { side: solid::BooleanSourceSide::Second, ..query };
    let selected = network.discover_boolean_descendants(other, &directions, Default::default()).unwrap();
    assert_eq!(selected.len(), 2);
    for (piece, disposition) in selected {
        let domain = brep_core::face_domain::FaceDomain::new(&network.models()[1], piece, 1e-8).unwrap();
        let left = domain.classify([[0.25; 2], [0.5; 2]], 10_000).unwrap();
        let expected = if left.location == nurbs_core::trim_domain::Location::Inside {
            solid::BooleanFaceDisposition::Keep
        } else {
            assert_eq!(left.location, nurbs_core::trim_domain::Location::Outside);
            solid::BooleanFaceDisposition::Discard
        };
        assert_eq!(disposition, expected);
        assert_eq!(network.models()[1].faces[piece].surface, b.model().faces[face].surface);
    }
    for operation in [solid::BooleanMaterialOp::Intersection, solid::BooleanMaterialOp::Union] {
        let seams = network.qualify_boolean_seams([&a, &b], operation, &directions, Default::default()).unwrap();
        assert_eq!(seams.len(), 1);
        let [left, right] = seams[0];
        assert_eq!([left.model, right.model], [0, 1]);
        assert_ne!(left.reversed, right.reversed);
        assert_eq!(network.models()[0].edges[left.edge].curve, network.models()[1].edges[right.edge].curve);
        let selection = network.discover_boolean_descendants(
            solid::BooleanFace { operation, ..query }, &directions, Default::default(),
        ).unwrap();
        assert!(selection.contains(&(left.face, solid::BooleanFaceDisposition::Keep)));
    }
    let xor_seams = network.qualify_boolean_seams(
        [&a, &b], solid::BooleanMaterialOp::Xor, &directions, Default::default(),
    ).unwrap();
    let difference = network.qualify_boolean_seams(
        [&a, &b], solid::BooleanMaterialOp::Difference, &directions, Default::default(),
    ).unwrap();
    assert_eq!(xor_seams.len(), 2);
    assert_eq!(&xor_seams[..1], difference);
    let other_xor = network.discover_boolean_descendants(
        solid::BooleanFace { side: solid::BooleanSourceSide::Second, ..xor },
        &directions, Default::default(),
    ).unwrap();
    for (index, [left, right]) in xor_seams.iter().enumerate() {
        assert_ne!(left.reversed, right.reversed);
        let [keep, reverse] = [solid::BooleanFaceDisposition::Keep, solid::BooleanFaceDisposition::Reverse];
        assert!(automatic_xor.contains(&(left.face, if index == 0 { keep } else { reverse })));
        assert!(other_xor.contains(&(right.face, if index == 0 { reverse } else { keep })));
    }
    for side in 0..2 {
        assert_eq!(xor_seams[0][side].edge, xor_seams[1][side].edge);
        assert_ne!(xor_seams[0][side].face, xor_seams[1][side].face);
    }
    for (operation, count) in [
        (solid::BooleanMaterialOp::Intersection, 1),
        (solid::BooleanMaterialOp::Union, 1),
        (solid::BooleanMaterialOp::Difference, 1),
        (solid::BooleanMaterialOp::Xor, 2),
    ] {
        let patches = network.sew_boolean_patches(
            [&a, &b], operation, &directions, Default::default(),
        ).unwrap();
        assert_eq!(patches.len(), count);
        for patch in patches {
            patch.validate().unwrap();
            assert_eq!(patch.faces.len(), 2);
            assert_eq!(patch.shells.len(), 1);
            assert!(!patch.shells[0].closed);
            let first = &patch.loops[patch.faces[0].outer].coedges;
            let second = &patch.loops[patch.faces[1].outer].coedges;
            let shared: Vec<_> = first.iter().filter(|c| second.iter().any(|d| d.edge == c.edge)).collect();
            assert_eq!(shared.len(), 1);
            assert_eq!(patch.edges[shared[0].edge].curve, network.models()[0].edges[xor_seams[0][0].edge].curve);
        }
    }
    let reference = brep_core::extrude_polygon(
        &[[0., -1.], [1., -1.], [1., 0.], [0.5, 0.], [0., -0.5]], 0., 1.,
    ).unwrap();
    let reference = brep_core::transform::affine(&reference, [
        [1., 0., 0., 0.], [0., 0., -1., 1.],
        [0., 1., 0., 0.], [0., 0., 0., 1.],
    ]).unwrap();
    let remaining: Vec<_> = reference.faces.iter().enumerate()
        .filter(|(_, face)| face.surface.control_points.iter().flatten().any(|p| p[2] == -1.))
        .map(|(index, _)| index).collect();
    assert_eq!(remaining.len(), 5);
    let completion = [open_patch(&reference, &remaining)];
    let mixed_patches = network.sew_mixed_boolean_patches(
        [&a, &b], solid::BooleanMaterialOp::Intersection, &directions, Default::default(),
    ).unwrap();
    let [mixed_patch] = mixed_patches.as_slice() else {
        panic!("Expected one open SS intersection patch");
    };
    let mixed_completion = brep_core::mixed_root_model::MixedBrep::from_active_edge_model(
        &completion[0],
    ).unwrap();
    let mixed_sources = [mixed_patch, &mixed_completion].map(|model| {
        let selected = model.topology().shells.iter()
            .flat_map(|shell| shell.faces.iter().cloned()).collect();
        (model, selected)
    });
    let (mixed_result, maps) = brep_core::mixed_root_model::MixedBrep::sew_retained_faces_automatic(
        &mixed_sources, 4096, 1e-9,
    ).unwrap();
    assert_eq!(mixed_result.topology().shells.len(), 1);
    assert!(mixed_result.topology().boundary_edges().is_empty());
    let flux = mixed_result.signed_resewn_shell_volume(
        0, &[(mixed_patch, &maps[0], None), (&mixed_completion, &maps[1], None)], 1e-9,
        brep_core::mixed_root_model::RootBoundaryVolumeLimits {
            axis: 2, absolute_error: 0.01, cells: 65_536, spans: 131_072,
            ..Default::default()
        },
    ).unwrap();
    assert!(flux.accuracy_proven, "{flux:?}");
    let [lo, hi] = flux.signed_bounds.unwrap();
    assert!(lo > 0. && (lo..=hi).contains(&0.875), "{flux:?}");
    let shell = solid::ShellRepairPolicy {
        establish_forest: policy(), establish_orientation: policy(), readmit: policy(),
    };
    // The two directed differences at the SS rim are triangular prisms.
    // The deeper component of B−A is detached from this rim.
    let remaining_wedge = |section: &[[f64; 2]]| {
        let wedge = brep_core::extrude_polygon(section, 0., 1.).unwrap();
        let wedge = brep_core::transform::affine(&wedge, [
            [1., 0., 0., 0.], [0., 0., -1., 1.],
            [0., 1., 0., 0.], [0., 0., 0., 1.],
        ]).unwrap();
        let remaining: Vec<_> = wedge.faces.iter().enumerate().filter_map(|(id, face)| {
            let poles = || face.surface.control_points.iter().flatten();
            (!poles().all(|p| p[2] == 0.)
                && !poles().all(|p| p[2] == p[0] - 0.5)).then_some(id)
        }).collect();
        assert_eq!(remaining.len(), 3);
        open_patch(&wedge, &remaining)
    };
    let a_only = [remaining_wedge(&[[0., -0.5], [0.5, 0.], [0., 0.]])];
    let b_only = [remaining_wedge(&[[0.5, 0.], [1., 0.], [1., 0.5]])];
    let [difference_completion, xor_completion] = [
        vec![a_only.as_slice()],
        vec![a_only.as_slice(), b_only.as_slice()],
    ];
    for (operation, completion) in [
        (solid::BooleanMaterialOp::Difference, difference_completion),
        (solid::BooleanMaterialOp::Xor, xor_completion),
    ] {
        let results = network.discover_selected_ss_solids_with_networks(
            &[], [&a, &b], operation, &directions, Default::default(),
            &completion, 32, shell,
        ).unwrap();
        let automatic = network.complete_source_boolean_with_networks(
            &[], [&a, &b], operation, &directions, Default::default(),
            trim::OpenSSIntersectionCompletionLimits {
                face_pairs: completion.len() * 25, polygon_tests_per_pair: 256, rim_pairs: 64,
            },
            shell,
        ).unwrap_or_else(|error| panic!("Automatic {operation:?}: {error:?}"));
        assert_eq!(results.len(), completion.len());
        assert_eq!(automatic.len(), completion.len());
        for result in results.into_iter().chain(automatic) {
            assert_eq!(result.model().bodies.len(), 1);
            assert!(brep_topology::explorer::boundary_edges(&result.model().0).is_empty());
            let volume = result.volume_bounds(solid::VolumeLimits {
                axis: 2, origin: 0., absolute_error: 1e-4, cells: 100_000, spans: 100_000,
                domain_cells: 100_000, algebra: Default::default(),
            }).unwrap().positive_volume.unwrap();
            assert!(volume[0] <= 0.125 && 0.125 <= volume[1]);
        }
    }
    let union_outline = brep_core::extrude_polygon(
        &[[0., -2.5], [1., -1.5], [1., 0.5], [0.5, 0.], [0., 0.]], 0., 1.,
    ).unwrap();
    let union_outline = brep_core::transform::affine(&union_outline, [
        [1., 0., 0., 0.], [0., 0., -1., 1.],
        [0., 1., 0., 0.], [0., 0., 0., 1.],
    ]).unwrap();
    let side_faces: Vec<_> = union_outline.faces.iter().enumerate().filter_map(|(id, face)| {
        let poles = || face.surface.control_points.iter().flatten();
        (!poles().all(|p| p[2] == 0.)
            && !poles().all(|p| p[2] == p[0] - 0.5)
            && !poles().all(|p| p[2] == p[0] - 2.5)).then_some(id)
    }).collect();
    assert_eq!(side_faces.len(), 4);
    let union_candidates = [
        open_patch(&union_outline, &side_faces),
        open_patch(b.model(), &[0]),
    ];
    let union = network.discover_selected_ss_solids_with_networks(
        &[], [&a, &b], solid::BooleanMaterialOp::Union, &directions,
        Default::default(), &[&union_candidates], 32, shell,
    ).unwrap();
    assert_eq!(union.len(), 1);
    assert_eq!(union[0].model().faces.len(), 7);
    assert!(brep_topology::explorer::boundary_edges(&union[0].model().0).is_empty());
    let union_volume = union[0].volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 0., absolute_error: 1e-4, cells: 100_000, spans: 200_000,
        domain_cells: 100_000, algebra: Default::default(),
    }).unwrap().positive_volume.unwrap();
    let expected_union = 2.125 + 1. / 36.;
    assert!(union_volume[0] <= expected_union && expected_union <= union_volume[1]);
    let automatic_union = network.complete_source_boolean_with_networks(
        &[], [&a, &b], solid::BooleanMaterialOp::Union, &directions,
        Default::default(), trim::OpenSSIntersectionCompletionLimits {
            face_pairs: 25, polygon_tests_per_pair: 256, rim_pairs: 64,
        },
        shell,
    ).unwrap();
    assert_eq!(automatic_union.len(), 1);
    assert!(brep_topology::explorer::boundary_edges(&automatic_union[0].model().0).is_empty());
    let volume = automatic_union[0].volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 0., absolute_error: 1e-4, cells: 100_000, spans: 200_000,
        domain_cells: 100_000, algebra: Default::default(),
    }).unwrap().positive_volume.unwrap();
    assert!(volume[0] <= expected_union && expected_union <= volume[1]);

    let assembled = network.assemble_selected_ss_solids(
        [&a, &b], solid::BooleanMaterialOp::Intersection, &directions, Default::default(),
        &[&completion], 32, shell,
    ).unwrap();
    assert_eq!(assembled.len(), 1);
    assert_eq!(assembled[0].model().faces.len(), 7);
    assert_eq!(assembled[0].model().bodies.len(), 1);
    assembled[0].reverify().unwrap();
    let volume = assembled[0].volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 0., absolute_error: 1e-4, cells: 100_000, spans: 100_000,
        domain_cells: 100_000, algebra: Default::default(),
    }).unwrap().positive_volume.unwrap();
    assert!(volume[0] <= 0.875 && 0.875 <= volume[1]);
    let mut candidates = vec![brep_core::cuboid([8.; 3], [9.; 3]).unwrap()];
    candidates.extend(remaining.iter().map(|&face| open_patch(&reference, &[face])));
    let discovered = network.discover_selected_ss_solids(
        [&a, &b], solid::BooleanMaterialOp::Intersection, &directions, Default::default(),
        &candidates, 32, shell,
    ).unwrap();
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].model().faces.len(), 7);
    assert_eq!(discovered[0].model().bodies.len(), 1);
    assert!(discovered[0].model().vertices.iter().all(|vertex| vertex.point[0] <= 1.));
    let mut mixed = network.discover_uncut_boolean_patches(
        [&a, &b], solid::BooleanMaterialOp::Intersection, &directions, Default::default(),
    ).unwrap();
    assert!(mixed.iter().any(|patch| patch.faces[0].surface == a.model().faces[0].surface));
    for axis in [0, 1] {
        for coordinate in [0., 1.] {
            let wall = |model: &brep_core::Model| {
                model.faces.iter().position(|face| {
                    face.surface.control_points.iter().flatten().all(|p| p[axis] == coordinate)
                }).unwrap()
            };
            let faces = [wall(a.model()), wall(b.model())];
            let patch = brep_core::boolean::operations::exact_coplanar_intersection_patch(
                [&a, &b], faces, 100,
            ).unwrap().unwrap();
            let source = &a.model().faces[faces[0]].surface;
            for coedge in &patch.loops[0].coedges {
                let [u, v] = [coedge.pcurve.control_points[0][0], coedge.pcurve.control_points[0][1]];
                let vertex = patch.edges[coedge.edge].vertices[0];
                assert_eq!(source.evaluate(u, v).unwrap().point.as_slice(), &patch.vertices[vertex].point);
            }
            if axis == 1 {
                assert_eq!(patch.vertices.len(), 5);
                assert!(patch.vertices.iter().any(|v| v.point == [0.5, coordinate, 0.]));
            }
            mixed.push(patch);
        }
    }
    let discovered = network.discover_selected_ss_solids(
        [&a, &b], solid::BooleanMaterialOp::Intersection, &directions, Default::default(),
        &mixed, 32, shell,
    ).unwrap();
    assert_eq!(discovered[0].model().faces.len(), 7);
    let inputs = [&a, &b];
    let selected = network.discover_selected_ss_solids_with_networks(
        &[], inputs, solid::BooleanMaterialOp::Intersection, &directions,
        Default::default(), &[&mixed], 32, shell,
    ).unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].model().0, discovered[0].model().0);
    let seed = network.sew_boolean_patches(
        inputs, solid::BooleanMaterialOp::Intersection, &directions, Default::default(),
    ).unwrap();
    let seed_ports: Vec<_> = brep_topology::explorer::boundary_edges(&seed[0].0)
        .into_iter().map(|edge| rim_ports(&seed[0], edge)).collect();
    let (slot, edge) = mixed.iter().enumerate().find_map(|(slot, patch)| {
        brep_topology::explorer::boundary_edges(&patch.0).into_iter().find(|&edge| {
            let [a, b] = rim_ports(patch, edge);
            let curve = &patch.edges[edge].curve;
            curve.degree == 1 && seed_ports.iter().any(|pair| *pair == [a, b] || *pair == [b, a])
        }).map(|edge| (slot, edge))
    }).unwrap();
    let mut split_candidates = mixed.clone();
    split_candidates[slot] = split_straight_rim(&mixed[slot], edge, 0.5);
    let aligned = network.discover_selected_ss_solids_with_networks(
        &[], inputs, solid::BooleanMaterialOp::Intersection, &directions,
        Default::default(), &[&split_candidates], 4096, shell,
    ).unwrap();
    assert_eq!(aligned.len(), 1);
    assert_eq!(aligned[0].model().edges.len(), selected[0].model().edges.len() + 1);
    assert!(brep_topology::explorer::boundary_edges(&aligned[0].model().0).is_empty());
    aligned[0].reverify().unwrap();
    assert!(network.discover_selected_ss_solids_with_networks(
        &[], inputs, solid::BooleanMaterialOp::Xor, &directions,
        Default::default(), &[&mixed], 32, shell,
    ).is_err());
    let volume = discovered[0].volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 0., absolute_error: 1e-4, cells: 100_000, spans: 100_000,
        domain_cells: 100_000, algebra: Default::default(),
    }).unwrap().positive_volume.unwrap();
    assert!(volume[0] <= 0.875 && 0.875 <= volume[1]);
    let limits = trim::OpenSSIntersectionCompletionLimits {
        face_pairs: 25, polygon_tests_per_pair: 100, rim_pairs: 32,
    };
    for restricted in [
        trim::OpenSSIntersectionCompletionLimits { face_pairs: 24, ..limits },
        trim::OpenSSIntersectionCompletionLimits { polygon_tests_per_pair: 8, ..limits },
    ] {
        let error = network.complete_source_intersection(
            [&a, &b], &directions, Default::default(), restricted, shell,
        ).err().expect("Completion must reject incomplete search");
        assert_eq!(error.code, "BREP_RESOURCE_LIMIT");
    }
    let shared_face = network.complete_source_intersection_with_networks(
        &[&network], [&a, &b], &directions, Default::default(), limits, shell,
    ).err().expect("An original face needs one partition owner");
    assert!(shared_face.message.contains("joint partition"));
    let automatic = network.complete_source_intersection(
        [&a, &b], &directions, Default::default(), limits, shell,
    ).unwrap();
    assert_eq!(automatic.len(), 1);
    let automatic = &automatic[0];
    assert_eq!(automatic.model().faces.len(), 7);
    assert_eq!(automatic.model().bodies.len(), 1);
    let volume = automatic.volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 0., absolute_error: 1e-4, cells: 100_000, spans: 100_000,
        domain_cells: 100_000, algebra: Default::default(),
    }).unwrap().positive_volume.unwrap();
    assert!(volume[0] <= 0.875 && 0.875 <= volume[1]);
    candidates.push(completion[0].clone());
    assert!(network.discover_selected_ss_solids(
        [&a, &b], solid::BooleanMaterialOp::Intersection, &directions, Default::default(),
        &candidates, 32, shell,
    ).is_err());
}
fn open_patch(source: &brep_core::Model, faces: &[usize]) -> brep_core::Model {
    let mut model = source.clone();
    model.faces = faces.iter().map(|&id| source.faces[id].clone()).collect();
    model.loops.clear();
    model.edges.clear();
    model.vertices.clear();
    let mut vertices = std::collections::BTreeMap::new();
    let mut edges = std::collections::BTreeMap::new();
    let mut loops = Vec::new();
    for face in &mut model.0.faces {
        let mut wire = source.loops[face.outer].clone();
        face.outer = loops.len();
        for coedge in &mut wire.coedges {
            coedge.edge = *edges.entry(coedge.edge).or_insert_with(|| {
                let mut edge = source.edges[coedge.edge].clone();
                edge.vertices = edge.vertices.map(|v| {
                    *vertices.entry(v).or_insert_with(|| {
                        let index = model.0.vertices.len();
                        model.0.vertices.push(source.vertices[v].clone());
                        index
                    })
                });
                let index = model.0.edges.len();
                model.0.edges.push(edge);
                index
            });
        }
        loops.push(wire);
    }
    model.loops = loops;
    model.shells[0].faces = faces.iter().map(|&id| &source.shells[0].faces[id]).enumerate()
        .map(|(face, use_)| brep_core::FaceUse { face, reversed: use_.reversed })
        .collect();
    model.shells[0].closed = false;
    model.bodies.clear();
    model.rebuild_topology_ids();
    model
}

#[test]
fn coplanar_intersection_preserves_split_regions_and_holes() {
    use brep_core::boolean::operations::exact_coplanar_intersection_patches;
    let make_solid = |model| {
        let mut proof = policy();
        proof.geometry.boundary.contacts.cells_per_pair = 128;
        let result = solid::qualify(model, proof).unwrap();
        assert!(result.solid().is_some(), "Boundary proof failed: equal {}, trim {}, pairs {:?}",
            result.geometry().boundary.agreement.all_equal, result.geometry().boundary.trim.all_valid,
            result.geometry().boundary.intersections.pairs.pairs.iter()
                .filter(|pair| pair.reason == "pair-unresolved").map(|pair| pair.faces).collect::<Vec<_>>());
        result.into_solid().unwrap()
    };
    let u_shape = make_solid(brep_core::extrude_polygon(&[
        [0., 0.], [4., 0.], [4., 4.], [3., 4.],
        [3., 1.], [1., 1.], [1., 4.], [0., 4.],
    ], 0., 1.).unwrap());
    let bar = make_solid(brep_core::cuboid([0., 2., 0.], [4., 4., 1.]).unwrap());
    let top = |s: &solid::QualifiedClosedSolid| {
        s.model().faces.iter().position(|f| {
            f.surface.control_points.iter().flatten().all(|p| p[2] == 1.)
        }).unwrap()
    };
    let patches = exact_coplanar_intersection_patches(
        [&u_shape, &bar], [top(&u_shape), top(&bar)], 4096,
    ).unwrap();
    let error = exact_coplanar_intersection_patches(
        [&u_shape, &bar], [top(&u_shape), top(&bar)], 64,
    ).unwrap_err();
    assert_eq!(error.code, "BREP_RESOURCE_LIMIT");
    assert_eq!(patches.len(), 2);
    let mut spans: Vec<_> = patches.iter().map(|patch| {
        assert_eq!(patch.vertices.len(), 4);
        assert!(patch.faces[0].holes.is_empty());
        patch.vertices.iter().fold([4_i32, 0], |[lo, hi], vertex| {
            let x = vertex.point[0] as i32;
            [lo.min(x), hi.max(x)]
        })
    }).collect();
    spans.sort_unstable();
    assert_eq!(spans, [[0, 1], [3, 4]]);

    let frame = make_solid(brep_core::extrude_polygon_with_holes(
        &[[0., 0.], [4., 0.], [4., 4.], [0., 4.]],
        &[vec![[1., 1.], [1., 3.], [3., 3.], [3., 1.]]],
        0., 1.,
    ).unwrap());
    let box_solid = make_solid(brep_core::cuboid([0.; 3], [4., 4., 1.]).unwrap());
    let patches = exact_coplanar_intersection_patches(
        [&frame, &box_solid], [top(&frame), top(&box_solid)], 4096,
    ).unwrap();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].faces[0].holes.len(), 1);
    assert_eq!(patches[0].vertices.len(), 8);
}

fn transpose_top_chart(mut model: brep_core::Model) -> brep_core::Model {
    let face = model.faces.iter().position(|f| {
        f.surface.control_points.iter().flatten().all(|p| p[2] == 1.)
    }).unwrap();
    let f = &mut model.faces[face];
    let surface = &mut f.surface;
    assert_eq!((surface.degree_u, surface.degree_v), (1, 1));
    let old = surface.control_points.clone();
    surface.control_points = (0..2).map(|i| (0..2).map(|j| old[j][i].clone()).collect()).collect();
    let knots = surface.knots_u.clone();
    surface.knots_u = std::mem::replace(&mut surface.knots_v, knots);
    let wires = std::iter::once(f.outer).chain(f.holes.iter().copied()).collect::<Vec<_>>();
    for wire in wires {
        let coedges = &mut model.loops[wire].coedges;
        coedges.reverse();
        for coedge in coedges {
            coedge.reversed = !coedge.reversed;
            coedge.pcurve = coedge.pcurve.reverse().unwrap();
            for point in &mut coedge.pcurve.control_points {
                point.swap(0, 1);
            }
        }
    }
    let use_ = model.shells.iter_mut().flat_map(|s| &mut s.faces).find(|u| u.face == face).unwrap();
    use_.reversed = !use_.reversed;
    model.rebuild_topology_ids();
    model
}

#[test]
fn coplanar_intersection_keeps_original_rational_boundary() {
    use brep_core::boolean::operations::exact_coplanar_intersection_patches;
    let mut proof = policy();
    proof.geometry.boundary.contacts.cells_per_pair = 128;
    let round = brep_core::cylinder(1., 1.).unwrap();
    let square = brep_core::cuboid([-2., -2., 0.], [2., 2., 1.]).unwrap();
    let disjoint = brep_core::cuboid([2., 2., 0.], [4., 4., 1.]).unwrap();
    let [round, square, disjoint] = [round, square, disjoint].map(|model| {
        solid::qualify(model, proof).unwrap().into_solid().unwrap()
    });
    let top = |s: &solid::QualifiedClosedSolid| s.model().faces.iter().position(|f| {
        f.surface.control_points.iter().flatten().all(|p| p[2] == 1.)
    }).unwrap();
    let patches = exact_coplanar_intersection_patches(
        [&square, &round], [top(&square), top(&round)], 100,
    ).unwrap();
    assert_eq!(patches.len(), 1);
    let patch = &patches[0];
    let cap = &round.model().faces[top(&round)];
    assert_eq!(patch.faces[0].surface, cap.surface);
    for (actual, original) in patch.loops[0].coedges.iter()
        .zip(&round.model().loops[cap.outer].coedges)
    {
        assert_eq!(actual.pcurve, original.pcurve);
        assert_eq!(patch.edges[actual.edge].curve, round.model().edges[original.edge].curve);
    }
    assert!(exact_coplanar_intersection_patches(
        [&round, &disjoint], [top(&round), top(&disjoint)], 100,
    ).unwrap().is_empty());
    let tube = solid::qualify(transpose_top_chart(brep_core::tube(2., 0.5, 1.).unwrap()), proof)
        .unwrap().into_solid().unwrap();
    let patches = exact_coplanar_intersection_patches(
        [&round, &tube], [top(&round), top(&tube)], 100,
    ).unwrap();
    assert_eq!(patches.len(), 1);
    let patch = &patches[0];
    assert_eq!(patch.faces[0].surface, cap.surface);
    assert_eq!(patch.faces[0].holes.len(), 1);
    let source_hole = tube.model().faces[top(&tube)].holes[0];
    for (actual, original) in patch.loops[patch.faces[0].holes[0]].coedges.iter()
        .zip(tube.model().loops[source_hole].coedges.iter().rev())
    {
        assert_eq!(patch.edges[actual.edge].curve, tube.model().edges[original.edge].curve);
    }
}

#[test]
fn coplanar_contact_splits_and_sews_exact_curve_fragments() {
    use brep_core::boolean::operations::exact_coplanar_intersection_patches;
    let mut proof = policy();
    proof.geometry.boundary.contacts.cells_per_pair = 128;
    let round = brep_core::cylinder(1., 1.).unwrap();
    let mut half_space = brep_core::cuboid([0., -2., 0.], [2., 2., 1.]).unwrap();
    let edge = half_space.edges.iter().position(|edge| edge.vertices.iter().all(|&v| {
        let p = half_space.vertices[v].point;
        p[0] == 0. && p[2] == 1.
    })).unwrap();
    half_space.edges[edge].curve = half_space.edges[edge].curve.insert(0.5, 1).unwrap();
    for coedge in half_space.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
        if coedge.edge == edge {
            coedge.pcurve = coedge.pcurve.insert(0.5, 1).unwrap();
        }
    }
    let top_face = half_space.faces.iter().position(|f| {
        f.surface.control_points.iter().flatten().all(|p| p[2] == 1.)
    }).unwrap();
    let face = &mut half_space.faces[top_face];
    face.surface.knots_v = vec![-1., -1., 2., 2.];
    for row in &mut face.surface.control_points {
        row[0][1] = -6.;
        row[1][1] = 6.;
    }
    let wire = face.outer;
    let use_ = half_space.loops[wire].coedges.iter_mut().find(|c| c.edge == edge).unwrap();
    let mut longer = use_.pcurve.clone();
    for p in &mut longer.control_points {
        p[1] = p[1] * 2. - 0.5;
    }
    *use_ = brep_core::Coedge::new(edge, use_.reversed, longer).with_trim(brep_topology::CoedgeTrim {
        curve_parameter: [0., 1.],
        pcurve_parameter: [0.25, 0.75],
        periodic_lift: [[0; 2]; 2],
    }).unwrap();
    half_space.rebuild_topology_ids();
    let tangent = brep_core::cuboid([1., -2., 0.], [3., 2., 1.]).unwrap();
    let [round, half_space, tangent] = [round, half_space, tangent].map(|model| {
        solid::qualify(model, proof).unwrap().into_solid().unwrap()
    });
    let top = |s: &solid::QualifiedClosedSolid| s.model().faces.iter().position(|f| {
        f.surface.control_points.iter().flatten().all(|p| p[2] == 1.)
    }).unwrap();
    let patches = exact_coplanar_intersection_patches(
        [&round, &half_space], [top(&round), top(&half_space)], 100,
    ).unwrap();
    assert_eq!(patches.len(), 1);
    let patch = &patches[0];
    assert_eq!(patch.edges.len(), 4);
    assert_eq!(patch.edges.iter().filter(|e| e.curve.degree == 2).count(), 2);
    let mut spans: Vec<_> = patch.edges.iter().filter(|e| e.curve.degree == 1).map(|edge| {
        let mut ends = edge.vertices.map(|i| patch.vertices[i].point[1]);
        ends.sort_by(f64::total_cmp);
        ends
    }).collect();
    spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(spans, [[-1., 0.], [0., 1.]]);
    // The vertical clipping edge reaches y=-1 at a third of its span.
    let rational_clock = solid::qualify(
        brep_core::cuboid([0., -2., 0.], [2., 1., 1.]).unwrap(), proof,
    ).unwrap().into_solid().unwrap();
    let patches = exact_coplanar_intersection_patches(
        [&round, &rational_clock], [top(&round), top(&rational_clock)], 100,
    ).unwrap();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].edges.len(), 3);
    let closing = patches[0].edges.iter().find(|edge| edge.curve.degree == 1).unwrap();
    assert_eq!(closing.curve.domain(), [0., 1.]);
    let mut y = closing.vertices.map(|v| patches[0].vertices[v].point[1]);
    y.sort_by(f64::total_cmp);
    assert_eq!(y, [-1., 1.]);
    assert!(exact_coplanar_intersection_patches(
        [&round, &tangent], [top(&round), top(&tangent)], 100,
    ).unwrap().is_empty());
}

#[test]
fn coplanar_contact_opens_one_rational_hole_and_keeps_another() {
    use brep_core::boolean::operations::exact_coplanar_intersection_patches;
    use nurbs_core::curve::Curve;
    let outer = vec![Curve::from_polyline(vec![
        vec![-4., -4.], vec![4., -4.], vec![4., 4.], vec![-4., 4.], vec![-4., -4.],
    ]).unwrap()];
    let hole = |x: f64| {
        let corners = [[0.5, 0.], [0., -0.5], [-0.5, 0.], [0., 0.5]];
        (0..4).map(|i| {
            let [ax, ay] = corners[i];
            let [bx, by] = corners[(i + 1) % 4];
            Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                control_points: vec![vec![x + ax, ay], vec![x + ax + bx, ay + by], vec![x + bx, by]],
                weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
                periodic: false,
            }
        }).collect::<Vec<_>>()
    };
    let frame = brep_core::prism::extrude(&[outer, hole(0.), hole(2.5)], 0., 1.).unwrap();
    let mut clip = transpose_top_chart(brep_core::cuboid([0., -4., 0.], [8., 4., 1.]).unwrap());
    let top_edge = clip.edges.iter().position(|edge| edge.vertices.iter().all(|&v| {
        let p = clip.vertices[v].point;
        p[1] == 4. && p[2] == 1.
    })).unwrap();
    clip.edges[top_edge].curve = clip.edges[top_edge].curve.insert(0.5, 1).unwrap();
    for coedge in clip.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
        if coedge.edge == top_edge {
            coedge.pcurve = coedge.pcurve.insert(0.5, 1).unwrap();
        }
    }
    clip.rebuild_topology_ids();
    let mut proof = policy();
    proof.geometry.boundary.contacts.cells_per_pair = 256;
    let [frame, clip] = [frame, clip].map(|model| {
        solid::qualify(model, proof).unwrap().into_solid().unwrap()
    });
    let top = |s: &solid::QualifiedClosedSolid| s.model().faces.iter().position(|f| {
        f.surface.control_points.iter().flatten().all(|p| p[2] == 1.)
    }).unwrap();
    let patches = exact_coplanar_intersection_patches(
        [&frame, &clip], [top(&frame), top(&clip)], 4096,
    ).unwrap();
    assert_eq!(patches.len(), 1);
    let patch = &patches[0];
    let face = &patch.faces[0];
    assert_eq!(face.holes.len(), 1);
    let curved = |wire: usize| patch.loops[wire].coedges.iter()
        .filter(|c| patch.edges[c.edge].curve.degree == 2).count();
    assert_eq!(curved(face.outer), 2);
    assert_eq!(curved(face.holes[0]), 4);
    for y in [-4., 4.] {
        let edges: Vec<_> = patch.edges.iter().filter(|edge| {
            edge.vertices.iter().all(|&v| patch.vertices[v].point[1] == y)
        }).collect();
        assert_eq!(edges.len(), 1);
        let mut x = edges[0].vertices.map(|v| patch.vertices[v].point[0]);
        x.sort_by(f64::total_cmp);
        assert_eq!(x, [0., 4.]);
    }
}

#[test]
fn coplanar_intersection_resolves_whole_shared_rational_spans() {
    use brep_core::boolean::operations::exact_coplanar_intersection_patches;
    let cylinder = brep_core::cylinder(1., 1.).unwrap();
    let mut equivalent = transpose_top_chart(cylinder.clone());
    let top = |m: &brep_core::Model| m.faces.iter().position(|f| {
        f.surface.control_points.iter().flatten().all(|p| p[2] == 1.)
    }).unwrap();
    let wire = equivalent.faces[top(&equivalent)].outer;
    for coedge in &mut equivalent.loops[wire].coedges {
        for w in &mut coedge.pcurve.weights {
            *w *= 2.;
        }
        for knot in &mut coedge.pcurve.knots {
            *knot = 2. + *knot * 4.;
        }
    }
    equivalent.rebuild_topology_ids();
    let annulus = brep_core::tube(2., 1., 1.).unwrap();
    let mut proof = policy();
    proof.geometry.boundary.contacts.cells_per_pair = 128;
    let [cylinder, equivalent, annulus] = [cylinder, equivalent, annulus].map(|model| {
        solid::qualify(model, proof).unwrap().into_solid().unwrap()
    });
    let patch = exact_coplanar_intersection_patches(
        [&cylinder, &equivalent], [top(cylinder.model()), top(equivalent.model())], 100,
    ).unwrap();
    assert_eq!(patch.len(), 1);
    assert_eq!(patch[0].edges.len(), 4);
    assert!(patch[0].edges.iter().all(|edge| edge.curve.degree == 2));
    assert!(exact_coplanar_intersection_patches(
        [&cylinder, &annulus], [top(cylinder.model()), top(annulus.model())], 100,
    ).unwrap().is_empty());
}

#[test]
fn closed_solid_coplanar_intersection_compares_shared_arcs_across_source_knots() {
    use brep_core::boolean::operations::exact_coplanar_intersection_patches;
    use nurbs_core::curve::Curve;
    let arc = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![-1., 0.], vec![0., -2.], vec![1., 0.]],
        weights: vec![1.; 3],
        periodic: false,
    };
    let remainder = Curve::from_polyline(vec![
        vec![1., 0.], vec![2., 0.], vec![2., -2.], vec![3., -2.],
        vec![3., 2.], vec![-1., 2.], vec![-1., 0.],
    ]).unwrap();
    let with_knot = arc.insert(0.5, 2).unwrap();
    let split = brep_core::prism::extrude(&[vec![with_knot, remainder.clone()]], 0., 1.).unwrap();
    let mut joined = brep_core::prism::extrude(&[vec![arc, remainder]], 0., 1.).unwrap();
    for edge in &mut joined.edges {
        if edge.curve.degree == 2 {
            edge.curve = edge.curve.insert(0.5, 2).unwrap();
        }
    }
    for coedge in joined.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
        if coedge.pcurve.degree == 2 {
            coedge.pcurve = coedge.pcurve.insert(0.5, 2).unwrap();
        }
    }
    joined.rebuild_topology_ids();
    let mut proof = policy();
    proof.geometry.boundary.contacts.cells_per_pair = 256;
    let qualify = |model| {
        let admission = solid::qualify(model, proof).unwrap();
        assert!(admission.geometry().boundary.agreement.all_equal);
        admission.into_solid().expect("Source prism needs continuous material proof")
    };
    let [joined, split] = [qualify(joined), qualify(split)];
    let top = |m: &brep_core::Model| m.faces.iter().position(|f| {
        f.surface.control_points.iter().flatten().all(|p| p[2] == 1.)
    }).unwrap();
    let patches = exact_coplanar_intersection_patches(
        [&joined, &split], [top(joined.model()), top(split.model())], 256,
    ).unwrap();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].edges.len(), 8);
    assert_eq!(patches[0].edges.iter().filter(|edge| edge.curve.degree == 2).count(), 2);
    assert!(patches[0].vertices.iter().any(|v| v.point == [0., -1., 1.]));
}

#[test]
fn exact_patch_sewing_reverses_a_periodic_rim_clock() {
    let source = full_periodic_cylinder::source();
    let wall = open_patch(&source, &[0]);
    let mut cap = open_patch(&source, &[1]);
    assert!(cap.edges[0].curve.periodic);
    cap.edges[0].curve = cap.edges[0].curve.reverse().unwrap();
    cap.loops[0].coedges[0].reversed ^= true;
    cap.rebuild_topology_ids();
    let top = open_patch(&source, &[2]);

    let shell = solid::ShellRepairPolicy {
        establish_forest: policy(),
        establish_orientation: policy(),
        readmit: policy(),
    };
    let result = brep_core::ss_face_membership::assemble_exact_patch_solid(
        &[wall, cap, top], 8, shell,
    ).unwrap();
    assert_eq!(result.model().bodies.len(), 1);
    assert_eq!(result.model().faces.len(), 3);
    assert_eq!(result.model().edges.len(), 3);
    result.reverify().unwrap();
}

#[test]
fn exact_patch_sewing_aligns_a_periodic_rim_to_split_cap_arcs() {
    let source = full_periodic_cylinder::source();
    let mut cap = open_patch(&source, &[1]);
    for curve in [
        &mut cap.0.edges[0].curve,
        &mut cap.0.loops[0].coedges[0].pcurve,
    ] {
        curve.periodic = false;
        curve.control_points.pop();
        curve.weights.pop();
        curve.knots = vec![0., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4., 4.];
    }
    cap.rebuild_topology_ids();
    let extended_rim = cap.edges[0].curve.clone();
    let cut = brep_core::edge_partition::PcurveCut {
        wire: 0, coedge: 0, parameter: 1.,
    };
    let mut cap = brep_core::edge_partition::partition_to_vertex(
        &cap, 0, 1., &[cut], [0., 1., 0.], 1_000,
    ).unwrap().model;

    for edge in &mut cap.edges {
        let [start, end] = edge.curve.domain();
        // Give the one-span and three-span arcs their own affine clocks.
        // A scale of two keeps all internal knots exactly representable.
        for knot in &mut edge.curve.knots {
            *knot = 8. + 2. * (*knot - start);
        }
        assert_eq!(edge.curve.domain(), [8., 8. + 2. * (end - start)]);
    }
    let arc = cap.edges.iter().position(|edge| edge.curve.domain() == [8., 10.]).unwrap();
    cap.edges[arc].curve = extended_rim;
    let use_ = cap.loops[0].coedges.iter_mut().find(|use_| use_.edge == arc).unwrap();
    *use_ = use_.clone().with_trim(brep_topology::CoedgeTrim {
        curve_parameter: [0., 1.],
        pcurve_parameter: use_.pcurve.domain(),
        periodic_lift: [[0; 2]; 2],
    }).unwrap();
    cap.rebuild_topology_ids();

    let admission = policy();
    let repair = solid::ShellRepairPolicy {
        establish_forest: admission, establish_orientation: admission, readmit: admission,
    };
    let sew_directed_wall_trim = |reversed| {
        let mut wall = open_patch(&source, &[0]);
        let rim = &mut wall.0.loops[0].coedges[0];
        rim.pcurve.knots = vec![-2., -2., 1., 6., 6.];
        rim.pcurve.control_points = vec![vec![-2., 0.], vec![1., 0.], vec![6., 0.]];
        rim.pcurve.weights = vec![1.; 3];
        let mut pcurve_parameter = [0., 4.];
        if reversed {
            rim.pcurve = rim.pcurve.reverse().unwrap();
            pcurve_parameter.reverse();
        }
        *rim = rim.clone().with_trim(brep_topology::CoedgeTrim {
            curve_parameter: [0., 4.],
            pcurve_parameter,
            periodic_lift: [[0, 0], [1, 0]],
        }).unwrap();
        wall.rebuild_topology_ids();
        let mut cap = cap.clone();
        if reversed {
            cap.edges[arc].curve = cap.edges[arc].curve.reverse().unwrap();
            let use_ = cap.loops[0].coedges.iter_mut().find(|use_| use_.edge == arc).unwrap();
            let mut trim = use_.trim().unwrap();
            trim.curve_parameter = [4., 3.];
            *use_ = use_.clone().with_trim(trim).unwrap();
            cap.rebuild_topology_ids();
        }
        brep_core::ss_face_membership::assemble_exact_patch_solid(
            &[wall, cap, open_patch(&source, &[2])], 64, repair,
        ).unwrap()
    };
    let body = sew_directed_wall_trim(true);
    let forward = sew_directed_wall_trim(false);
    assert_eq!(body.model().0, forward.model().0);
    assert_eq!(body.model().edges.len(), 4);
    assert!(brep_topology::explorer::boundary_edges(&body.model().0).is_empty());
    let contact = body.geometry().boundary.hull_contacts.iter()
        .find(|contact| contact.faces == [0, 1]).unwrap();
    assert_eq!(contact.edges.len(), 2);
    for coedge in &body.model().loops[body.model().faces[0].outer].coedges {
        if contact.edges.contains(&coedge.edge) {
            let trim = coedge.trim().unwrap();
            assert_eq!(trim.pcurve_parameter, coedge.pcurve.domain());
            assert_eq!(trim.curve_parameter, body.model().edges[coedge.edge].curve.domain());
            assert_eq!(trim.periodic_lift[1][0], i32::from(trim.pcurve_parameter[1] == 4.));
        }
    }
    body.reverify().unwrap();
    // The same mismatch can arrive in the opposite direction: a split
    // wall and the source cap with one periodic UV curve.
    let wall = open_patch(body.model(), &[0]);
    let mut periodic_cap = open_patch(&source, &[1]);
    let cap_use = &mut periodic_cap.0.loops[0].coedges[0];
    assert!(cap_use.pcurve.periodic);
    *cap_use = cap_use.clone().with_trim(brep_topology::CoedgeTrim {
        curve_parameter: periodic_cap.0.edges[0].curve.domain(),
        pcurve_parameter: cap_use.pcurve.domain(),
        periodic_lift: [[0; 2]; 2],
    }).unwrap();
    periodic_cap.rebuild_topology_ids();
    let joined = brep_core::ss_face_membership::assemble_exact_patch_solid(
        &[wall, periodic_cap, open_patch(&source, &[2])], 64, repair,
    ).unwrap();
    assert_eq!(joined.model().edges.len(), 4);
    assert!(joined.geometry().boundary.agreement.all_equal);
    assert!(brep_topology::explorer::boundary_edges(&joined.model().0).is_empty());
    let cap = &joined.model().faces[1];
    let uses = &joined.model().loops[cap.outer].coedges;
    assert_eq!(uses.len(), 2);
    for coedge in uses {
        let trim = coedge.trim().expect("each arc retains its authored trim");
        assert_eq!(trim.curve_parameter, joined.model().edges[coedge.edge].curve.domain());
        assert_eq!(trim.pcurve_parameter, coedge.pcurve.domain());
        assert_eq!(trim.periodic_lift, [[0; 2]; 2]);
    }
    joined.reverify().unwrap();

    let cutter = brep_core::cuboid([0., -2., -1.], [2., 2., 3.]).unwrap();
    for operation in ["intersection", "difference"] {
        let result = brep_core::operations::boolean(joined.model(), &cutter, operation).unwrap();
        let result = solid::qualify(result, admission).unwrap().into_solid().unwrap();
        result.reverify().unwrap();
        let volume = result.volume_bounds(solid::VolumeLimits {
            axis: 2, origin: 1., absolute_error: 0.06,
            cells: 100_000, spans: 200_000, domain_cells: 200_000,
            algebra: Default::default(),
        }).unwrap();
        let [lo, hi] = volume.positive_volume.expect(volume.reason);
        assert!(lo <= std::f64::consts::PI && std::f64::consts::PI <= hi);
    }
}

#[test]
fn exact_patch_sewing_restricts_a_spatial_arc_across_its_native_seam() {
    let source = full_periodic_cylinder::source();
    let mut cap = open_patch(&source, &[1]);
    let shift_phase = |original: &nurbs_core::curve::Curve| {
        let mut shifted = original.clone();
        for i in 0..shifted.control_points.len() {
            let pole = (i + 2) % 8;
            shifted.control_points[i] = original.control_points[pole].clone();
            shifted.weights[i] = original.weights[pole];
        }
        shifted
    };
    let shifted = shift_phase(&cap.edges[0].curve);
    let shifted_uv = shift_phase(&cap.loops[0].coedges[0].pcurve);
    for curve in [&mut cap.0.edges[0].curve, &mut cap.0.loops[0].coedges[0].pcurve] {
        curve.periodic = false;
        curve.control_points.pop();
        curve.weights.pop();
        curve.knots = vec![0., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4., 4.];
    }
    cap.rebuild_topology_ids();
    let cut = brep_core::edge_partition::PcurveCut { wire: 0, coedge: 0, parameter: 2. };
    let split = brep_core::edge_partition::partition_to_vertex(
        &cap, 0, 2., &[cut], [-1., 0., 0.], 1_000,
    ).unwrap();
    let arc = split.child_edges[0];
    let make_cap = |cross_spatial, cross_uv, window| {
        let mut cap = split.model.clone();
        if cross_spatial {
            cap.edges[arc].curve = shifted.clone();
        }
        let curve_parameter = if cross_spatial { window } else { cap.edges[arc].curve.domain() };
        let use_ = cap.loops[0].coedges.iter_mut().find(|use_| use_.edge == arc).unwrap();
        if cross_uv {
            use_.pcurve = shifted_uv.clone();
        }
        *use_ = use_.clone().with_trim(brep_topology::CoedgeTrim {
            curve_parameter,
            pcurve_parameter: if cross_uv { window } else { use_.pcurve.domain() },
            periodic_lift: [[0; 2]; 2],
        }).unwrap();
        cap.rebuild_topology_ids();
        cap
    };

    let admission = policy();
    let repair = solid::ShellRepairPolicy {
        establish_forest: admission, establish_orientation: admission, readmit: admission,
    };
    for (cross_spatial, cross_uv, window) in [
        (true, false, [3., 5.]),
        (false, true, [3., 5.]),
        (true, true, [3., 5.]),
        (true, true, [11., 13.]),
        (true, true, [-5., -3.]),
        (false, true, [-5., -3.]),
    ] {
        let cap = make_cap(cross_spatial, cross_uv, window);
        let body = brep_core::ss_face_membership::assemble_exact_patch_solid(
            &[open_patch(&source, &[0]), cap, open_patch(&source, &[2])], 64, repair,
        ).unwrap();
        assert_eq!(body.model().edges.len(), 4);
        assert!(body.geometry().boundary.agreement.all_equal);
        assert!(brep_topology::explorer::boundary_edges(&body.model().0).is_empty());
        body.reverify().unwrap();
    }
}

#[test]
fn exact_patch_sewing_matches_a_periodic_rim_to_a_clamped_copy() {
    let source = full_periodic_cylinder::source();
    let wall = open_patch(&source, &[0]);
    let mut cap = open_patch(&source, &[1]);
    let rim = &mut cap.edges[0].curve;
    assert!(rim.periodic);
    // The active spans have full interior multiplicity. The literal active
    // poles and endpoint knots give a clamped encoding of the same ring.
    rim.periodic = false;
    rim.control_points.pop();
    rim.weights.pop();
    rim.knots = vec![0., 0., 0., 1., 1., 2., 2., 3., 3., 4., 4., 4.];
    rim.validate().unwrap();
    cap.rebuild_topology_ids();
    let top = open_patch(&source, &[2]);

    let shell = solid::ShellRepairPolicy {
        establish_forest: policy(),
        establish_orientation: policy(),
        readmit: policy(),
    };
    let assemble = brep_core::ss_face_membership::assemble_exact_patch_solid;
    let mut patches = [wall, cap, top];
    let result = assemble(&patches, 8, shell).unwrap();
    assert_eq!(result.model().bodies.len(), 1);
    assert_eq!(result.model().edges.len(), 3);
    result.reverify().unwrap();

    let reclocked = &mut patches[1];
    for knot in &mut reclocked.edges[0].curve.knots {
        *knot = 2. + 2. * *knot;
    }
    let use_ = &mut reclocked.loops[0].coedges[0];
    *use_ = use_.clone().with_trim(brep_topology::CoedgeTrim {
        curve_parameter: [2., 10.],
        pcurve_parameter: [0., 4.],
        periodic_lift: [[0; 2]; 2],
    }).unwrap();
    reclocked.rebuild_topology_ids();
    let result = assemble(&patches, 8, shell).unwrap();
    let cap_loop = result.model().faces[1].outer;
    let trim = result.model().loops[cap_loop].coedges[0].trim().unwrap();
    assert_eq!(trim.curve_parameter, [0., 4.]);
    assert_eq!(trim.pcurve_parameter, [0., 4.]);
    result.reverify().unwrap();

    patches.swap(0, 1);
    let reordered = assemble(&patches, 8, shell).unwrap();
    let cap_loop = reordered.model().faces[0].outer;
    let rim_use = &reordered.model().loops[cap_loop].coedges[0];
    assert!(reordered.model().edges[rim_use.edge].curve.periodic);
    assert_eq!(rim_use.trim().unwrap().curve_parameter, [0., 4.]);
    reordered.reverify().unwrap();
    patches.swap(0, 1);

    patches[1].shells[0].faces[0].reversed ^= true;
    patches[1].rebuild_topology_ids();
    let error = assemble(&patches, 8, shell).err().unwrap();
    assert!(error.message.contains("rim has no mate"), "{error:?}");
    patches[1].shells[0].faces[0].reversed ^= true;

    // Keep this cap internally consistent while changing the shared rim.
    patches[1].edges[0].curve.control_points[2][0] = 0.25;
    patches[1].loops[0].coedges[0].pcurve.control_points[2][0] = 0.25;
    patches[1].rebuild_topology_ids();
    let error = assemble(&patches, 8, shell).err().unwrap();
    assert!(error.message.contains("rim has no mate"), "{error:?}");
}

fn rim_ports(patch: &brep_core::Model, edge: usize) -> [[f64; 3]; 2] {
    patch.edges[edge].vertices.map(|vertex| patch.vertices[vertex].point)
}

fn split_straight_rim(patch: &brep_core::Model, edge: usize, fraction: f64) -> brep_core::Model {
    let (wire, coedge, use_) = patch.loops.iter().enumerate().find_map(|(wire, loop_)| {
        loop_.coedges.iter().enumerate().find(|(_, use_)| use_.edge == edge)
            .map(|(coedge, use_)| (wire, coedge, use_))
    }).unwrap();
    let world = rim_ports(patch, edge);
    let target = std::array::from_fn(|axis| {
        world[0][axis] + fraction * (world[1][axis] - world[0][axis])
    });
    let directed = if use_.reversed { 1. - fraction } else { fraction };
    let clock = |domain: [f64; 2], t| domain[0] + t * (domain[1] - domain[0]);
    brep_core::edge_partition::partition_to_vertex(
        patch, edge, clock(patch.edges[edge].curve.domain(), fraction),
        &[brep_core::edge_partition::PcurveCut {
            wire, coedge, parameter: clock(use_.pcurve.domain(), directed),
        }],
        target, 1000,
    ).unwrap().model
}

#[test]
fn exact_patch_rims_align_different_subdivisions_of_one_straight_edge() {
    let source = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let mut patches = [open_patch(&source, &[0]), open_patch(&source, &[1, 2, 3, 4, 5])];
    let first = 0;
    let end = rim_ports(&patches[0], first);
    let second = brep_topology::explorer::boundary_edges(&patches[1].0).into_iter()
        .find(|&edge| {
            let pair = rim_ports(&patches[1], edge);
            pair == end || pair == [end[1], end[0]]
        }).unwrap();
    patches[0] = split_straight_rim(&patches[0], first, 0.25);
    let second_fraction = if rim_ports(&patches[1], second) == end { 0.75 } else { 0.25 };
    patches[1] = split_straight_rim(&patches[1], second, second_fraction);

    let shell = solid::ShellRepairPolicy {
        establish_forest: policy(), establish_orientation: policy(), readmit: policy(),
    };
    let result = brep_core::ss_face_membership::assemble_exact_patch_solid(&patches, 128, shell)
        .unwrap();
    assert_eq!(result.model().bodies.len(), 1);
    assert_eq!(result.model().edges.len(), 14);
    assert_eq!(result.model().vertices.len(), 10);
    assert!(brep_topology::explorer::boundary_edges(&result.model().0).is_empty());
    result.reverify().unwrap();
}

#[test]
fn exact_patch_rims_align_a_quadratic_restriction_in_the_original_clock() {
    check_reclocked_quadratic_rim(false, false);
}

#[test]
fn exact_patch_rims_align_a_multispan_restriction_with_a_port_inside_a_span() {
    check_reclocked_quadratic_rim(true, false);
}

#[test]
fn exact_patch_rims_close_a_nonmonotone_multispan_boundary() {
    check_reclocked_quadratic_rim(true, true);
}

fn check_reclocked_quadratic_rim(multispan: bool, nonmonotone: bool) {
    use nurbs_core::curve::Curve;

    let arc = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![-1., 0.], vec![0.25, -1.], vec![1., 0.]],
        weights: vec![1.; 3],
        periodic: false,
    };
    let sides = Curve::from_polyline(vec![
        vec![1., 0.], vec![1., 1.], vec![-1., 1.], vec![-1., 0.],
    ]).unwrap();
    let body = brep_core::prism::extrude(&[vec![arc, sides]], 0., 1.).unwrap();
    let body = if nonmonotone {
        brep_core::transform::affine(&body, [
            [1., 1.5, 0., 0.], [1., 2., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
        ]).unwrap()
    } else {
        body
    };
    let cap = body.faces.iter().position(|face| {
        face.surface.control_points.iter().flatten().all(|point| point[2] == 0.)
    }).unwrap();
    let rest: Vec<_> = (0..body.faces.len()).filter(|&face| face != cap).collect();
    let mut cap = open_patch(&body, &[cap]);
    let mut other = open_patch(&body, &rest);
    let edge = cap.edges.iter().position(|edge| edge.curve.degree == 2).unwrap();
    if multispan {
        // Extrusion creates one edge per authored span. Insert the knot in
        // the shared edge carriers afterward to retain one multispan edge.
        let rim = cap.edges[edge].curve.clone();
        let proxy = other.edges.iter_mut().find(|edge| edge.curve == rim).unwrap();
        let [lo, hi] = rim.domain();
        let refined = rim.insert(lo + (hi - lo) * 0.25, 1).unwrap();
        cap.edges[edge].curve = refined.clone();
        proxy.curve = refined;
        cap.rebuild_topology_ids();
        other.rebuild_topology_ids();
    }
    let (wire, coedge, use_) = cap.loops.iter().enumerate().find_map(|(wire, loop_)| {
        loop_.coedges.iter().enumerate().find(|(_, use_)| use_.edge == edge)
            .map(|(coedge, use_)| (wire, coedge, use_))
    }).unwrap();
    let [lo, hi] = cap.edges[edge].curve.domain();
    let [u, v] = use_.pcurve.domain();
    let t = lo * 0.5 + hi * 0.5;
    if multispan {
        let knots = &cap.edges[edge].curve.knots;
        assert!(knots.iter().any(|&u| lo < u && u < hi));
        assert!(!knots.contains(&t));
    }
    let point: [f64; 3] = cap.edges[edge].curve.evaluate(t).unwrap().point.try_into().unwrap();
    let split = brep_core::edge_partition::partition_to_vertex(
        &cap, edge, t, &[brep_core::edge_partition::PcurveCut {
            wire, coedge, parameter: u * 0.5 + v * 0.5,
        }], point, 1000,
    ).unwrap();
    let mut admission = policy();
    admission.geometry.boundary.contacts.cells_per_pair = 256;
    if nonmonotone {
        admission.geometry.boundary.spans = 1000;
    }
    let repair = solid::ShellRepairPolicy {
        establish_forest: admission, establish_orientation: admission, readmit: admission,
    };
    let mut changed = split.model;
    if nonmonotone {
        for (stage, model) in [("source", &body), ("split cap", &changed), ("uncut side", &other)] {
            let agreement = brep_core::boundary_agreement::verify_exact(model, 1_000_000).unwrap();
            assert!(agreement.all_equal, "{stage}: {:?}", agreement.uses);
        }
    }
    let joined = brep_core::ss_face_membership::assemble_exact_patch_solid(
        &[other.clone(), changed.clone()], 1024, repair,
    ).unwrap();
    assert_eq!(joined.model().bodies.len(), 1);
    assert_eq!(joined.model().edges.len(), body.edges.len() + 1);
    assert!(brep_topology::explorer::boundary_edges(&joined.model().0).is_empty());
    joined.reverify().unwrap();
    let proof = joined.geometry().boundary.intersections.pairs.pairs.iter().any(|pair| {
        matches!(&pair.boundary, Some(brep_core::face_contacts::SharedBoundary::ExactHull(c))
            if c.edges.len() == 2 && c.edges.iter().all(|&edge| joined.model().edges[edge].curve.degree == 2))
    });
    assert!(proof);
    let volume = joined.volume_bounds(solid::VolumeLimits {
        axis: 2, origin: 0., absolute_error: 0.03, cells: 200_000, spans: 200_000,
        domain_cells: 400_000, algebra: Default::default(),
    }).unwrap();
    let volume = volume.positive_volume.unwrap_or_else(|| panic!("Volume: {} {:?}", volume.reason, volume.signed_bounds));
    let expected = if nonmonotone { 4. / 3. } else { 8. / 3. };
    assert!(volume[0] <= expected && expected <= volume[1]);
    for edge in split.child_edges {
        changed.edges[edge].vertices.reverse();
        changed.edges[edge].curve = changed.edges[edge].curve.reverse().unwrap();
        for coedge in changed.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
            if coedge.edge == edge {
                coedge.reversed = !coedge.reversed;
            }
        }
    }
    changed.rebuild_topology_ids();
    let reversed = brep_core::ss_face_membership::assemble_exact_patch_solid(
        &[other.clone(), changed.clone()], 1024, repair,
    ).unwrap();
    assert_eq!(reversed.model().0, joined.model().0);
    reversed.reverify().unwrap();

    for edge in split.child_edges {
        let curve = &mut changed.edges[edge].curve;
        let [lo, hi] = curve.domain();
        for knot in &mut curve.knots {
            *knot = 2. + 4. * (*knot - lo) / (hi - lo);
        }
    }
    changed.rebuild_topology_ids();
    #[cfg(feature = "codec")]
    if nonmonotone && let Some(path) = std::env::var_os("CAD_EXACT_SEW_WASM_FIXTURE") {
        let patches = value_codec::to_string(&[other.clone(), changed.clone()]).unwrap();
        std::fs::write(path, patches).unwrap();
    }
    let reclocked = brep_core::ss_face_membership::assemble_exact_patch_solid(
        &[other, changed], 1024, repair,
    ).unwrap();
    assert_eq!(reclocked.model().0, joined.model().0);
    reclocked.reverify().unwrap();
}

#[test]
fn exact_patch_rims_rebuild_and_readmit_a_closed_body() {
    let source = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let mut patches = [open_patch(&source, &[0]), open_patch(&source, &[1, 2, 3, 4, 5])];
    let reversed = brep_topology::explorer::boundary_edges(&patches[1].0)[0];
    let edge = &mut patches[1].edges[reversed];
    edge.vertices.reverse();
    edge.curve = edge.curve.reverse().unwrap();
    edge.curve.knots.iter_mut().for_each(|knot| *knot = 2. + 4. * *knot);
    edge.curve.weights.iter_mut().for_each(|weight| *weight *= 3.);
    edge.curve = edge.curve.elevate(2).unwrap();
    edge.curve = edge.curve.insert(4., 1).unwrap();
    for coedge in patches[1].loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
        if coedge.edge == reversed {
            coedge.reversed = !coedge.reversed;
        }
    }
    patches[1].rebuild_topology_ids();
    let shell = solid::ShellRepairPolicy {
        establish_forest: policy(), establish_orientation: policy(), readmit: policy(),
    };
    let result = brep_core::ss_face_membership::assemble_exact_patch_solid(&patches, 4, shell)
        .unwrap();
    assert_eq!(result.model().bodies.len(), 1);
    assert_eq!(result.model().faces.len(), 6);
    assert_eq!(result.model().edges.len(), 12);
    assert_eq!(result.model().vertices.len(), 8);
    result.reverify().unwrap();
    assert!(brep_core::ss_face_membership::assemble_exact_patch_solid(&patches[..1], 1024, shell).is_err());
    assert!(brep_core::ss_face_membership::assemble_exact_patch_solid(&patches, 3, shell).is_err());
}

#[test]
fn continuous_geometry_admission_owns_point_material_classification() {
    let model = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let body = solid::qualify(model.clone(), policy())
        .unwrap()
        .into_solid()
        .unwrap();
    body.reverify().unwrap();
    let directions = [[1., 0.317, 0.173], [0.239, 1., 0.419]];
    assert_eq!(
        body.classify_point([1.; 3], &directions, 10000, 100000)
            .unwrap()
            .parity,
        Some(true)
    );
    assert_eq!(
        body.classify_point([3.; 3], &directions, 10000, 100000)
            .unwrap()
            .parity,
        Some(false)
    );
    let mut inward = model.clone();
    for use_ in &mut inward.shells[0].faces {
        use_.reversed = !use_.reversed;
    }
    assert!(solid::qualify(inward, policy()).unwrap().solid().is_none());
    let mut open = model;
    open.shells[0].closed = false;
    assert!(solid::qualify(open, policy()).is_err());
}
#[test]
fn a_successful_tolerance_repair_cannot_publish_geometrically_unproved_body() {
    let model = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let before = model.clone();
    let cap = model
        .tolerance_context()
        .unwrap()
        .spatial_bounds()
        .absolute_mm;
    let mut curve = model.edges[0].curve.clone();
    curve.control_points[1][2] += cap * 0.125;
    let outcome = solid::heal_and_qualify(
        &model,
        &[AutoRepairOperation::RefitEdge {
            edge: 0,
            replacement: curve,
        }],
        policy(),
    );
    assert_eq!(outcome.repair_attempt().status, HealingStatus::Complete);
    assert_eq!(
        outcome.status(),
        solid::GeometricHealingStatus::GeometryUnproved
    );
    assert!(outcome.solid().is_none());
    assert_eq!(outcome.model(), &before);
    assert_eq!(model, before);
}
#[test]
fn restoring_source_edge_geometry_is_readmitted_after_real_healing() {
    let source = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let mut damaged = source.clone();
    let cap = source
        .tolerance_context()
        .unwrap()
        .spatial_bounds()
        .absolute_mm;
    damaged.edges[0].curve.control_points[1][2] += cap * 0.125;
    let before = damaged.clone();
    let outcome = solid::heal_and_qualify(
        &damaged,
        &[AutoRepairOperation::RefitEdge {
            edge: 0,
            replacement: source.edges[0].curve.clone(),
        }],
        policy(),
    );
    assert_eq!(outcome.status(), solid::GeometricHealingStatus::Accepted);
    assert!(outcome.solid().is_some());
    assert!(outcome.geometry().unwrap().proven);
    assert_eq!(damaged, before);
}
#[test]
fn discovered_endpoint_gap_is_sewn_and_readmitted_as_closed_material() {
    let source = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let mut damaged = source.clone();
    let vertex = damaged.edges[0].vertices[0];
    damaged.vertices[vertex].point[0] += damaged.tolerance_mm * 2.;
    let sewing = brep_core::healing::SewingBudget {
        defects: Default::default(),
        user_cap_mm: damaged.tolerance_mm * 3.,
        cumulative_cap_mm: damaged.tolerance_mm * 100.,
        max_candidates: 64,
    };
    let shell = solid::ShellRepairPolicy {
        establish_forest: policy(),
        establish_orientation: policy(),
        readmit: policy(),
    };
    let result = solid::sew_gaps_and_rebuild_shells(&damaged, sewing, shell).unwrap();
    assert_eq!(result.status(), solid::GeometricHealingStatus::Accepted);
    assert!(result.geometry().unwrap().proven);
    assert_eq!(result.model().vertices, source.vertices);
    assert!(!result.repair_attempt().operations.is_empty());
    let body = result.into_solid().unwrap();
    let directions = [[1., 0.317, 0.173]];
    for (point, inside) in [([1.; 3], true), ([3.; 3], false)] {
        assert_eq!(
            body.classify_point(point, &directions, 10000, 100000)
                .unwrap()
                .parity,
            Some(inside),
        );
    }

    let mut exhausted = shell;
    exhausted.readmit.geometry.boundary.exact_work = 1;
    let rejected = solid::sew_gaps_and_rebuild_shells(&damaged, sewing, exhausted).unwrap();
    assert_eq!(rejected.status(), solid::GeometricHealingStatus::GeometryUnproved);
    assert!(rejected.solid().is_none());
    assert_eq!(rejected.model(), &damaged);

    let mut limited = sewing;
    limited.user_cap_mm = damaged.tolerance_mm;
    let refused = solid::sew_gaps_and_rebuild_shells(&damaged, limited, shell).unwrap();
    assert_eq!(refused.status(), solid::GeometricHealingStatus::RepairRefused);
    assert!(refused.solid().is_none());
    assert_eq!(refused.model(), &damaged);
}

#[test]
fn nested_shell_roles_and_material_orientation_are_rebuilt_and_reaudited() {
    let outer = brep_core::cuboid([0.; 3], [4.; 3]).unwrap();
    let inner = brep_core::cuboid([1.; 3], [3.; 3]).unwrap();
    let good = brep_core::minkowski3d::curved::certify_enclosed_difference(&outer, &inner, 0)
        .unwrap()
        .into_model();
    let mut wrong = good.clone();
    wrong.bodies[0].inner_shells.clear();
    wrong.bodies.push(brep_core::Body {
        outer_shell: 1,
        inner_shells: vec![],
    });
    for face in &mut wrong.shells[0].faces {
        face.reversed = !face.reversed;
    }
    wrong.rebuild_topology_ids();
    let before = wrong.clone();
    let p = solid::ShellRepairPolicy {
        establish_forest: policy(),
        establish_orientation: policy(),
        readmit: policy(),
    };
    let result = solid::rebuild_even_odd_shells(&wrong, p);
    assert!(result.solid().is_some(), "{:?}", result.refusal());
    assert_eq!(result.parents().unwrap(), [None, Some(0)]);
    assert_eq!(result.flipped_shells(), [0]);
    assert_eq!(result.model().bodies[0].inner_shells, [1]);
    assert_eq!(result.model().faces, good.faces);
    assert_eq!(result.model().edges, good.edges);
    assert_eq!(result.model().vertices, good.vertices);
    let directions = [[1., 0.317, 0.173]];
    let body = result.solid().unwrap();
    assert_eq!(
        body.classify_point([0.5; 3], &directions, 10000, 100000)
            .unwrap()
            .parity,
        Some(true)
    );
    assert_eq!(
        body.classify_point([2.; 3], &directions, 10000, 100000)
            .unwrap()
            .parity,
        Some(false)
    );
    assert_eq!(wrong, before);
    let mut unassigned = good.clone();
    unassigned.bodies.clear();
    unassigned.rebuild_topology_ids();
    let recovered = solid::rebuild_even_odd_shells(&unassigned, p);
    assert!(recovered.solid().is_some(), "{:?}", recovered.refusal());
    assert_eq!(recovered.parents().unwrap(), [None, Some(0)]);
    assert_eq!(recovered.model().bodies[0].inner_shells, [1]);
    let mut partial = good.clone();
    partial.bodies[0].inner_shells.clear();
    partial.rebuild_topology_ids();
    let recovered = solid::rebuild_even_odd_shells(&partial, p);
    assert!(recovered.solid().is_some(), "{:?}", recovered.refusal());
    assert_eq!(recovered.model().bodies[0].inner_shells, [1]);
    let mut exhausted = p;
    exhausted.readmit.geometry.boundary.exact_work = 1;
    let rejected = solid::rebuild_even_odd_shells(&wrong, exhausted);
    assert!(rejected.solid().is_none());
    assert_eq!(rejected.model(), &before);

    let mut damaged = wrong.clone();
    let cap = damaged.tolerance_context().unwrap().spatial_bounds().absolute_mm;
    damaged.edges[0].curve.control_points[1][2] += cap * 0.125;
    let repairs = [AutoRepairOperation::RefitEdge {
        edge: 0,
        replacement: wrong.edges[0].curve.clone(),
    }];
    let healed = solid::heal_and_rebuild_shells(&damaged, &repairs, p);
    assert_eq!(
        healed.status(),
        solid::GeometricHealingStatus::Accepted,
        "repair refusals: {:?}, geometry refusal: {:?}",
        healed.repair_attempt().refusal_reasons,
        healed.refusal(),
    );
    assert!(healed.geometry().unwrap().proven);
    assert_eq!(healed.repair_attempt().certificates.len(), 1);
    assert!(healed.repair_attempt().certificates.iter().all(|receipt| {
        receipt.sew_complete && !receipt.audit_ok
    }));
    assert_eq!(healed.flipped_shells(), [0]);
    assert_eq!(healed.model().bodies[0].inner_shells, [1]);
    assert_eq!(healed.model().edges, good.edges);
    let rejected = solid::heal_and_rebuild_shells(&damaged, &repairs, exhausted);
    assert_eq!(rejected.status(), solid::GeometricHealingStatus::GeometryUnproved);
    assert_eq!(rejected.model(), &damaged);
}
#[test]
fn rational_surface_material_seed_is_tied_to_the_original_point_not_its_rounding() {
    use nurbs_core::surface::Surface;
    let model = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let body = solid::qualify(model, policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let mut source = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0.25, 0.25, 1.], vec![0.25, 1.75, 1.]],
            vec![vec![1.75, 0.25, 1.], vec![1.75, 1.75, 1.]],
        ],
        weights: vec![vec![1., 2.], vec![3., 5.]],
        periodic_u: false,
        periodic_v: false,
    };
    let directions = [[1., 0.317, 0.173], [0.239, 1., 0.419], [0.137, 0.283, 1.]];
    let seed = solid::qualify_surface_material_seed(
        &body,
        &source,
        [0.5; 2],
        &directions,
        Default::default(),
    )
    .unwrap();
    assert!(seed.inside());
    seed.reverify().unwrap();
    for row in &mut source.control_points {
        for p in row {
            p[2] = 3.;
        }
    }
    assert!(
        !solid::qualify_surface_material_seed(
            &body,
            &source,
            [0.5; 2],
            &directions,
            Default::default()
        )
        .unwrap()
        .inside()
    );
    for row in &mut source.control_points {
        for p in row {
            p[2] = 2.;
        }
    }
    assert!(
        solid::qualify_surface_material_seed(
            &body,
            &source,
            [0.5; 2],
            &directions,
            Default::default()
        )
        .is_err()
    );
    assert!(
        solid::qualify_surface_material_seed(
            &body,
            &source,
            [1.5; 2],
            &directions,
            Default::default()
        )
        .is_err()
    );
}
#[test]
fn all_boolean_operations_select_original_face_material_and_subtraction_orientation() {
    use solid::{BooleanMaterialOp as Op, BooleanSourceSide as Side};
    let a = solid::qualify(brep_core::cuboid([0.; 3], [2.; 3]).unwrap(), policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let b = solid::qualify(
        brep_core::cuboid([1., -1., -1.], [3.; 3]).unwrap(),
        policy(),
    )
    .unwrap()
    .into_solid()
    .unwrap();
    let face = |x: f64| {
        a.model()
            .faces
            .iter()
            .position(|f| f.surface.control_points.iter().flatten().all(|p| p[0] == x))
            .unwrap()
    };
    let directions = [[1., 0.317, 0.173], [0.239, 1., 0.419], [0.137, 0.283, 1.]];
    for (op, inner_keep, inner_reverse, outer_keep) in [
        (Op::Union, false, false, true),
        (Op::Intersection, true, false, false),
        (Op::Difference, false, false, true),
        (Op::Xor, true, true, true),
    ] {
        let inside = solid::qualify_boolean_face_seed(
            solid::BooleanFace {
                solids: [&a, &b],
                operation: op,
                side: Side::First,
                face: face(2.),
            },
            [0.5; 2],
            &directions,
            Default::default(),
        )
        .unwrap();
        assert_eq!(inside.retain(), inner_keep);
        assert_eq!(inside.reverse_material_normal(), inner_reverse);
        let outside = solid::qualify_boolean_face_seed(
            solid::BooleanFace {
                solids: [&a, &b],
                operation: op,
                side: Side::First,
                face: face(0.),
            },
            [0.5; 2],
            &directions,
            Default::default(),
        )
        .unwrap();
        assert_eq!(outside.retain(), outer_keep);
        assert!(!outside.reverse_material_normal());
    }
    let bf = b
        .model()
        .faces
        .iter()
        .position(|f| {
            f.surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[0] == 1.)
        })
        .unwrap();
    let subtract = solid::qualify_boolean_face_seed(
        solid::BooleanFace {
            solids: [&a, &b],
            operation: Op::Difference,
            side: Side::Second,
            face: bf,
        },
        [0.5; 2],
        &directions,
        Default::default(),
    )
    .unwrap();
    assert!(subtract.retain() && subtract.reverse_material_normal());
    subtract.reverify().unwrap();
    assert!(
        solid::qualify_boolean_face_seed(
            solid::BooleanFace {
                solids: [&a, &b],
                operation: Op::Union,
                side: Side::First,
                face: face(2.),
            },
            [0.; 2],
            &directions,
            Default::default(),
        )
        .is_err()
    );
}
#[test]
fn independent_retained_flux_includes_cavities_and_curved_face_volume() {
    let outer = brep_core::cuboid([0.; 3], [4.; 3]).unwrap();
    let inner = brep_core::cuboid([1.; 3], [3.; 3]).unwrap();
    let cavity = brep_core::minkowski3d::curved::certify_enclosed_difference(&outer, &inner, 0)
        .unwrap()
        .into_model();
    let limits = solid::VolumeLimits {
        axis: 2,
        origin: 0.,
        absolute_error: 1e-6,
        cells: 100000,
        spans: 100000,
        domain_cells: 100000,algebra:Default::default(),
    };
    let body = solid::qualify(cavity, policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let bounds = body.volume_bounds(limits).unwrap().positive_volume.unwrap();
    assert!(bounds[0] <= 56. && 56. <= bounds[1]);
    let mut curved = outer;
    let f = curved
        .faces
        .iter()
        .position(|f| {
            f.surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[2] == 4.)
        })
        .unwrap();
    let original = curved.faces[f].surface.clone();
    let mut points = (0..3)
        .map(|i| {
            (0..3)
                .map(|j| {
                    original
                        .evaluate(i as f64 / 2., j as f64 / 2.)
                        .unwrap()
                        .point.to_vec()
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    points[1][1][2] += 0.125;
    curved.faces[f].surface = nurbs_core::surface::Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    let body = solid::qualify(curved, policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let report = body.volume_bounds(limits).unwrap();
    let bounds = report
        .positive_volume
        .unwrap_or_else(|| panic!("{} {:?}", report.reason, report.signed_bounds));
    let expected = 64. + 2. / 9.;
    assert!(bounds[0] <= expected && expected <= bounds[1], "{bounds:?}");
    let exhausted = body
        .volume_bounds(solid::VolumeLimits { cells: 1, ..limits })
        .unwrap();
    assert!(exhausted.positive_volume.is_none());
    assert!(exhausted.signed_bounds.is_none());
}
