#[path = "support/two_hole_prism.rs"]
mod two_hole_prism;
#[path = "support/ruled_roof.rs"]
mod ruled_roof;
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
    let mut counts = vec![0; cylinder.model().edges.len()];
    for face in &cylinder.model().faces {
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            for coedge in &cylinder.model().loops[wire].coedges {
                counts[coedge.edge] += 1;
            }
        }
    }
    for (index, edge) in cylinder.model().edges.iter().enumerate() {
        if !edge.degenerate {
            assert_eq!(counts[index], 2, "sewn cylinder edge {index}");
        }
    }
    assert!(cylinder.geometry().boundary.agreement.all_equal);
    assert!(cylinder.geometry().boundary.intersections.faces.faces[0].periodic_quotient);

    let volume = cylinder.volume_bounds(solid::VolumeLimits {
        axis: 0, origin: 0., absolute_error: 0.06,
        cells: 100_000, spans: 200_000, domain_cells: 200_000,
        algebra: Default::default(),
    }).unwrap();
    let [lo, hi] = volume.positive_volume.expect(volume.reason);
    assert!((lo..=hi).contains(&std::f64::consts::TAU), "sewn cylinder volume {lo}..{hi}");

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
#[path = "support/open_patch.rs"]
mod patch_fixture;
use patch_fixture::open_patch;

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

#[test]
fn offset_periodic_cylinders_select_closed_lens_material() {
    let left = full_periodic_cylinder::source();
    let mut right = left.clone();
    translate_lump_x(&mut right, 0, 1.);
    let cylinder = std::f64::consts::TAU;
    // Unit-radius disks one radius apart, extruded through height two.
    let intersection = 4. * std::f64::consts::PI / 3. - 3_f64.sqrt();
    let mut failures = Vec::new();
    for (a, b, order) in [(&left, &right, "forward"), (&right, &left, "reverse")] {
        for (op, expected, count) in [
            ("intersection", intersection, 1),
            ("union", 2. * cylinder - intersection, 1),
            ("difference", cylinder - intersection, 1),
            ("xor", 2. * (cylinder - intersection), 2),
        ] {
            let result = brep_core::operations::boolean(a, b, op);
            let model = match result {
                Ok(model) => model,
                Err(err) => {
                    failures.push(format!("{order} {op}: {err}"));
                    continue;
                }
            };
            assert!(brep_topology::explorer::boundary_edges(&model.0).is_empty());
            if model.bodies.len() == 1 {
                let audit = solid::qualify(model.clone(), policy()).unwrap();
                if audit.solid().is_none() {
                    let boundary = &audit.geometry().boundary;
                    failures.push(format!(
                        "{order} {op}: trim={}, exact={}, charts={}, pairs={:?}",
                        boundary.trim.all_valid, boundary.agreement.all_equal,
                        boundary.intersections.faces.all_faces_injective,
                        boundary.intersections.pairs.pairs.iter()
                            .filter(|p| !matches!(p.reason, "shared-boundary" | "pair-disjoint"))
                            .map(|p| (p.faces, p.reason)).collect::<Vec<_>>()
                    ));
                    continue;
                }
            }
            let material = match solid::qualify_material_set(model, policy()) {
                Ok(material) => material,
                Err(err) => {
                    failures.push(format!("{order} {op} material: {err}"));
                    continue;
                }
            };
            assert_eq!(material.components().len(), count);
            // Equal cylinder volumes alone cannot distinguish A minus B from B minus A.
            for (x, left_inside, right_inside) in [
                (-0.5, true, false), (0.5, true, true), (1.5, false, true), (3., false, false),
            ] {
                let expected_inside = match op {
                    "intersection" => left_inside && right_inside,
                    "union" => left_inside || right_inside,
                    "xor" => left_inside != right_inside,
                    "difference" if order == "forward" => left_inside && !right_inside,
                    "difference" => right_inside && !left_inside,
                    _ => unreachable!(),
                };
                let mut inside_count = 0;
                for body in material.components() {
                    let classification = body.classify_point(
                        [x, 0., 1.], &[[0., 0., 1.]], 10_000, 100_000,
                    ).unwrap();
                    inside_count += usize::from(classification.parity.expect("lens material classification"));
                }
                assert_eq!(inside_count, usize::from(expected_inside), "{order} {op}, x={x}");
            }
            let mut bounds = [0., 0.];
            for component in material.components() {
                component.reverify().unwrap();
                let volume = component.volume_bounds(solid::VolumeLimits {
                    axis: 0, origin: 0., absolute_error: 0.06,
                    cells: 100_000, spans: 200_000, domain_cells: 200_000,
                    algebra: Default::default(),
                }).unwrap();
                let [lo, hi] = volume.positive_volume.expect(volume.reason);
                bounds[0] += lo;
                bounds[1] += hi;
            }
            assert!((bounds[0]..=bounds[1]).contains(&expected), "{order} {op}: {bounds:?}");
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn cylinder_lens_cap_curves_lift_to_the_authored_edges() {
    let left = full_periodic_cylinder::source();
    let mut right = left.clone();
    translate_lump_x(&mut right, 0, 1.);
    let lens = brep_core::operations::boolean(&left, &right, "intersection").unwrap();
    let caps: Vec<_> = lens.faces.iter().enumerate().filter_map(|(id, face)| {
        let points = &face.surface.control_points;
        points.iter().flatten().all(|p| p[2] == points[0][0][2]).then_some(id)
    }).collect();
    assert_eq!(caps.len(), 2);
    let expected: usize = caps.iter().map(|&id| lens.loops[lens.faces[id].outer].coedges.len()).sum();
    let audit = solid::qualify(lens, policy()).unwrap();
    let uses: Vec<_> = audit.geometry().boundary.agreement.uses.iter()
        .filter(|u| caps.contains(&u.face)).collect();
    assert_eq!(uses.len(), expected);
    assert!(uses.iter().all(|u| u.decision.as_ref().is_some_and(|d|
        d.outcome == cad_predicates::BezierIdentity::Equal)));
}

fn orthogonal_cylinder_sections() -> Vec<brep_core::Model> {
    use nurbs_core::ss_intersection as ss;
    let models = full_periodic_cylinder::orthogonal_cylinders();
    let walls = models.each_ref().map(|m| &m.faces.iter().find(|f| f.surface.periodic_u).unwrap().surface);
    let source = ss::FiberSources::new(walls[0], walls[1]).unwrap();
    let ss::QualifiedSurfaceIntersection::RuledSections(owner) =
        ss::construct_qualified_ss_branches(&source, Default::default()).unwrap()
        else { panic!("missing complete wall intersection"); };
    let mut sheets = Vec::new();
    for side in 0..2 {
        let patches = owner.between_section_patches(side).unwrap().unwrap();
        assert_eq!(patches.len(),4);
        for patch in patches {
            let [lo, hi] = [patch.knots_u[patch.degree_u], patch.knots_u[patch.control_points.len()]];
            for (v, interior) in [(0.,false),(0.5,true),(1.,false)] {
                let point = patch.evaluate((lo+hi)*0.5,v).unwrap().point;
                let [x,y,z] = [point[0],point[1],point[2]];
                let (own,other) = if side==0 { (x*x+y*y,y*y+z*z) } else { (y*y+z*z,x*x+y*y) };
                assert!((own-1.).abs()<1e-12);
                if interior { assert!(other<1.); } else { assert!((other-1.).abs()<1e-12); }
            }
            let sheet = brep_core::feature_ops::freeform::sheet(&patch,1e-8).unwrap();
            sheet.validate().unwrap();
            sheets.push(sheet);
        }
    }
    sheets
}

#[test]
fn orthogonal_cylinder_sections_author_both_trimmed_walls() {
    assert_eq!(orthogonal_cylinder_sections().len(),8);
}

#[test]
fn orthogonal_cylinder_sections_sew_to_closed_material() {
    let sheets = orthogonal_cylinder_sections();
    let admission = policy();
    let repair = solid::ShellRepairPolicy {
        establish_forest: admission, establish_orientation: admission, readmit: admission,
    };
    let body = brep_core::ss_face_membership::assemble_exact_patch_solid(&sheets,4096,repair).unwrap();
    body.reverify().unwrap();
    assert_eq!(body.model().bodies.len(),1);
}

#[test]
fn orthogonal_periodic_cylinders_bound_the_steinmetz_volume() {
    let [a,b] = full_periodic_cylinder::orthogonal_cylinders();
    for (left,right) in [(&a,&b),(&b,&a)] {
        let result = brep_core::operations::boolean(left,right,"intersection").unwrap();
        let solid = solid::qualify(result, policy()).unwrap().into_solid()
            .expect("orthogonal cylinder intersection must enclose material");
        solid.reverify().unwrap();
        for (point,inside) in [([0.25,0.25,0.25],true),([1.25,0.,0.],false),([0.,0.,1.25],false)] {
            let material = solid.classify_point(point,&[[1.,0.317,0.173]],10_000,100_000).unwrap();
            assert_eq!(material.parity,Some(inside));
        }
        let volume = solid.volume_bounds(solid::VolumeLimits {
            axis: 0, origin: 0., absolute_error: 0.06,
            cells: 100_000, spans: 200_000, domain_cells: 200_000,
            algebra: Default::default(),
        }).unwrap();
        let [lo, hi] = volume.positive_volume.expect(volume.reason);
        // At fixed y both perpendicular disks restrict x and z to ±sqrt(1-y²).
        assert!((lo..=hi).contains(&(16. / 3.)), "Steinmetz volume {lo}..{hi}");
    }
}

fn check_orthogonal_outer_material(op: &str) {
    let [a,b] = full_periodic_cylinder::orthogonal_cylinders();
    let single = 4.*std::f64::consts::PI;
    for (left,right,swapped) in [(&a,&b,false),(&b,&a,true)] {
        let expected = match op { "union" => 2.*single-16./3., "xor" => 2.*(single-16./3.), _ => single-16./3. };
            let result = brep_core::operations::boolean(left,right,op).unwrap_or_else(|e|panic!("{op}: {e}"));
            let material = solid::qualify_material_set(result,policy()).unwrap();
            assert_eq!(material.components().len(), match op { "difference" => 2, "xor" => 4, _ => 1 });
            let mut sum = [0.;2];
            for body in material.components() {
                body.reverify().unwrap();
                let v = body.volume_bounds(solid::VolumeLimits {
                    axis: 0, origin: 0., absolute_error: 0.06, cells: 100_000,
                    spans: 200_000, domain_cells: 200_000, algebra: Default::default(),
                }).unwrap();
                let bounds = v.positive_volume.expect(v.reason);
                sum[0]+=bounds[0]; sum[1]+=bounds[1];
            }
            assert!((sum[0]..=sum[1]).contains(&expected),"{op} {sum:?}");
            for (p,inside) in [([0.2,0.2,0.2],op=="union"),
                ([0.1,0.2,1.5],op!="difference" || !swapped),([1.5,0.2,0.1],op!="difference" || swapped)] {
                let count = material.components().iter().filter(|body|
                    body.classify_point(p,&[[1.,0.317,0.173]],10_000,100_000).unwrap().parity.unwrap()).count();
                assert_eq!(count,usize::from(inside),"{op} {p:?}");
            }
    }
}

#[test]
fn orthogonal_cylinder_union_keeps_outer_bands_and_caps() {
    check_orthogonal_outer_material("union");
}

#[test]
fn orthogonal_cylinder_difference_reverses_cut_walls() {
    check_orthogonal_outer_material("difference");
}

#[test]
fn orthogonal_cylinder_xor_keeps_four_material_components() {
    check_orthogonal_outer_material("xor");
}

#[test]
fn unequal_axial_limits_preserve_complete_ruled_sections() {
    let [a, b] = full_periodic_cylinder::orthogonal_cylinders();
    let extended = brep_core::transform::affine(&a, [
        [1.,0.,0.,0.], [0.,1.,0.,0.], [0.,0.,1.5,1.], [0.,0.,0.,1.],
    ]).unwrap();
    for (left,right) in [(&extended,&b),(&b,&extended)] {
        let result = brep_core::operations::boolean(left,right,"intersection").unwrap();
        let body = solid::qualify(result,policy()).unwrap().into_solid().unwrap();
        let report = body.volume_bounds(solid::VolumeLimits {
            axis: 0, origin: 0., absolute_error: 0.06, cells: 100_000,
            spans: 200_000, domain_cells: 200_000, algebra: Default::default(),
        }).unwrap();
        let [lo,hi] = report.positive_volume.expect(report.reason);
        assert!((lo..=hi).contains(&(16./3.)));
    }
}
#[test]
fn cap_clips_both_ruled_walls_and_bounds_half_the_steinmetz_volume() {
    let [a, b] = full_periodic_cylinder::orthogonal_cylinders();
    let shortened = brep_core::transform::affine(&a, [
        [1.,0.,0.,0.], [0.,1.,0.,0.], [0.,0.,0.5,1.], [0.,0.,0.,1.],
    ]).unwrap();
    for (left,right) in [(&shortened,&b),(&b,&shortened)] {
        let result = brep_core::operations::boolean(left,right,"intersection").unwrap();
        let body = solid::qualify(result,policy()).unwrap().into_solid().unwrap();
        body.reverify().unwrap();
        assert_eq!(body.model().shells.len(), 1);
        for (p,inside) in [([0.25,0.25,0.25],true),([0.25,0.25,-0.25],false),([0.,0.,1.25],false)] {
            let answer = body.classify_point(p,&[[1.,0.317,0.173]],10_000,100_000).unwrap();
            assert_eq!(answer.parity, Some(inside));
        }
        let report = body.volume_bounds(solid::VolumeLimits {
            axis: 0, origin: 0., absolute_error: 0.06, cells: 100_000,
            spans: 200_000, domain_cells: 200_000, algebra: Default::default(),
        }).unwrap();
        let [lo,hi] = report.positive_volume.expect(report.reason);
        assert!((lo..=hi).contains(&(8./3.)));
    }
}

#[test]
fn offset_cap_section_connects_four_trim_corners_and_two_seams() {
    let [a, b] = full_periodic_cylinder::orthogonal_cylinders();
    let enclosed = brep_core::operations::boolean(&a, &b, "intersection").unwrap();
    let solid = solid::qualify(enclosed, policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let mut plane = a.faces[1].surface.clone();
    for p in plane.control_points.iter_mut().flatten() {
        p[2] = 0.25;
    }
    let cycles = solid
        .ruled_plane_section_cycles(&plane, 1e-8, 100_000)
        .unwrap()
        .unwrap();
    assert_eq!(cycles.len(), 1);
    let arcs = &cycles[0].arcs;
    assert_eq!(arcs.len(), 6);
    let mut points = vec![[1., 0.], [-1., 0.]];
    for x in [-0.25, 0.25] {
        for y in [-15_f64.sqrt() / 4., 15_f64.sqrt() / 4.] {
            points.push([x, y]);
        }
    }
    let mut straight_rulings = 0;
    for (i, arc) in arcs.iter().enumerate() {
        use num_traits::ToPrimitive;
        let surface = &solid.model().faces[arc.face].surface;
        let domains = [
            [
                surface.knots_u[surface.degree_u],
                surface.knots_u[surface.control_points.len()],
            ],
            [
                surface.knots_v[surface.degree_v],
                surface.knots_v[surface.control_points[0].len()],
            ],
        ];
        let parameter = |a: usize, v: f64| (v - domains[a][0]) / (domains[a][1] - domains[a][0]);
        let free = 1 - arc.ruling_axis;
        let t = parameter(
            free,
            arc.face_uv
                .iter()
                .map(|uv| uv[free][0].midpoint(uv[free][1]))
                .sum::<f64>()
                * 0.5,
        );
        let heights = arc.height_coefficients.each_ref().map(|row| {
            let mut h: Vec<_> = row.iter().map(|q| q.to_f64().unwrap()).collect();
            while h.len() > 1 {
                h = h.windows(2).map(|v| v[0] * (1. - t) + v[1] * t).collect();
            }
            h[0]
        });
        let r = if arc.height_coefficients[0] == arc.height_coefficients[1] {
            straight_rulings += 1;
            0.5
        } else {
            heights[0] / (heights[0] - heights[1])
        };
        assert!((0.0..=1.0).contains(&r));
        let mut sample = [0.; 2];
        for (k, fraction) in [(free, t), (arc.ruling_axis, r)] {
            sample[k] = domains[k][0] + fraction * (domains[k][1] - domains[k][0]);
        }
        assert!((surface.evaluate(sample[0], sample[1]).unwrap().point[2] - 0.25).abs() < 1e-8);
        for (uv, port) in arc
            .face_uv
            .iter()
            .zip([&arc.start, &arcs[(i + 1) % arcs.len()].start])
        {
            let [u, v] = uv.map(|[lo, hi]| lo.midpoint(hi));
            let p = solid.model().faces[arc.face]
                .surface
                .evaluate(u, v)
                .unwrap()
                .point;
            for (v, [lo, hi]) in p.iter().zip(port.root.position_bounds) {
                assert!(*v >= lo - 1e-8 && *v <= hi + 1e-8);
            }
        }
        arc.start.clock.reverify().unwrap();
        let fine = arc
            .start
            .clock
            .enclose(20, Default::default())
            .unwrap()
            .bounds;
        let rough = arc.start.clock.isolating_interval();
        assert!(rough[0] <= fine[0] && fine[1] <= rough[1]);
        let bounds = arc.start.root.position_bounds;
        let index = points
            .iter()
            .position(|p| {
                (0..3).all(|k| {
                    let v = [p[0], p[1], 0.25][k];
                    bounds[k][0] - 1e-14 <= v && v <= bounds[k][1] + 1e-14
                })
            })
            .expect("root at expected corner or seam");
        points.remove(index);
    }
    for above in [true,false] {
        let cut=solid.ruled_plane_cut_boundary(&plane,above,1e-8,100_000).unwrap().unwrap();
        let model=cut.topology();
        assert_eq!(model.bodies.len(),1);
        assert!(model.shells[0].closed);
        assert_eq!(model.loops[model.faces.last().unwrap().outer].coedges.len(),6);
    }
    let c=0.25_f64;
    let r=(1.-c*c).sqrt();
    let expected=2.*r.powi(3)/3.+2.*r-2.*c*c.acos();
    for (above,volume) in [(true,expected),(false,16./3.-expected)] {
        let report=solid.half_space_volume_bounds(solid::VolumeLimits {
            axis:2, origin:c, absolute_error:0.06, cells:100_000, spans:200_000,
            domain_cells:200_000, algebra:Default::default(),
        },above).unwrap();
        let [lo,hi]=report.positive_volume.expect(report.reason);
        assert!((lo..=hi).contains(&volume) && hi-lo<=0.06, "{lo}..{hi} versus {volume}");
    }
    assert!(points.is_empty());
    assert_eq!(straight_rulings, 2);
}

#[test]
fn algebraic_cap_body_accepts_a_second_stock_boolean() {
    let [base, transverse] = full_periodic_cylinder::orthogonal_cylinders();
    let finite = brep_core::transform::affine(
        &base,
        [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 0.5, 1.25],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let first =
        brep_core::operations::intersect_with_algebraic_cap(&finite, &transverse, 1e-8, 100_000)
            .unwrap()
            .unwrap();
    let run = |lo, hi, subtract| {
        first
            .boolean_box([-3., -3., lo], [3., 3., hi], subtract, 1e-8, 100_000)
            .unwrap()
            .unwrap()
    };
    let expected = |c: f64| {
        let r = (1. - c * c).sqrt();
        2. * r.powi(3) / 3. + 2. * r - 2. * c * c.acos()
    };
    let slab = first.source().slab_volume_bounds(solid::VolumeLimits {
        axis: 0, origin: 0., absolute_error: 0.06, cells:100_000, spans:200_000,
        domain_cells:200_000, algebra:Default::default(),
    },2,[0.4,0.6]).unwrap();
    let [lo,hi] = slab.positive_volume.expect(slab.reason);
    assert!((lo..=hi).contains(&(expected(0.4)-expected(0.6))) && hi-lo<=0.06);
    let mut caps=[base.faces[1].surface.clone(),base.faces[1].surface.clone()];
    for (surface,level) in caps.iter_mut().zip([-0.4,0.6]) {
        for point in surface.control_points.iter_mut().flatten() {point[2]=level;}
    }
    let middle=first.source().ruled_plane_slab_boundary([&caps[0],&caps[1]],1e-8,100_000).unwrap().unwrap();
    assert!(middle.topology().edges.iter().any(|edge|edge.degenerate));
    let report=middle.volume_bounds(solid::VolumeLimits {axis:0,origin:0.,absolute_error:0.06,
        cells:100_000,spans:200_000,domain_cells:200_000,algebra:Default::default()}).unwrap();
    let [lo,hi]=report.positive_volume.expect(report.reason);
    assert!((lo..=hi).contains(&(16./3.-expected(0.4)-expected(0.6))));
    for (bodies, level) in [
        (run(0.5, 3., false), 0.5),
        (run(-3., 0.5, true), 0.5),
        (run(0., 3., false), 0.25),
    ] {
        assert_eq!(bodies.len(), 1);
        let cut = &bodies[0];
        assert!(cut.topology().shells[0].closed);
        assert_eq!(cut.cycle().arcs.len(), 6);
        let v = cut
            .volume_bounds(solid::VolumeLimits {
                axis: 2,
                origin: level,
                absolute_error: 0.06,
                cells: 100_000,
                spans: 200_000,
                domain_cells: 200_000,
                algebra: Default::default(),
            })
            .unwrap();
        let [lo, hi] = v.positive_volume.expect(v.reason);
        assert!((lo..=hi).contains(&expected(level)));
    }
    assert!(run(-1., 0.25, false).is_empty());
    assert!(run(-3., 3., true).is_empty());
    for (difference,volumes) in [(false,vec![expected(0.4)-expected(0.6)]),
        (true,vec![expected(0.25)-expected(0.4),expected(0.6)])] {
        let parts=run(0.4,0.6,difference);
        assert_eq!(parts.len(),volumes.len());
        for (part,volume) in parts.iter().zip(volumes) {
            let v=part.volume_bounds(solid::VolumeLimits{axis:0,origin:0.,absolute_error:0.06,
                cells:100_000,spans:200_000,domain_cells:200_000,algebra:Default::default()}).unwrap();
            let [lo,hi]=v.positive_volume.expect(v.reason);
            assert!((lo..=hi).contains(&volume));
            if part.upper_cycle().is_some() {
                let t=part.topology();
                assert_eq!((t.vertices.len(),t.edges.len(),t.faces.len()),(12,18,8));
                assert!(t.shells[0].closed);
                assert_eq!(part.upper_cycle().unwrap().1.arcs.len(),6);
            }
        }
    }
    let lower = brep_core::transform::affine(
        &base,
        [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 0.5, -1.25],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let prior =
        brep_core::operations::intersect_with_algebraic_cap(&transverse, &lower, 1e-8, 100_000)
            .unwrap()
            .unwrap();
    for (lo, hi, subtract) in [(-3., -0.5, false), (-0.5, 3., true)] {
        let parts = prior
            .boolean_box([-3., -3., lo], [3., 3., hi], subtract, 1e-8, 100_000)
            .unwrap()
            .unwrap();
        let [part] = parts.as_slice() else {
            panic!("expected one lower part");
        };
        let volume = part
            .volume_bounds(solid::VolumeLimits {
                axis: 2,
                origin: 0.,
                absolute_error: 0.06,
                cells: 100_000,
                spans: 200_000,
                domain_cells: 200_000,
                algebra: Default::default(),
            })
            .unwrap();
        let [lo, hi] = volume.positive_volume.expect(volume.reason);
        assert!((lo..=hi).contains(&expected(0.5)));
    }
}

#[test]
fn weighted_closed_box_reuses_its_algebraic_section_in_boolean() {
    let mut model = brep_core::cuboid([0.; 3], [1.; 3]).unwrap();
    let weight = |p: &[f64]| 1. + p.iter().sum::<f64>();
    for edge in &mut model.0.edges {
        edge.curve.weights = edge
            .curve
            .control_points
            .iter()
            .map(|p| weight(p))
            .collect();
    }
    for face in &mut model.0.faces {
        let surface = &mut face.surface;
        surface.weights = surface
            .control_points
            .iter()
            .map(|row| row.iter().map(|p| weight(p)).collect())
            .collect();
    }
    let solid = solid::qualify(model, policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let stock = brep_core::cuboid([-1., -1., -1.], [2., 2., 0.25]).unwrap();
    let cut = solid
        .ruled_plane_cut_boundary(&stock.faces[1].surface, true, 1e-8, 100_000)
        .unwrap()
        .expect("four rational section arcs");
    assert_eq!(cut.cycle().arcs.len(), 4);
    for arc in &cut.cycle().arcs {
        let edge = &solid.model().edges[arc.start.edge].curve;
        // Solve (1-t) w0 (z0-h) + t w1 (z1-h) = 0 independently.
        let a = edge.weights[0] * (edge.control_points[0][2] - 0.25);
        let b = edge.weights[1] * (edge.control_points[1][2] - 0.25);
        let expected = a / (a - b);
        let [lo, hi] = arc.start.root.curve_parameter;
        assert!(lo <= expected && expected <= hi);
        arc.start.clock.reverify().unwrap();
    }
    let parts = cut
        .boolean_box([-1., -1., 0.5], [2., 2., 0.75], false, 1e-8, 100_000)
        .unwrap()
        .expect("bounded slab");
    assert_eq!(parts.len(), 1);
    assert!(parts[0].topology().shells[0].closed);
    let report = parts[0]
        .volume_bounds(solid::VolumeLimits {
            axis: 0,
            origin: 0.,
            absolute_error: 0.06,
            cells: 100_000,
            spans: 200_000,
            domain_cells: 200_000,
            algebra: Default::default(),
        })
        .unwrap();
    let [lo, hi] = report.positive_volume.expect(report.reason);
    assert!(lo <= 0.25 && 0.25 <= hi && hi - lo <= 0.06);
}

#[test]
fn ruled_section_keeps_two_branches_on_each_arch_face() {
    let body = ruled_roof::source();
    // Tilt the separating direction in XY. The two planar cap hulls now
    // overlap on both Cartesian axes, while opposite ports prove non-nesting.
    let tilted = brep_core::transform::affine(&body, [
        [1., 1., 0., 0.], [-1., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ]).unwrap();
    let tilted = solid::qualify(tilted, policy()).unwrap().into_solid().expect("embedded tilted roof");
    let wide = brep_core::cuboid([-3.; 3], [3., 3., 2.25]).unwrap();
    let (closed, cycles) = tilted.ruled_plane_closed_regions(&wide.faces[1].surface, true, 1e-8, 100_000)
        .unwrap().expect("disjoint cap interiors with overlapping coordinate hulls");
    assert_eq!(closed.bodies.len(), 2);
    let hulls: Vec<_> = cycles.iter().map(|cycle| {
        let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for arc in &cycle.arcs {
            for (k, bound) in bounds.iter_mut().enumerate() {
                let point = arc.start.root.position_bounds[k];
                bound[0] = bound[0].min(point[1]);
                bound[1] = bound[1].max(point[0]);
            }
        }
        bounds
    }).collect();
    assert_eq!(hulls.len(), 2);
    for k in 0..2 {
        assert!(hulls[0][k][0] < hulls[1][k][1] && hulls[1][k][0] < hulls[0][k][1]);
    }
    let admission = solid::qualify(body, policy()).unwrap();
    let solid = admission.into_solid().expect("embedded arch");
    let plane = brep_core::cuboid([-1.; 3], [2., 2., 2.25]).unwrap();
    let cycles = solid
        .ruled_plane_section_cycles(&plane.faces[1].surface, 1e-8, 100_000)
        .unwrap()
        .expect("complete double section");
    assert_eq!(cycles.len(), 2);
    for (above, walls) in [(true, 8), (false, 6)] {
        let (patches, contours) = solid
            .ruled_plane_wall_fragments(&plane.faces[1].surface, above, 1e-8, 100_000)
            .unwrap()
            .expect("trimmed wall regions");
        assert_eq!(contours.len(), 2);
        assert_eq!(patches.faces.len(), walls);
        assert_eq!(patches.shells.len(), if above { 2 } else { 1 });
        assert_eq!(brep_topology::explorer::boundary_edges(&patches).len(), 8);
        let (closed, _) = solid
            .ruled_plane_closed_regions(&plane.faces[1].surface, above, 1e-8, 100_000)
            .unwrap()
            .expect("independent cap disks");
        assert_eq!(closed.faces.len(), walls + 2);
        assert_eq!(closed.bodies.len(), if above { 2 } else { 1 });
        assert!(closed.shells.iter().all(|s| s.closed));
        assert!(brep_topology::explorer::boundary_edges(&closed).is_empty());
    }
    // Integrate one lobe by horizontal strips. Its area increases with y,
    // so the lower and upper endpoint sums independently bracket its volume.
    let area = |y: f64| {
        let k = 0.75 + y / 8.;
        let t = (1. - (1. - 4. * k / 5.).sqrt()) / 2.;
        k * t - 2.5 * t * t + 5. * t * t * t / 3.
    };
    let n = 1024;
    let lower: f64 = (0..n).map(|i| area(i as f64 / n as f64)).sum::<f64>() / n as f64;
    let upper = lower + (area(1.) - area(0.)) / n as f64;
    for right in [false, true] {
        let report = solid
            .partitioned_half_space_volume_bounds(
                solid::VolumeLimits {
                    axis: 2,
                    origin: 2.25,
                    absolute_error: 0.01,
                    cells: 100_000,
                    spans: 200_000,
                    domain_cells: 200_000,
                    algebra: Default::default(),
                },
                true,
                0,
                0.5,
                right,
            )
            .unwrap();
        let [lo, hi] = report.positive_volume.expect(report.reason);
        assert!(lo <= lower && upper <= hi && hi - lo <= 0.01);
    }
    // The roof-to-floor thickness integrates to 3 - 5/6 over the unit square.
    let lower_material = solid
        .half_space_volume_bounds(
            solid::VolumeLimits {
                axis: 2,
                origin: 2.25,
                absolute_error: 0.02,
                cells: 100_000,
                spans: 200_000,
                domain_cells: 200_000,
                algebra: Default::default(),
            },
            false,
        )
        .unwrap();
    let [lo, hi] = lower_material.positive_volume.expect(lower_material.reason);
    assert!(lo <= 13. / 6. - 2. * upper && 13. / 6. - 2. * lower <= hi && hi - lo <= 0.02);
    let mut sides = Vec::new();
    let mut visits = std::collections::BTreeMap::new();
    for cycle in cycles {
        assert_eq!(cycle.arcs.len(), 4);
        let right = cycle.arcs[0].start.root.position_bounds[0][0] > 0.5;
        for arc in cycle.arcs {
            *visits.entry(arc.face).or_insert(0) += 1;
            let [lo, hi] = arc.start.root.position_bounds[0];
            assert!(if right { lo > 0.5 } else { hi < 0.5 });
            arc.start.clock.reverify().unwrap();
        }
        sides.push(right);
    }
    // Both contours traverse the same roof and both longitudinal walls.
    assert_eq!(visits.values().filter(|&&n| n == 2).count(), 3);
    sides.sort();
    assert_eq!(sides, [false, true]);
}

#[test]
fn transverse_section_of_patch_ring_sews_annular_cap() {
    use brep_core::shell_thickness::planar_network;
    let mut sheets = Vec::new();
    for x in 0..3 {
        for y in 0..3 {
            if (x, y) == (1, 1) {
                continue;
            }
            let stock = brep_core::cuboid(
                [x as f64, y as f64, -1.],
                [(x + 1) as f64, (y + 1) as f64, 0.],
            )
            .unwrap();
            sheets.push(stock.faces[1].surface.clone());
        }
    }
    let model =
        planar_network::thicken(&sheets, &[false; 8], 1., 1e-7, Default::default()).unwrap();
    let ring = solid::qualify(model.model().clone(), policy())
        .unwrap()
        .into_solid()
        .expect("qualified ring");
    let plane = brep_core::cuboid([-1.; 3], [4., 4., 0.25]).unwrap();
    for (above, volume) in [(true, 6.), (false, 2.)] {
        let (model, cycles) = ring
            .ruled_plane_closed_regions(&plane.faces[1].surface, above, 1e-8, 100_000)
            .unwrap()
            .expect("annular section");
        assert_eq!(cycles.len(), 2);
        assert_eq!(model.bodies.len(), 1);
        assert_eq!(model.faces.last().unwrap().holes.len(), 1);
        assert!(brep_topology::explorer::boundary_edges(&model).is_empty());
        let report = ring
            .half_space_volume_bounds(
                solid::VolumeLimits {
                    axis: 2,
                    origin: 0.25,
                    absolute_error: 0.01,
                    cells: 100_000,
                    spans: 200_000,
                    domain_cells: 200_000,
                    algebra: Default::default(),
                },
                above,
            )
            .unwrap();
        let [lo, hi] = report.positive_volume.expect(report.reason);
        assert!(lo <= volume && volume <= hi && hi - lo <= 0.01);
    }
}

#[test]
fn plane_cut_preserves_two_holes_in_source_and_new_caps() {
    for (size, hole_lo, hole_hi) in [(4., 2.5, 3.5), (5., 3., 4.)] {
        let source = two_hole_prism::source(size, hole_lo, hole_hi);
        let cap = source.faces.iter().find(|f| f.holes.len() == 2).unwrap();
        let chart_max = if size == 4. { 1. } else { size };
        assert_eq!(cap.surface.knots_u, [0., 0., chart_max, chart_max]);
        assert!(brep_core::prism::recognize(&source).unwrap().is_some());
        let admission = solid::qualify(source, policy()).unwrap();
        let body = admission.into_solid().expect("embedded double-hole prism");
        let plane = brep_core::cuboid([-1.; 3], [6., 6., 0.25]).unwrap();
        for (above, expected) in [
            (true, 0.75 * (size * size - 2.)),
            (false, 0.25 * (size * size - 2.)),
        ] {
            let (regions, cycles) = body
                .ruled_plane_closed_regions(&plane.faces[1].surface, above, 1e-8, 100_000)
                .unwrap()
                .expect("cap with both holes");
            assert_eq!(cycles.len(), 3);
            assert_eq!(regions.bodies.len(), 1);
            assert_eq!(
                regions.faces.iter().filter(|f| f.holes.len() == 2).count(),
                2
            );
            assert!(brep_topology::explorer::boundary_edges(&regions).is_empty());
            let report = body
                .half_space_volume_bounds(
                    solid::VolumeLimits {
                        axis: 2,
                        origin: 0.25,
                        absolute_error: 0.01,
                        cells: 100_000,
                        spans: 200_000,
                        domain_cells: 200_000,
                        algebra: Default::default(),
                    },
                    above,
                )
                .unwrap();
            let [lo, hi] = report.positive_volume.expect(report.reason);
            assert!(lo <= expected && expected <= hi && hi - lo <= 0.01);
        }
    }
}

#[test]
fn annular_cut_cap_connects_blind_pocket_and_outer_walls() {
    let outer = brep_core::cuboid([0.; 3], [3., 3., 1.]).unwrap();
    let pocket = brep_core::cuboid([1., 1., 0.5], [2., 2., 2.]).unwrap();
    let source = brep_core::operations::boolean(&outer, &pocket, "difference").unwrap();
    let body = solid::qualify(source, policy())
        .unwrap()
        .into_solid()
        .expect("qualified blind pocket");
    let plane = brep_core::cuboid([-1.; 3], [4., 4., 0.75]).unwrap();
    let section = &plane.faces[1].surface;
    let (walls, _) = body
        .ruled_plane_wall_fragments(section, false, 1e-8, 100_000)
        .unwrap()
        .expect("open walls");
    assert_eq!(walls.shells.len(), 2);
    let (closed, _) = body
        .ruled_plane_closed_regions(section, false, 1e-8, 100_000)
        .unwrap()
        .expect("annular cap joins both wall components");
    assert_eq!(closed.shells.len(), 1);
    assert_eq!(closed.bodies.len(), 1);
    assert_eq!(closed.faces.last().unwrap().holes.len(), 1);
    assert!(brep_topology::explorer::boundary_edges(&closed).is_empty());
    let report = body
        .half_space_volume_bounds(
            solid::VolumeLimits {
                axis: 2,
                origin: 0.75,
                absolute_error: 0.01,
                cells: 100_000,
                spans: 200_000,
                domain_cells: 200_000,
                algebra: Default::default(),
            },
            false,
        )
        .unwrap();
    let [lo, hi] = report.positive_volume.expect(report.reason);
    assert!(lo <= 6.5 && 6.5 <= hi && hi - lo <= 0.01);
}

#[test]
fn saved_legacy_prism_cap_rounding_is_recovered_and_rechecked() {
    let expected=two_hole_prism::source(5.,3.,4.);
    let mut legacy=two_hole_prism::legacy_source();
    assert!(solid::qualify(legacy.clone(),policy()).unwrap().solid().is_none());
    let body=solid::qualify_with_legacy_prism_caps(legacy.clone(),policy()).unwrap().into_solid().unwrap();
    assert_eq!(body.model(), &expected);
    body.reverify().unwrap();
    let wire=legacy.faces.iter().find(|f|!f.holes.is_empty()).unwrap().holes[0];
    let coord=&mut legacy.loops[wire].coedges[0].pcurve.control_points[0][0];
    *coord=coord.next_up();
    let result=solid::qualify_with_legacy_prism_caps(legacy,policy());
    assert!(result.is_err() || result.unwrap().solid().is_none());
}

#[test]
fn cut_prism_with_holes_is_reusable_in_public_boolean() {
    let source = two_hole_prism::source(5., 3., 4.);
    for (axis, rotation) in [
        (
            0,
            [
                [0., 0., 1., 0.],
                [1., 0., 0., 0.],
                [0., 1., 0., 0.],
                [0., 0., 0., 1.],
            ],
        ),
        (
            1,
            [
                [0., 1., 0., 0.],
                [0., 0., 1., 0.],
                [1., 0., 0., 0.],
                [0., 0., 0., 1.],
            ],
        ),
    ] {
        let rotated = brep_core::transform::affine(&source, rotation).unwrap();
        let cut = brep_core::prism::materialize_axial_cut(&rotated, axis, 0.25, true)
            .unwrap()
            .unwrap();
        let checked = solid::qualify(cut, policy()).unwrap().into_solid().unwrap();
        let report = checked
            .volume_bounds(solid::VolumeLimits {
                axis,
                origin: 0.25,
                absolute_error: 0.01,
                cells: 100_000,
                spans: 200_000,
                domain_cells: 200_000,
                algebra: Default::default(),
            })
            .unwrap();
        let [lo, hi] = report.positive_volume.expect(report.reason);
        assert!(lo <= 17.25 && 17.25 <= hi);
    }
    let stock = brep_core::cuboid([-1., -1., 0.5], [6., 6., 0.75]).unwrap();
    let upper = brep_core::prism::materialize_axial_cut(&source, 2, 0.25, true)
        .unwrap()
        .expect("canonical prism cut");
    let intersection = brep_core::operations::boolean(&upper, &stock, "intersection").unwrap();
    let body = solid::qualify(intersection, policy())
        .unwrap()
        .into_solid()
        .expect("reusable closed region");
    let report = body
        .volume_bounds(solid::VolumeLimits {
            axis: 2,
            origin: 0.,
            absolute_error: 0.01,
            cells: 100_000,
            spans: 200_000,
            domain_cells: 200_000,
            algebra: Default::default(),
        })
        .unwrap();
    let [lo, hi] = report.positive_volume.expect(report.reason);
    assert!(lo <= 5.75 && 5.75 <= hi && hi - lo <= 0.01);
    assert_eq!(
        body.model()
            .faces
            .iter()
            .filter(|f| f.holes.len() == 2)
            .count(),
        2
    );
}

#[test]
fn two_parallel_cuts_sew_both_algebraic_roof_components() {
    let roof = solid::qualify(ruled_roof::source(), policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let plane = |z| {
        brep_core::cuboid([-3.; 3], [6., 6., z]).unwrap().faces[1]
            .surface
            .clone()
    };
    let (lower, upper) = (plane(2.25), plane(2.5));
    let (model, cycles, split) = roof
        .ruled_plane_slab_regions([&lower, &upper], 1e-8, 100_000)
        .unwrap()
        .expect("two-sided multi-cycle slab");
    assert_eq!((cycles.len(), split), (4, 2));
    assert_eq!(model.bodies.len(), 2);
    assert!(model.shells.iter().all(|s| s.closed));
    assert!(brep_topology::explorer::boundary_edges(&model).is_empty());
    let annular = solid::qualify(two_hole_prism::source(5., 3., 4.), policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let (lo, hi) = (plane(0.25), plane(0.75));
    let (slab, cycles, upper_start) = annular
        .ruled_plane_slab_regions([&lo, &hi], 1e-8, 100_000)
        .unwrap()
        .expect("two caps each with two holes");
    assert_eq!((cycles.len(), upper_start), (6, 3));
    assert_eq!(slab.shells.len(), 1);
    assert_eq!(slab.bodies.len(), 1);
    assert_eq!(slab.faces.iter().filter(|f| f.holes.len() == 2).count(), 2);
    assert!(brep_topology::explorer::boundary_edges(&slab).is_empty());
    let limits = solid::VolumeLimits {
        axis: 0,
        origin: 0.,
        absolute_error: 0.005,
        cells: 100_000,
        spans: 200_000,
        domain_cells: 200_000,
        algebra: Default::default(),
    };
    let report = roof.slab_volume_bounds(limits, 2, [2.25, 2.5]).unwrap();
    let [lo, hi] = report.positive_volume.expect(report.reason);
    // Independent integral of the two quadratic roof lobes above each level.
    let lobe = |z: f64, y: f64| {
        let k = 3. + y / 8. - z;
        let t = (1. - (1. - 4. * k / 5.).sqrt()) / 2.;
        k * t - 2.5 * t * t + 5. * t * t * t / 3.
    };
    let sample = |i: usize| {
        let y = i as f64 / 1024.;
        2. * (lobe(2.25, y) - lobe(2.5, y))
    };
    let low = (0..1024).map(sample).sum::<f64>() / 1024.;
    let high = low + (sample(1024) - sample(0)) / 1024.;
    assert!(lo <= low && high <= hi && hi - lo <= 0.005);
}

#[test]
fn perpendicular_cut_selects_each_certified_roof_component() {
    let roof = solid::qualify(ruled_roof::source(), policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let horizontal = brep_core::cuboid([-3.; 3], [6., 6., 2.25]).unwrap();
    let side = brep_core::cuboid([0.5, -3., -3.], [6.; 3]).unwrap();
    let xplane = &side
        .faces
        .iter()
        .find(|f| {
            f.surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[0] == 0.5)
        })
        .unwrap()
        .surface;
    let zplane = &horizontal.faces[1].surface;
    for right in [false, true] {
        for swap in [false, true] {
            let (planes, sides) = if swap {
                ([xplane, zplane], [right, true])
            } else {
                ([zplane, xplane], [true, right])
            };
            let (model, cycles, split) = roof
                .ruled_transverse_plane_regions(planes, sides, 1e-8, 100_000)
                .unwrap()
                .expect("one retained roof lobe");
            assert_eq!(cycles.len(), 1);
            assert_eq!(split, usize::from(!swap));
            assert_eq!(model.bodies.len(), 1);
            assert!(model.shells[0].closed);
            assert!(brep_topology::explorer::boundary_edges(&model).is_empty());
            for arc in &cycles[0].arcs {
                let [lo, hi] = arc.start.root.position_bounds[0];
                assert!(if right { lo > 0.5 } else { hi < 0.5 });
            }
        }
    }
}

#[test]
fn perpendicular_cuts_keep_both_new_caps_on_a_concave_solid() {
    use brep_core::shell_thickness::planar_network;
    let mut patches = Vec::new();
    for (x, y) in [(0., 0.), (1., 0.), (0., 1.)] {
        patches.push(
            brep_core::cuboid([x, y, -1.], [x + 1., y + 1., 0.])
                .unwrap()
                .faces[1]
                .surface
                .clone(),
        );
    }
    let prism =
        planar_network::thicken(&patches, &[false; 3], 1., 1e-7, Default::default()).unwrap();
    let body = solid::qualify(prism.model().clone(), policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let stock = brep_core::cuboid([-1.; 3], [1.5, 1.5, 2.]).unwrap();
    let planes = [0, 1].map(|axis| {
        &stock
            .faces
            .iter()
            .find(|f| {
                f.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[axis] == 1.5)
            })
            .unwrap()
            .surface
    });
    let (trim, cycles, split) = body
        .ruled_transverse_plane_regions(planes, [false, false], 1e-8, 100_000)
        .unwrap()
        .expect("two active perpendicular caps");
    assert_eq!((cycles.len(), split), (2, 1));
    assert_eq!(trim.bodies.len(), 1);
    assert!(trim.shells[0].closed);
    assert!(brep_topology::explorer::boundary_edges(&trim).is_empty());
    let report = body
        .partitioned_half_space_volume_bounds(
            solid::VolumeLimits {
                axis: 0,
                origin: 1.5,
                absolute_error: 0.01,
                cells: 100_000,
                spans: 200_000,
                domain_cells: 200_000,
                algebra: Default::default(),
            },
            false,
            1,
            1.5,
            false,
        )
        .unwrap();
    let [lo, hi] = report.positive_volume.expect(report.reason);
    assert!(lo <= 2. && 2. <= hi && hi - lo <= 0.01);
}

#[test]
fn two_section_planes_bound_material_edges_on_their_common_line() {
    let roof = solid::qualify(ruled_roof::source(), policy())
        .unwrap()
        .into_solid()
        .unwrap();
    for (x, endpoints) in [(0.1, Some([0., 1.])), (0.5, None)] {
        let segments = roof
            .section_line_material([2, 0], [2.25, x], 100_000, 200_000)
            .unwrap()
            .expect("complete roof line census");
        assert_eq!(segments.len(), usize::from(endpoints.is_some()));
        if let Some(expected) = endpoints {
            for (hit, y) in segments[0].iter().zip(expected) {
                assert_eq!(hit.world[0], [x, x]);
                assert_eq!(hit.world[2], [2.25; 2]);
                assert!(hit.world[1][0] <= y && y <= hit.world[1][1]);
            }
            assert_ne!(segments[0][0].face, segments[0][1].face);
        }
    }
    let stock = brep_core::cuboid([-3.; 3], [0.1, 6., 2.25]).unwrap();
    let planes = [0, 2].map(|k| {
        &stock
            .faces
            .iter()
            .find(|f| {
                f.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[k] == [0.1, 6., 2.25][k])
            })
            .unwrap()
            .surface
    });
    // Extend each finite carrier to cover the source in both tangent axes.
    let mut xplane = planes[0].clone();
    for p in xplane.control_points.iter_mut().flatten() {
        if p[2] > 0. {
            p[2] = 6.;
        }
    }
    let mut zplane = planes[1].clone();
    for p in zplane.control_points.iter_mut().flatten() {
        if p[0] > 0. {
            p[0] = 6.;
        }
    }
    for planes in [[&zplane, &xplane], [&xplane, &zplane]] {
        let network = roof
            .section_line_network(planes, 1e-8, 100_000)
            .unwrap()
            .expect("linked section graph");
        assert_eq!(network.segments.len(), 1);
        for sides in [[true, true], [true, false], [false, true], [false, false]] {
            let caps = network
                .trimmed_cap_wires(sides)
                .expect("closed mixed-edge cap loops");
            for wires in &caps.wires {
                assert_eq!(
                    wires
                        .iter()
                        .flatten()
                        .filter(|(edge, _)| *edge == solid::SectionWireEdge::CommonLine(0))
                        .count(),
                    1
                );
                assert!(wires.iter().all(|w| w.len() >= 3));
            }
            let traces = network.retained_traces(sides).expect("ordered split arcs");
            for trace in &traces {
                let endpoints = network.trace_endpoints(trace).expect("trimmed trace endpoint charts");
                let cycle = &network.cycles[trace.plane][trace.cycle];
                let arc = &cycle.arcs[trace.arc];
                for (vertex, p) in trace.vertices.iter().zip(endpoints) {
                    assert_eq!(p.face, arc.face);
                    match *vertex {
                        solid::SectionTraceVertex::CommonLine {segment, end} => {
                            let hit = &network.segments[segment][end].endpoint;
                            assert_eq!((p.world, p.uv), (hit.world, hit.uv));
                        }
                        solid::SectionTraceVertex::SourcePort {port, ..} => {
                            assert_eq!(p.world, cycle.arcs[port].start.root.position_bounds);
                            assert_eq!(p.uv, arc.face_uv[usize::from(port != trace.arc)]);
                        }
                    }
                }
            }
            for end in [0, 1] {
                let vertex = solid::SectionTraceVertex::CommonLine { segment: 0, end };
                for plane in [0, 1] {
                    assert_eq!(
                        traces
                            .iter()
                            .filter(|t| t.plane == plane && t.vertices.contains(&vertex))
                            .count(),
                        1
                    );
                }
            }
        }
        for port in &network.segments[0] {
            for (i, &[cycle, arc]) in port.incidence.iter().enumerate() {
                assert_eq!(network.cycles[i][cycle].arcs[arc].face, port.endpoint.face);
            }
        }
    }
    for (planes, above) in [
        ([&zplane, &xplane], [true, false]),
        ([&xplane, &zplane], [false, true]),
    ] {
        let (closed, _) = roof
            .crossed_plane_boundary(planes, above, 1e-8, 100_000)
            .unwrap()
            .expect("capped left roof slice");
        assert_eq!(closed.bodies.len(), 1);
        assert!(closed.shells[0].closed);
        assert!(brep_topology::explorer::boundary_edges(&closed).is_empty());
        assert_eq!(
            closed
                .edges
                .iter()
                .filter(|e| matches!(e.curve, solid::PlaneCutEdge::CommonLine(_)))
                .count(),
            1
        );
    }
    for (planes,above) in [([&zplane,&xplane],[true,true]),([&xplane,&zplane],[true,true])] {
        let (closed,_)=roof.crossed_plane_boundary(planes,above,1e-8,100_000).unwrap().expect("cut lobe and independent lobe");
        assert_eq!(closed.bodies.len(),2);
        assert_eq!(closed.shells.len(),2);
        assert!(closed.shells.iter().all(|s|s.closed));
        assert!(brep_topology::explorer::boundary_edges(&closed).is_empty());
        let counts:Vec<_>=closed.shells.iter().map(|s|s.faces.iter().flat_map(|f|&closed.loops[closed.faces[f.face].outer].coedges)
            .filter(|c|matches!(closed.edges[c.edge].curve,solid::PlaneCutEdge::CommonLine(_))).count()).collect();
        assert!(counts==[2,0] || counts==[0,2]);
    }
    // For 0 <= x <= 0.1 all roof heights exceed 2.25. Integrate
    // (0.75 + y/8 - 5*x + 5*x*x) over [0,0.1] x [0,1].
    let volume = roof
        .partitioned_half_space_volume_bounds(
            solid::VolumeLimits {
                axis: 2,
                origin: 2.25,
                absolute_error: 0.003,
                cells: 100_000,
                spans: 200_000,
                domain_cells: 200_000,
                algebra: Default::default(),
            },
            true,
            0,
            0.1,
            false,
        )
        .unwrap();
    let [lo, hi] = volume.positive_volume.expect(volume.reason);
    assert!(lo <= 139. / 2400. && 139. / 2400. <= hi && hi - lo <= 0.003);
    // At x=0.5 the roof is below the cut for every y. This separator isolates
    // the two shells. Bound each volume independently of the cap triangulation.
    let area = |y: f64| {
        let k = 0.75 + y / 8.;
        let t = (1. - (1. - 4. * k / 5.).sqrt()) / 2.;
        k * t - 2.5 * t*t + 5. * t*t*t / 3.
    };
    let lower: f64 = (0..1024).map(|i| area(i as f64 / 1024.) / 1024.).sum();
    let upper = lower + (area(1.) - area(0.)) / 1024.;
    for (strip, removed) in [([0.1, 0.5], 139./2400.), ([0.5, f64::INFINITY], 0.)] {
        let report = roof.half_space_strip_volume_bounds(solid::VolumeLimits {
            axis: 2, origin: 2.25, absolute_error: 0.003,
            cells: 100_000, spans: 200_000, domain_cells: 200_000, algebra: Default::default(),
        }, true, 0, strip).unwrap();
        let [lo, hi] = report.positive_volume.expect(report.reason);
        assert!(lo <= lower - removed && upper - removed <= hi && hi-lo <= 0.003);
    }
    let hollow = solid::qualify(two_hole_prism::source(5., 3., 4.), policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let segments = hollow
        .section_line_material([0, 2], [1.5, 0.25], 100_000, 200_000)
        .unwrap()
        .unwrap();
    assert_eq!(segments.len(), 2);
    for (hit, y) in segments.iter().flatten().zip([0., 1., 2., 5.]) {
        assert!(hit.world[1][0] <= y && y <= hit.world[1][1]);
    }
}

#[path = "../../nurbs-core/tests/support/mixed_open_closed.rs"]
mod mixed_material_fixture;
#[path = "../examples/support/fiber_cut_fixture.rs"]
mod mixed_sheet_fixture;

#[test]
fn mixed_graph_regions_check_entire_target_solid() {
    use brep_core::face_cut;
    use nurbs_core::ss_intersection as ss;
    let (graph, _) = mixed_material_fixture::curved_arc_and_oval();
    let sheet = mixed_sheet_fixture::sheet(graph);
    let make = |depth| {
        solid::qualify(
            brep_core::cuboid([0., 0., depth], [3., 3., 0.]).unwrap(),
            policy(),
        )
        .unwrap()
        .into_solid()
        .unwrap()
    };
    let deep = make(-40.);
    let shallow = make(-1.);
    let pair =
        ss::FiberSources::new(&sheet.faces[0].surface, &deep.model().faces[1].surface).unwrap();
    let ss::QualifiedSurfaceIntersection::SeparatedOpenAndClosed(owner) =
        ss::construct_qualified_ss_branches(&pair, Default::default()).unwrap()
    else {
        panic!("missing mixed arrangement")
    };
    let daughters = face_cut::mixed_face_contours(&sheet, 0, &owner, 0, 64)
        .unwrap()
        .into_faces_automatic()
        .unwrap();
    let directions = [[0., 0., 1.], [0.2, 0.1, 1.]];
    let inside = daughters
        .material_in_solid(&deep, 1, &directions, Default::default())
        .unwrap();
    assert_eq!(inside, [false, true, true]);
    assert!(
        daughters
            .material_in_solid(&shallow, 1, &directions, Default::default())
            .is_err()
    );
    assert_eq!(
        daughters
            .additional_target_faces(&shallow, 1, 100000)
            .unwrap(),
        [0]
    );
    let cuts = daughters
        .section_crossings(&shallow, 1, 0, 0.5, 100000, 100000)
        .unwrap();
    assert_eq!(cuts.len(), 2);
    let (face, report) = &cuts[0];
    assert_eq!(*face, 0);
    assert!(
        report.complete,
        "unresolved section: {:?}",
        report.unresolved
    );
    assert_eq!(report.roots.len(), 3);
    for root in &report.roots {
        assert!(root.position_bounds[2][0] <= -1. && -1. <= root.position_bounds[2][1]);
    }
    let section = daughters
        .material_section(&shallow, 1, 0, 0.5, &directions, Default::default())
        .unwrap();
    assert_eq!(section.cuts.len(), 6);
    assert_eq!(
        section.interval_inside,
        [false, true, false, true, false, true, false]
    );
    let offset = daughters
        .material_section(&shallow, 1, 0, 0.125, &directions, Default::default())
        .unwrap();
    assert_eq!(offset.cuts.len(), 2);
    assert_eq!(offset.interval_inside, [false, true, false]);
    let linked = daughters
        .link_material_sections(&shallow, 1, 0, [0.49, 0.5], &directions, Default::default())
        .unwrap();
    assert_eq!(linked.links.len(), 6);
    for link in &linked.links {
        assert_eq!(link.cuts[0], link.cuts[1]);
        link.fiber.reverify().unwrap();
    }
    let transition = daughters
        .link_material_sections(
            &shallow,
            1,
            0,
            [0.125, 0.5],
            &directions,
            Default::default(),
        )
        .unwrap();
    assert_eq!(transition.sections[0].cuts.len(), 2);
    assert_eq!(transition.sections[1].cuts.len(), 6);
    assert_eq!(transition.links.len(), 2);
    for face in [0, 1] {
        let covered = linked.face_band_coverage(face, Default::default()).unwrap();
        assert!(covered.coverage().is_some(), "{:?}", covered.report());
        covered.coverage().unwrap().reverify().unwrap();
        assert!(
            transition
                .face_band_coverage(face, Default::default())
                .unwrap()
                .coverage()
                .is_none()
        );
    }
    let band = |axis, stations| {
        daughters
            .link_material_sections(&shallow, 1, axis, stations, &directions, Default::default())
            .unwrap()
    };
    for (face, y, x) in [
        (1, [0.339, 0.342], [0.61, 0.725]),
        (1, [0.658, 0.661], [0.61, 0.725]),
        (0, [0.4499, 0.45], [0.683, 0.700]),
        (0, [0.55, 0.5501], [0.683, 0.700]),
    ] {
        let flanks = band(0, y);
        let cross = band(1, x);
        let turns = flanks.turns_through(&cross, face, 100000).unwrap();
        assert_eq!(
            turns.len(),
            1,
            "face {face}, stations {y:?}, flanks {}, transverse {}",
            flanks.links.len(),
            cross.links.len()
        );
        for join in &turns[0].joins {
            join.reverify().unwrap();
        }
    }
    let mut cycles = Vec::new();
    for face in [0, 1] {
        let cycle = daughters
            .discover_section_cycle(
                &shallow,
                1,
                face,
                0,
                [0.125, 0.5, 0.875],
                &directions,
                Default::default(),
            )
            .unwrap();
        let wire = cycle.to_root_wire(Default::default()).unwrap();
        wire.reverify().unwrap();
        assert_eq!(
            ss::qualify_original_ss_winding(&wire, 0, [0.69, 0.5], Default::default())
                .unwrap()
                .winding()
                .abs(),
            1
        );
        assert_eq!(
            ss::qualify_original_ss_winding(&wire, 0, [0.3, 0.5], Default::default())
                .unwrap()
                .winding(),
            0
        );
        for turn in cycle.turns() {
            for proof in &turn.turn.joins {
                proof.reverify().unwrap();
            }
        }
        for side in cycle.sides() {
            assert!(!side.is_empty());
            for l in side {
                l.fiber.reverify().unwrap();
            }
        }
        cycles.push(cycle);
    }
    let regions = face_cut::MixedCycleRegions::assemble(&cycles, Default::default()).unwrap();
    assert_eq!(regions.parents(), [Some(1), None]);
    assert_eq!(regions.region_at([0.69, 0.5]).unwrap(), Some(0));
    assert_eq!(regions.region_at([0.56, 0.5]).unwrap(), Some(1));
    assert_eq!(regions.region_at([0.3, 0.5]).unwrap(), None);
    let lobe = regions
        .capped_annulus_from_target(1, 0, &shallow)
        .unwrap();
    lobe.reverify().unwrap();
    assert_eq!(lobe.topology().faces.len(), 3);
    assert_eq!(lobe.topology().faces[2].holes.len(), 1);
    assert!(lobe.topology().shells[0].closed);
    let volume = std::sync::Arc::new(lobe)
        .signed_trim_flux(brep_core::root_model::RootShellFluxLimits {
            axis: 2,
            origin: 0.,
            max_cells: 512,
            max_spans: 1000000,
            max_depth: 12,
            winding: Default::default(),
        })
        .unwrap();
    let [lo, hi] = volume.signed_bounds;
    // On [1.5,2.5] x [1,2], this component has thickness clamp(-z,0,1).
    // Both partial derivatives of z have magnitude <7 on the square;
    // clipping preserves this Lipschitz bound. The midpoint error is <=7/n.
    let n = 512;
    let mut reference = 0.;
    for i in 0..n {
        for j in 0..n {
            let x = 1.5 + (i as f64 + 0.5) / n as f64;
            let y = 1. + (j as f64 + 0.5) / n as f64;
            let h =
                3. * (x - 0.5 - y * (3. - y) / 32.) * ((x - 2.).powi(2) + (y - 1.5).powi(2) - 0.25);
            reference += (-h).clamp(0., 1.);
        }
    }
    reference /= (n * n) as f64;
    let error = 7. / n as f64 + 1e-9;
    assert!(
        lo > 0. && hi - lo < 0.15 && lo <= reference - error && reference + error <= hi,
        "flux interval {lo}..{hi}"
    );
    let hollow = |lo, hi| {
        let cavity = brep_core::cuboid(lo, hi).unwrap();
        let cut =
            brep_core::minkowski3d::curved::certify_enclosed_difference(deep.model(), &cavity, 0)
                .unwrap()
                .into_model();
        solid::qualify(cut, policy()).unwrap().into_solid().unwrap()
    };
    let remote = hollow([1., 1., -35.], [2., 2., -30.]);
    let near = hollow([1., 1., -3.], [2., 2., -1.]);
    assert_eq!(remote.model().bodies[0].inner_shells.len(), 1);
    assert_eq!(
        daughters
            .material_in_solid(&remote, 1, &directions, Default::default())
            .unwrap(),
        inside
    );
    assert!(
        daughters
            .material_in_solid(&near, 1, &directions, Default::default())
            .is_err()
    );
    // The bottom lies within the original control hull (minimum pole below -14)
    // but below the entire curved patch. Subdivision proves the separation.
    let closer = make(-12.);
    assert_eq!(
        daughters
            .material_in_solid(&closer, 1, &directions, Default::default())
            .unwrap(),
        inside
    );
    use solid::{
        BooleanFaceDisposition::{Discard, Keep, Reverse},
        BooleanMaterialOp::*,
        BooleanSourceSide::First,
    };
    for (op, expected) in [
        (Union, [Keep, Discard, Discard]),
        (Intersection, [Discard, Keep, Keep]),
        (Difference, [Keep, Discard, Discard]),
        (Xor, [Keep, Reverse, Reverse]),
    ] {
        assert_eq!(inside.map(|v| op.face_disposition(First, v)), expected);
    }
}

#[path = "support/mixed_graph_solid.rs"]
mod mixed_graph_solid;

#[test]
fn mixed_arc_and_oval_graph_bounds_closed_material() {
    let (roof, _) = mixed_material_fixture::curved_arc_and_oval();
    let body = mixed_graph_solid::below(&roof);
    assert_eq!(body.faces[1].surface, roof);
    let audit=solid::qualify(body,policy()).unwrap();
    let source = audit.into_solid().expect("Graph with a flat floor must enclose material");
    let target = solid::qualify(brep_core::cuboid([0.,0.,-1.], [3.,3.,0.]).unwrap(), policy())
        .unwrap().into_solid().unwrap();
    let (faces, owner) = brep_core::mixed_root_model::QualifiedInteriorSsCensus::discover_mixed_pair_between(
        [&source, &target], Default::default(), 12,
    ).unwrap();
    assert_eq!(faces[0], 1);
    assert!(faces[1] <= 1);
    owner.reverify().unwrap();
    let [a,b] = [0,1].map(|side| {
        let model = [source.model(), target.model()][side];
        brep_core::face_cut::mixed_face_contours(model, faces[side], &owner, side, 64)
            .unwrap().into_faces_automatic().unwrap()
    });
    let rays = [[0.,0.,1.],[1.,0.317,0.173],[0.239,1.,0.419]];
    let selected = b.material_in_solid(&source, faces[0], &rays, Default::default()).unwrap();
    let cap = &target.model().faces[faces[1]].surface;
    let mut visited = [false; 3];
    for (x,y) in [(0.1875,1.5),(1.125,1.5),(2.0625,1.5),(2.625,1.5)] {
        let uv = if faces[1] == 1 {[x/3.,y/3.]} else {[y/3.,x/3.]};
        let world = cap.evaluate(uv[0],uv[1]).unwrap().point;
        assert_eq!([world[0],world[1]], [x,y]);
        let height = 3.*(x-0.5-y*(3.-y)/32.)*((x-2.)*(x-2.)+(y-1.5)*(y-1.5)-0.25);
        let region = b.contours.region_at(uv,64).unwrap();
        let id = b.faces.iter().position(|f| f.region == region).unwrap();
        assert_eq!(selected[id], height > world[2]);
        visited[id] = true;
    }
    assert_eq!(visited,[true; 3]);
    let planes = a.coplanar_port_neighbours(&b, [0,0], 4096).unwrap();
    for end in planes {
        assert_eq!(end.charts[0].retained_axes, end.charts[1].retained_axes);
        assert_eq!(end.charts[0].omitted_axis, 1);
        for (port, model) in end.ports.iter().zip([source.model(), target.model()]) {
            assert_eq!(model.loops[port.wire].coedges[port.coedge].edge, port.edge);
        }
    }
    let assembly = a.join_intersection_walls_to_cap(&b, &source, [0,0], 1e-7, 4096, 4096, &rays, Default::default()).unwrap();
    assert_eq!(assembly.cap_inside, selected);
    let (lower_arc,order) = assembly.trace_opposite_cap().unwrap();
    lower_arc.reverify().unwrap();
    let mut discovery = nurbs_core::ss_intersection::ClosedSSBuildLimits::default();
    discovery.max_repairs = 128;
    discovery.max_charts = 192;
    discovery.seed_steps = 32;
    discovery.proposal_rectangles = 250_000;
    discovery.coverage.max_cells = 65_536;
    discovery.coverage.max_rectangles = 100_000;
    discovery.coverage.max_depth = 32;
    discovery.components.max_bridges = 191;
    let trimmed = assembly.trim_opposite_cap(&source,&target,discovery,100_000).unwrap();
    let strip=assembly.intersection_roof_strip(&trimmed,&target,&rays,Default::default()).unwrap();
    // Each crossing is identified by its wall and cap. Follow the directed
    // uses independently of the kernel's choice of starting edge.
    let endpoints = strip.boundary.each_ref().map(|edge| {
        use brep_core::face_cut::MixedRoofEdge::*;
        let (mut ends, reverse) = match edge {
            CapArc {opposite:false,reversed} => ([(0,false),(1,false)],*reversed),
            CapArc {opposite:true,reversed} => ([(order[0],true),(order[1],true)],*reversed),
            OriginalRim {wall,edge,reversed} => {
                let w=&strip.walls[*wall];
                assert_eq!(*edge,w.stations.crossings[0].edges[0]);
                ([(*wall,w.branch_station!=0),(*wall,w.branch_station!=1)],*reversed)
            }
        };
        if reverse {ends.reverse();}
        ends
    });
    for i in 0..4 { assert_eq!(endpoints[i][1],endpoints[(i+1)%4][0]); }
    use num_traits::ToPrimitive;
    for fraction in [0.,0.25,0.5,0.75,1.] {
        let top=strip.primary.open_parameter_bounds_at(fraction,96).unwrap();
        let bottom=strip.opposite.station(fraction,96).unwrap();
        let x=1.5*(top[0][0].to_f64().unwrap()+bottom[0][0].to_f64().unwrap());
        let y=3.*top[1][0].to_f64().unwrap();
        let height=3.*(x-0.5-y*(3.-y)/32.)*((x-2.).powi(2)+(y-1.5).powi(2)-0.25);
        assert!((-1. .. 0.).contains(&height));
    }
    let sewn=assembly.sew_intersection_shell(&b,&trimmed,&target,&rays,Default::default()).unwrap();
    assert_eq!(sewn.faces.len(),7);
    let source_cut=assembly.sew_source_difference_shell(&b,&trimmed,&target,&rays,Default::default()).unwrap();
    assert_eq!(source_cut.components.len(),2);
    let union=assembly.sew_union_shell(&b,&trimmed,&target,&rays,Default::default()).unwrap();
    let outer=union.union_outer_component.unwrap();
    assert_eq!(union.components.len(),2);
    let pocket=&union.components[1-outer];
    assert_eq!(pocket.len(),2);
    // The pocket is sealed by the lower cap and the roof disk under it.
    let pocket_sources: std::collections::BTreeSet<_>=pocket.iter().map(|&i|
        (union.faces[i].operand,union.faces[i].face)).collect();
    assert_eq!(pocket_sources,[(0,faces[0]),(1,0)].into_iter().collect());
    let xor=assembly.sew_xor_shells(&b,&trimmed,&target,&rays,Default::default()).unwrap();
    assert_eq!(xor.components.len(),4);
    for (is_xor, expected) in [(false,49077./160.+9.-7.12625),(true,49077./160.+9.-2.*7.12625)] {
        let [lo,hi]=assembly.combined_volume_bounds(0.01,1_000_000,is_xor).unwrap();
        assert!(lo<=expected && expected<=hi && hi-lo<=0.01);
    }
    let exterior_volume=assembly.source_difference_volume_bounds(0.01,262144).unwrap();
    assert!(exterior_volume[0]<=49077./160.-7.12625 && exterior_volume[1]>=49077./160.-7.12625);
    let wall_patches = assembly.exterior_planar_walls(1e-8,4096).unwrap();
    assert_eq!(wall_patches.len(),8);
    for patch in &wall_patches {
        for (i,e) in patch.boundary.iter().enumerate() {
            assert_eq!(e.ends[1],patch.boundary[(i+1)%patch.boundary.len()].ends[0]);
        }
    }
    let exterior = assembly.exterior_roof_regions(&trimmed,&target,&rays,Default::default()).unwrap();
    let mut visited = [[false;3];2];
    for i in 0..31 {
        for j in 0..3 {
            let uv = [(i as f64+0.3)/31.,(j as f64+0.41)/3.];
            let h = roof.evaluate(uv[0],uv[1]).unwrap().point[2];
            let mut kept = 0;
            for (side,(faces,selected)) in exterior.iter().enumerate() {
                let region = faces.contours.region_at(uv,64).unwrap();
                let index = faces.faces.iter().position(|f| f.region==region).unwrap();
                visited[side][index]=true;
                kept += usize::from(selected[index]);
            }
            assert_eq!(kept,usize::from(h < -1. || h > 0.));
        }
    }
    assert_eq!(visited,[[true;3];2]);
    let difference = assembly.sew_target_difference_shell(&b,&trimmed,&target,&rays,Default::default()).unwrap();
    assert_eq!(difference.components.len(),2);
    let difference_volume = assembly.target_difference_volume_bounds(0.01,65_536).unwrap();
    assert!(difference_volume[0] <= 9.-7.12625 && difference_volume[1] >= 9.-7.12625);
    let volume=assembly.intersection_volume_bounds(0.01,65_536).unwrap();
    assert!(7.11689<=volume[0] && volume[0]<=7.12625 && volume[1]>=7.12625 && volume[1]<=7.13559,
        "full clipped graph volume {volume:?}");
    let euler = sewn.vertex_count as isize - sewn.edge_count as isize
        + sewn.faces.iter().map(|f|2-f.loops.len() as isize).sum::<isize>();
    assert_eq!(euler,0,"The through-hole gives the connected shell genus one");
    let uncut=assembly.uncut_intersection_walls(4096).unwrap();
    assert_eq!(uncut.len(),2);
    for wall in uncut {
        let x=target.model().faces[wall.target_face].surface.control_points[0][0][0];
        assert_eq!(wall.retained,x==3.);
    }
    let patch=assembly.intersection_roof_annulus(&trimmed,&target,&rays,Default::default()).unwrap();
    assert_eq!((patch.outer,patch.hole),(0,1));
    let [u,v]=patch.witness;
    let z=source.model().faces[faces[0]].surface.evaluate(u,v).unwrap().point[2];
    assert!(z > -1. && z < 0.);
    assert_eq!(trimmed.hole_in_path, trimmed.retained_path);
    assert!(!trimmed.retain_disk);
    assert_eq!(trimmed.wall_ends, order);
    trimmed.oval.reverify().unwrap();
    let (complete, swapped) = lower_arc.complete_partition(discovery).unwrap();
    assert!(swapped);
    assert_eq!(complete.closed_branches().branches().len(), 1);
    let oval = nurbs_core::ss_intersection::order_closed_fiber_cycle(
        complete.closed_branches(),0,Default::default(),
    ).unwrap().to_second_transposed_wire(lower_arc.source(),Default::default()).unwrap();
    assert_eq!(oval.edges()[0].curve().source().second(), &target.model().faces[0].surface);
    oval.reverify().unwrap();
    for (uv, expected_inside, inside_oval) in [
        ([0.0625, 0.5],false,false), ([0.375,0.5],true,false),
        ([0.6875,0.5],false,true), ([0.875,0.5],true,false),
    ] {
        assert_eq!(!complete.on_positive_side_of_other(1,uv).unwrap(),expected_inside);
        let winding = nurbs_core::ss_intersection::qualify_original_ss_winding(&oval,1,[uv[1],uv[0]],Default::default()).unwrap();
        assert_eq!(winding.winding()!=0,inside_oval);
    }
    assert_ne!(order[0],order[1]);
    for e in &assembly.opposite_rim[assembly.inside_opposite_rim] {
        for node in e.nodes {
            if let brep_core::face_cut::WallNode::Vertex(id) = node {
                assert_eq!(target.model().vertices[id].point[0], 3.);
                assert_eq!(target.model().vertices[id].point[2], -1.);
            }
        }
    }
    let midpoint=lower_arc.station(0.5,96).unwrap();
    assert_eq!(midpoint[0],midpoint[3]);
    assert_eq!(midpoint[1],midpoint[2]);
    for port in &assembly.opposite_ports {
        assert_eq!(port.face, 0);
        assert_eq!(target.model().loops[port.wire].coedges[port.coedge].edge, port.edge);
        assert_eq!(port.uv[0][0], port.uv[0][1]); // y is U on the bottom cap
        assert!(port.uv[1][0] > num_rational::BigRational::from_integer(0.into()) && port.uv[1][1] < num_rational::BigRational::from_integer(1.into()));
    }
    for (partition, join) in assembly.walls.into_iter().zip(assembly.joins) {
        assert!(selected[join.cap_daughter] && partition.inside_source_face[join.wall_loop]);
        assert_eq!(partition.loops[join.wall_loop][join.wall_use].operand, 1);
        assert_ne!(partition.inside_source_face[0], partition.inside_source_face[1]);
        let retained = &partition.loops[usize::from(!partition.inside_source_face[0])];
        for edge in retained {
            for node in edge.nodes {
                if let brep_core::face_cut::WallNode::Vertex(id) = node {
                    assert_eq!(target.model().vertices[id].point[0], 3.);
                }
            }
        }
        let station = &partition.stations.crossings[partition.branch_station];
        assert!(target.model().loops[target.model().faces[faces[1]].outer].coedges.iter()
            .any(|c| c.edge == station.edges[1]));
        for walk in &partition.loops {
            assert_eq!(walk.len(), 4);
            assert_eq!(walk.iter().filter(|e| e.operand == 0).count(), 1);
            assert_eq!(walk.last().unwrap().nodes[1], walk[0].nodes[0]);
        }
        let intervals = partition.stations;
        assert_eq!(intervals.inside_face, [false,true,false]);
        let hits = intervals.crossings;
        assert_eq!(hits.len(), 2);
        assert_ne!(hits[0].edges[1], hits[1].edges[1]);
    }
    for (daughters, model) in [(a,source.model()), (b,target.model())] {
        assert_eq!(daughters.into_shell(0).unwrap().faces.len(), model.faces.len() + 2);
    }
}

#[test]
fn periodic_cylinder_half_cut_material_is_invariant_under_half_turn_of_seam() {
    let source = full_periodic_cylinder::source();
    let shifted = brep_core::transform::affine(&source, [
        [-1., 0., 0., 0.], [0., -1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ]).unwrap();
    let cutter = brep_core::cuboid([0., -2., -1.], [2., 2., 3.]).unwrap();
    for (seam, cylinder) in [("positive x", &source), ("negative x", &shifted)] {
        for (op, sign) in [("intersection", 1.), ("difference", -1.)] {
            let result = brep_core::operations::boolean(cylinder, &cutter, op)
                .unwrap_or_else(|err| panic!("{seam} {op}: {err}"));
            let body = solid::qualify(result, policy()).unwrap().into_solid().unwrap();
            body.reverify().unwrap();
            let volume = body.volume_bounds(solid::VolumeLimits {
                axis: 2, origin: 1., absolute_error: 0.06, cells: 100_000,
                spans: 200_000, domain_cells: 200_000, algebra: Default::default(),
            }).unwrap();
            let [lo, hi] = volume.positive_volume.expect(volume.reason);
            assert!((lo..=hi).contains(&std::f64::consts::PI) && hi - lo <= 0.06,
                "{seam} {op}: {lo}..{hi}");
            for x in [-0.875, 0.875] {
                for y in [-0.125, 0.125] {
                    let hit = body.classify_point([x, y, 1.], &[[0., 0., 1.]], 10_000, 100_000).unwrap();
                    assert_eq!(hit.parity, Some(x * sign > 0.), "{seam} {op}: ({x}, {y})");
                }
            }
        }
    }
}

#[test]
fn capped_half_cylinder_keeps_material_between_original_rim_and_new_section() {
    let source = full_periodic_cylinder::source();
    let cutter = brep_core::cuboid([0., -2., -1.], [2., 2., 1.]).unwrap();
    for sign in [1., -1.] {
        let cylinder = brep_core::transform::affine(&source, [
            [sign, 0., 0., 0.], [0., sign, 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
        ]).unwrap();
        let result = brep_core::operations::boolean(&cylinder, &cutter, "intersection").unwrap();
        let body = solid::qualify(result, policy()).unwrap().into_solid().unwrap();
        body.reverify().unwrap();
        let volume = body.volume_bounds(solid::VolumeLimits {
            axis: 2, origin: 0., absolute_error: 0.06, cells: 100_000,
            spans: 200_000, domain_cells: 200_000, algebra: Default::default(),
        }).unwrap();
        let [lo, hi] = volume.positive_volume.expect(volume.reason);
        assert!((lo..=hi).contains(&std::f64::consts::FRAC_PI_2) && hi-lo <= 0.06);
        for y in [-0.125, 0.125] {
            for (x,z,expected) in [(0.875,0.5,true),(-0.875,0.5,false),(0.875,1.5,false)] {
                let point = [x,y,z];
                let hit = body.classify_point(point, &[[0.,0.,1.]], 10_000, 100_000).unwrap();
                assert_eq!(hit.parity, Some(expected), "seam {sign}, point {point:?}");
            }
        }
    }
}

#[test]
fn short_ruled_operand_extends_past_opposite_hull_before_cap_trim() {
    let [base, transverse] = full_periodic_cylinder::orthogonal_cylinders();
    let finite = brep_core::transform::affine(&base, [
        [1.,0.,0.,0.], [0.,1.,0.,0.], [0.,0.,0.0625,1.], [0.,0.,0.,1.],
    ]).unwrap();
    let cut = brep_core::operations::intersect_with_algebraic_cap(&finite, &transverse, 1e-8, 100_000)
        .unwrap().expect("thin cap intersects the transverse solid");
    let volume = cut.volume_bounds(solid::VolumeLimits {
        axis: 0, origin: 0., absolute_error: 0.06, cells:100_000, spans:200_000,
        domain_cells:200_000, algebra:Default::default(),
    }).unwrap();
    let c = 0.875_f64;
    let r = (1. - c*c).sqrt();
    let reference = 2.*r.powi(3)/3. + 2.*r - 2.*c*c.acos();
    let [lo,hi] = volume.positive_volume.expect(volume.reason);
    assert!(lo > 0. && (lo..=hi).contains(&reference) && hi-lo <= 0.06);
}

#[test]
fn unequal_cylinder_implicit_branch_crosses_the_periodic_seam() {
    use nurbs_core::ss_intersection as ss;
    let [a,b] = full_periodic_cylinder::orthogonal_cylinders();
    let a = brep_core::transform::affine(&a, [
        [1.,0.,0.,0.], [0.,1.,0.,0.], [0.,0.,0.5,1.25], [0.,0.,0.,1.],
    ]).unwrap();
    let b = brep_core::transform::affine(&b, [
        [1.,0.,0.,0.], [0.,0.75,0.,0.], [0.,0.,0.75,0.], [0.,0.,0.,1.],
    ]).unwrap();
    let source = ss::FiberSources::new(&a.faces[0].surface, &b.faces[0].surface).unwrap();
    // At (1,0,3/4), the first wall crosses its seam and the second
    // wall crosses an internal rational knot. Certify both shores together.
    let chart = [[-0.01,0.01],[0.24,0.26],[1.965,2.035],[0.74,0.76]];
    let fiber = source.certify_quotient(chart, ss::FiberAxis::FirstU, Default::default())
        .unwrap().into_fiber().expect("regular implicit wall intersection across seam");
    let curve = std::sync::Arc::new(ss::OriginalSsRootCurve::from_quotient(fiber));
    let station = ss::OriginalSsRootPoint::new(curve, 0.).unwrap();
    let enclosure = station.enclose(Default::default()).unwrap();
    for (bounds, exact) in enclosure.world.iter().zip([1.,0.,0.75]) {
        assert!(bounds[0] <= exact && exact <= bounds[1]);
    }
}

#[test]
fn exact_ridge_reuses_the_wall_roof_vertex() {
    let [a,b]=full_periodic_cylinder::exact_ridge_pair();
    let profile=brep_core::operations::intersect_capped_transverse_profiles(&a,&b,0.002).unwrap().unwrap();
    use brep_core::operations::ProfileMaterial as M;
    let union=M::VERTICAL.boolean(M::TRANSVERSE,"union").unwrap();
    let flat=brep_core::cuboid([-3.,9./64.,-3.],[3.,3.,3.]).unwrap();
    let stock=brep_core::cuboid([-3.,0.,-3.],[3.,3.,3.]).unwrap();
    for k in [-0.125,0.125] {
        let tilted=brep_core::transform::affine(&stock,[[1.,0.,0.,0.],[k,1.,0.,0.],[0.,0.,1.,0.],[0.,0.,0.,1.]]).unwrap();
        for pair in [[&flat,&tilted],[&tilted,&flat]] {
            let cut=profile.subtract_crossed_boxes(union,pair,0.005).unwrap().unwrap();
            assert_eq!(cut.topology.bodies.len(),1);
            assert!(cut.topology.shells[0].closed);
            let ridge=cut.topology.edges.iter().find(|e|e.curve=="plane-plane:section").unwrap();
            let z=(0.75_f64.powi(2)-(9./64_f64).powi(2)).sqrt();
            for height in [-z,z] {
                let ids:Vec<_>=cut.topology.vertices.iter().enumerate().filter(|(_,v)|
                    v.point[0]==[9./(64.*k);2] && v.point[1]==[9./64.;2] &&
                    v.point[2][0]<=height && height<=v.point[2][1]).map(|(i,_)|i).collect();
                assert_eq!(ids.len(),1);
                assert!(ridge.vertices.contains(&ids[0]));
            }
            assert!(cut.volume_bounds[0]>0. && cut.volume_bounds[1]-cut.volume_bounds[0]<=0.005);
        }
    }
}

#[test]
fn unequal_transverse_cylinders_sew_implicit_edges_to_cap_and_bound_volume() {
    let [a,b] = full_periodic_cylinder::orthogonal_cylinders();
    let a = brep_core::transform::affine(&a, [
        [1.,0.,0.,0.], [0.,1.,0.,0.], [0.,0.,0.5,1.25], [0.,0.,0.,1.],
    ]).unwrap();
    let b = brep_core::transform::affine(&b, [
        [1.,0.,0.,0.], [0.,0.75,0.,0.], [0.,0.,0.75,0.], [0.,0.,0.,1.],
    ]).unwrap();
    let body = brep_core::operations::intersect_capped_transverse_profiles(&a,&b,0.002)
        .unwrap().expect("closed implicit profile boundary");
    let frame=[[0.,0.,1.,8.],[-1.,0.,0.,-4.],[0.,-1.,0.,2.],[0.,0.,0.,1.]];
    let (aw,bw)=(brep_core::transform::affine(&a,frame).unwrap(),brep_core::transform::affine(&b,frame).unwrap());
    let placed=brep_core::operations::PlacedTransverseProfile::intersect(&aw,&bw,0.002).unwrap().expect("placed pair");
    for operation in ["intersection","union","difference","xor"] {
        let material=M::VERTICAL.boolean(M::TRANSVERSE,operation).unwrap();
        let local=body.select_material(material,0.005).unwrap();
        let world=placed.select_material(material,0.005).unwrap();
        assert_eq!(local.volume_bounds,world.volume_bounds);
        assert_eq!(local.topology.shells,world.topology.shells);
        assert_eq!(local.topology.edges,world.topology.edges);
        for (p,r) in local.topology.vertices.iter().zip(world.topology.vertices.iter()) {
            for (w,(l,k,h)) in [(2,1.,8.),(0,-1.,-4.),(1,-1.,2.)].into_iter().enumerate() {
                let mut expected=p.point[l].map(|c|k*c+h);
                expected.sort_by(f64::total_cmp);
                assert!(r.point[w][0]<=expected[0] && expected[1]<=r.point[w][1]);
                assert!(r.point[w][1]-r.point[w][0]<1e-7);
            }
        }
    }
    let scaled=brep_core::transform::affine(&a,[[5.,0.,0.,0.],[0.,5.,0.,0.],[0.,0.,5.,0.],[0.,0.,0.,1.]]).unwrap();
    let tilted=brep_core::transform::affine(&b,[[4.,0.,-3.,0.],[0.,5.,0.,0.],[3.,0.,4.,0.],[0.,0.,0.,1.]]).unwrap();
    let [lower,upper]=brep_core::operations::independent_profile_cap_ports(&scaled,&tilted).unwrap().unwrap();
    assert!(upper.is_empty());
    assert_eq!(lower.len(),2);
    assert!(lower[0][1][1]<0. && lower[1][1][0]>0.);
    for p in lower {
        assert_eq!(p[2],[1.25;2]);
        assert!((p[0][0]-3.481917382).abs()<1e-8 && p[0][1]-p[0][0]<1e-10);
    }
    let independent=brep_core::operations::intersect_independent_profiles(&scaled,&tilted,0.625).unwrap().unwrap();
    assert!(independent.topology.shells[0].closed);
    assert_eq!((independent.topology.faces.len(), independent.topology.edges.len(), independent.topology.bodies.len()),(3,3,1));
    for edge in 0..3 {
        for i in 0..=32 {
            let p=independent.edge_point_bounds(edge,i as f64/32.).unwrap();
            let [x,y,z]=p.map(|v|(v[0]+v[1])/2.);
            assert!(p.iter().all(|v|v[1]-v[0]<1e-7));
            if edge!=1 {assert!((x*x+y*y-25.).abs()<1e-6)}
            if edge!=0 {assert!(((-0.6*x+0.8*z).powi(2)+y*y-3.75_f64.powi(2)).abs()<1e-6)}
            if edge!=2 {assert_eq!(z,1.25)}
            assert!(z>=1.25-1e-7 && z<=11.25);
        }
    }
    let va=250.*std::f64::consts::PI;
    let vb=281.25*std::f64::consts::PI;
    for (bits,total,ncommon,count) in [(7,va+vb,1.,1),(1,va,1.,1),(2,vb,1.,1),(3,va+vb,2.,2),(0,0.,0.,0)] {
        let selected=independent.select_material(M::from_bits(bits).unwrap(),0.625).unwrap();
        let [lo,hi]=selected.volume_bounds;
        assert!(lo<=total-ncommon*177.647584732 && hi>=total-ncommon*177.584523017 && hi-lo<=0.625);
        let t=&selected.topology;
        assert_eq!(t.bodies.len(),count);assert_eq!(t.shells.len(),count);
        let mut uses=vec![[0;2];t.edges.len()];
        for shell in &t.shells {
            assert!(shell.closed);
            for f in &shell.faces {
                let face=&t.faces[f.face];
                for ring in std::iter::once(&face.outer).chain(&face.holes) {
                    for c in &t.loops[*ring].coedges {uses[c.edge][usize::from(c.reversed^f.reversed)]+=1}
                }
            }
        }
        for edge in &t.edges {
            for (clock,id) in [0.,1.].into_iter().zip(edge.vertices) {
                let p=independent.material_curve_bounds(edge.curve,clock).unwrap();
                let v=t.vertices[id].point;
                for j in 0..3 {assert!(p[j][0]<=v[j][1] && v[j][0]<=p[j][1],"{} {clock} {j}",edge.curve)}
            }
        }
        assert!(uses.iter().all(|x|*x==[1,1]));
    }
    let crossing=brep_core::cuboid([3.375,-6.,1.5],[6.,6.,2.]).unwrap();
    let (cross_top,cv)=independent.two_wall_box_difference(&crossing,0.625).unwrap().unwrap();
    assert!(cv[0]<=177.584523017-4.148229267237416 && cv[1]>=177.647584732-4.146741535119708);
    for v in &cross_top.vertices[8..10] {
        assert_eq!(v.point[0],[3.375;2]);
        assert!((v.point[1][0].abs()-3.68908864084).abs()<1e-7);
        assert!(v.point[2][0]<=1.6898179988986612 && v.point[2][1]>=1.6898179988588709);
    }
    let deep=brep_core::cuboid([3.,-6.,1.5],[6.,6.,2.]).unwrap();
    for cutter in [&deep,&crossing] {
        let pocket=independent.two_wall_pocket(cutter,0.625).unwrap().unwrap();
        for (id,edge) in pocket.topology.edges.iter().enumerate() {
            for (t,v) in [0.,1.].into_iter().zip(edge.vertices) {
                assert_eq!(pocket.edge_point_bounds(id,t).unwrap(),pocket.topology.vertices[v].point);
            }
            for k in 1..32 {
                let p=pocket.edge_point_bounds(id,k as f64/32.).unwrap();
                assert!(p.iter().all(|[lo,hi]|lo<=hi && hi-lo<1e-7));
                let [x,y,z]=p.map(|[lo,hi]|(lo+hi)/2.);
                let first=(x*x+y*y-25.).abs()<1e-6;
                let second=((-0.6*x+0.8*z).powi(2)+y*y-3.75_f64.powi(2)).abs()<1e-6;
                let back=(x-cutter.vertices[0].point[0]).abs()<1e-7;
                match id {
                    0=>assert!(first && z==1.25),1=>assert!(second && z==1.25),
                    2..=4=>assert!(first && second),
                    5|6=>assert!(first && z==if id==5 {1.5} else {2.}),
                    7|8=>assert!(second && z==1.5),
                    9|10 if edge.curve.ends_with("generator")=>assert!(first && back),
                    9|10=>assert!(second && z==2.),
                    11|12=>assert!(back && z==if id==11 {1.5} else {2.}),
                    13|14=>assert!(second && back), _=>unreachable!()
                }
            }
        }
    }
    let (deep_top,deep_volume)=independent.two_wall_box_difference(&deep,0.625).unwrap().unwrap();
    assert_eq!((deep_top.vertices.len(),deep_top.edges.len(),deep_top.faces.len()),(10,15,7));
    assert!(deep_top.shells[0].closed);
    assert!(deep_volume[0]<=177.584523017-5.5403643859900376 && deep_volume[1]>=177.647584732-5.538533331114606);
    for (v,coord,expected) in [(2,0,3.414324701979355),(5,1,3.7016888037715034),(6,0,3.331132760543845),(9,1,3.7446628686666372)] {
        let [lo,hi]=deep_top.vertices[v].point[coord];
        assert!(lo<=expected+1e-11 && hi>=expected-1e-11 && hi-lo<1e-7);
    }
    let side=brep_core::cuboid([4.,-6.,1.5],[6.,6.,2.]).unwrap();
    let pocket=independent.side_box_pocket(&side,0.625).unwrap().unwrap();
    let (notch,volume)=(&pocket.topology,pocket.volume_bounds);
    for (id,edge) in notch.edges.iter().enumerate().skip(3) {
        for (t,v) in [0.,1.].into_iter().zip(edge.vertices) {
            assert_eq!(pocket.edge_point_bounds(id,t).unwrap(),notch.vertices[v].point);
        }
        for k in 1..32 {
            let p=pocket.edge_point_bounds(id,k as f64/32.).unwrap();
            assert!(p.iter().all(|[lo,hi]|lo<=hi && hi-lo<1e-7));
            let [x,y,z]=p.map(|[lo,hi]|(lo+hi)/2.);
            if id==3 || id==5 {assert!((x*x+y*y-25.).abs()<1e-7);} else {assert_eq!(x,4.);}
            if id<=6 {assert_eq!(z,if id<=4 {1.5} else {2.});}
            else {assert!((y-if id==7 {-3.} else {3.}).abs()<1e-7 && z>1.5 && z<2.);}
        }
    }
    assert_eq!(notch.bodies.len(),1);
    assert_eq!(notch.faces[1].holes.len(),1);
    assert!(notch.shells[0].closed);
    assert!(volume[0]<=177.584523017-2.044221621567324 && volume[1]>=177.647584732-2.043306094075506);
    assert!(volume[1]-volume[0]<=0.625);
    let box_below=brep_core::cuboid([-6.,-6.,-12.],[6.,6.,1.5]).unwrap();
    let box_above=brep_core::cuboid([-6.,-6.,1.5],[6.,6.,12.]).unwrap();
    let (stock,clipped)=independent.clip_axial_box(M::COMMON,&box_below,"difference",0.625).unwrap().unwrap();
    let (same_stock,same)=independent.clip_axial_box(M::COMMON,&box_above,"intersection",0.625).unwrap().unwrap();
    assert_eq!(stock,same_stock);
    assert_eq!(clipped.topology,same.topology);
    assert_eq!(clipped.volume_bounds,same.volume_bounds);
    assert!(clipped.topology.shells[0].closed);
    assert!(clipped.topology.vertices.iter().all(|v|v.point[2]==[1.5;2]));
    let [lo,hi]=clipped.volume_bounds;
    assert!(lo<=163.44942747015244 && hi>=163.50817857709055 && hi-lo<=0.625);
    let middle = brep_core::cuboid([-6., -6., 1.5], [6., 6., 2.]).unwrap();
    let split = independent.split_common_axial_box(&middle, 0.625).unwrap().expect("two retained axial pieces");
    assert_eq!(split.topology.bodies.len(), 2);
    assert_eq!(split.topology.shells.len(), 2);
    assert!(split.topology.shells.iter().all(|shell| shell.closed));
    let wider = brep_core::cuboid([-7., -8., 1.375], [8., 7., 2.125]).unwrap();
    let merged = split.merged_axial_cutter(&wider).unwrap().unwrap();
    let wider_split = independent.split_common_axial_box(&merged, 0.625).unwrap().unwrap();
    for ([lo,hi],[min,max]) in wider_split.component_bounds.into_iter().zip([
        [130.78975787651984,130.83840003564572], [7.143009710471243,7.145184088093822]
    ]) { assert!(lo<=min && hi>=max); }
    let upper_slot=brep_core::cuboid([-6.,-6.,2.125],[6.,6.,2.25]).unwrap();
    let (stack,volumes,total)=independent.split_common_axial_boxes(&[upper_slot,middle.clone()],0.625).unwrap().unwrap();
    assert_eq!(stack.bodies.len(),3);
    assert_eq!(stack.shells.len(),3);
    assert!(stack.shells.iter().all(|s|s.closed));
    assert_eq!(volumes.len(),3);
    for ([lo,hi],[min,max]) in volumes.into_iter().zip([[124.722976358418,124.76971116890039],
        [14.135095546442516,14.139406154546105],[6.22252693992259,6.224472435710227]]) {
        assert!(lo<=min && hi>=max);
    }
    assert!(total[1]-total[0]<=0.625);
    let disjoint = brep_core::cuboid([-7.,-7.,3.],[7.,7.,4.]).unwrap();
    assert!(split.merged_axial_cutter(&disjoint).unwrap().is_none());
    let partial = brep_core::cuboid([-7.,-7.,1.375],[4.,7.,2.125]).unwrap();
    assert!(split.merged_axial_cutter(&partial).unwrap().is_none());
    for (edge_id, edge) in split.topology.edges.iter().enumerate() {
        for (t, vertex) in [0., 1.].into_iter().zip(edge.vertices) {
            assert_eq!(split.edge_point_bounds(edge_id, t).unwrap(), split.topology.vertices[vertex].point);
        }
        for step in 1..32 {
            let point = split.edge_point_bounds(edge_id, step as f64 / 32.).unwrap();
            let [x, y, z] = point.map(|[lo, hi]| (lo + hi) / 2.);
            let on_first = (x*x + y*y - 25.).abs() < 1e-8;
            let on_second = ((-0.6*x + 0.8*z).powi(2) + y*y - 3.75_f64.powi(2)).abs() < 1e-8;
            match edge_id {
                2 | 7 | 8 => assert!(on_first && on_second),
                0 | 3 | 5 => assert!(on_first),
                _ => assert!(on_second),
            }
            if edge_id >= 3 { assert!((1.25..=1.5).contains(&z)); }
        }
    }
    for ([lo, hi], [ref_lo, ref_hi]) in split.component_bounds.into_iter().zip([
        [137.0122848165292, 137.06287247127213],
        [14.135095546442516, 14.139406154546105],
    ]) {
        assert!(lo <= ref_lo && hi >= ref_hi && hi-lo <= 0.625, "{lo}..{hi}");
    }
    assert!(split.volume_bounds[1] - split.volume_bounds[0] <= 0.625);
    let [lo,hi]=independent.volume_bounds;
    assert!(lo<=177.584523017 && hi>=177.647584732 && hi-lo<=0.625,"{lo}..{hi}");
    // A 3-4-5 rotation about Y after uniform scaling keeps the input poles exact.
    for (oblique,scale) in [
        ([[3.,0.,4.,8.],[0.,5.,0.,-4.],[-4.,0.,3.,2.],[0.,0.,0.,1.]],125.),
        ([[1.,0.,1.,8.],[0.,1.,0.,-4.],[0.,0.,2.,2.],[0.,0.,0.,1.]],2.),
    ] {
    let aw=brep_core::transform::affine(&a,oblique).unwrap();
    let bw=brep_core::transform::affine(&b,oblique).unwrap();
    let rotated=brep_core::operations::PlacedTransverseProfile::intersect(&aw,&bw,0.002*scale).unwrap().expect("oblique pair");
    for op in ["intersection","union","difference","xor"] {
        let mask=M::VERTICAL.boolean(M::TRANSVERSE,op).unwrap();
        let original=body.select_material(mask,0.005).unwrap();
        let world=rotated.select_material(mask,0.005*scale).unwrap();
        let [lo,hi]=world.volume_bounds;
        let [a,b]=original.volume_bounds.map(|v|scale*v);
        assert!(lo<=b && a<=hi && hi-lo<=0.005*scale);
        assert_eq!(world.topology.shells,original.topology.shells);
        assert_eq!(world.topology.edges,original.topology.edges);
        for (local,placed) in original.topology.vertices.iter().zip(&world.topology.vertices) {
            for i in 0..3 {
                let mid=oblique[i][3]+(0..3).map(|j|oblique[i][j]*(local.point[j][0]+local.point[j][1])/2.).sum::<f64>();
                assert!(placed.point[i][0]-1e-8<=mid && mid<=placed.point[i][1]+1e-8);
                assert!(placed.point[i][1]-placed.point[i][0]<1e-6);
            }
        }
    }
    }
    let t=body.topology();
    assert_eq!((t.bodies.len(),t.shells.len(),t.faces.len(),t.edges.len(),t.vertices.len()),(1,1,4,6,4));
    assert!(t.shells[0].closed && t.bodies[0].inner_shells.is_empty());
    let mut uses = vec![[0;2];t.edges.len()];
    for usage in &t.shells[0].faces {
        for c in &t.loops[t.faces[usage.face].outer].coedges {
            uses[c.edge][usize::from(c.reversed ^ usage.reversed)]+=1;
        }
    }
    assert!(uses.iter().all(|u| *u==[1,1]));
    for (id,e) in t.edges.iter().enumerate() {
        for (clock,&v) in [0.,1.].into_iter().zip(&e.vertices) {
            let point=body.edge_point_bounds(id,clock).unwrap();
            for (a,b) in point.iter().zip(t.vertices[v].point) {
                assert!(a[0]<=b[1] && b[0]<=a[1], "edge {id}, vertex {v}");
                assert!(a[1]-a[0]<1e-7);
            }
        }
    }
    for (id, x) in [(4,1.),(5,-1.)] {
        let mid=body.edge_point_bounds(id,0.5).unwrap();
        for (d,v) in mid.iter().zip([x,0.,0.75]) { assert!(d[0]<=v && v<=d[1]); }
    }
    use brep_core::operations::ProfileMaterial as M;
    let va = 2.*std::f64::consts::PI;
    let vb = 2.25*std::f64::consts::PI;
    let vi = 0.96955;
    for (left,op,right,expected,bodies) in [
        (M::VERTICAL,"union",M::TRANSVERSE,va+vb-vi,1),
        (M::VERTICAL,"difference",M::TRANSVERSE,va-vi,1),
        (M::TRANSVERSE,"difference",M::VERTICAL,vb-vi,1),
        (M::VERTICAL,"xor",M::TRANSVERSE,va+vb-2.*vi,2),
        (M::COMMON,"union",M::VERTICAL,va,1),
        (M::COMMON,"union",M::TRANSVERSE,vb,1),
        (M::COMMON,"difference",M::VERTICAL,0.,0),
    ] {
        let mask=left.boolean(right,op).unwrap();
        let out=body.select_material(mask,0.005).unwrap();
        assert_eq!(out.topology.bodies.len(),bodies);
        let [lo,hi]=out.volume_bounds;
        assert!(lo<=expected && expected<=hi && hi-lo<=0.005,"{op} {lo} {hi}");
        let mut uses=vec![[0;2];out.topology.edges.len()];
        for shell in &out.topology.shells {
            assert!(shell.closed);
            for usage in &shell.faces {
                for c in &out.topology.loops[out.topology.faces[usage.face].outer].coedges {
                    uses[c.edge][usize::from(c.reversed ^ usage.reversed)]+=1;
                }
            }
        }
        assert!(uses.iter().all(|pair| *pair==[1,1]));
        for (point,cell) in [([0.,0.,1.5],1),([1.5,0.,0.],2),([0.,0.,0.5],4),([3.,0.,0.],0)] {
            assert_eq!(body.material_contains(mask,point).unwrap(),Some(mask.bits() & cell !=0));
        }
    }
    let cutter = brep_core::cuboid([-3., 0., -3.], [3., 3., 3.]).unwrap();
    let union = M::VERTICAL.boolean(M::TRANSVERSE, "union").unwrap();
    let half = body.subtract_symmetry_box(union, &cutter, 0.005).unwrap().unwrap();
    assert_eq!(half.topology.bodies.len(), 1);
    assert!(half.topology.shells[0].closed);
    assert!(half.topology.vertices.iter().all(|v| v.point[1][1] <= 0.));
    let cut_points: Vec<_> = half.topology.vertices.iter().filter(|v| v.point[1] == [0.;2])
        .map(|v| [v.point[0][0], v.point[2][0]]).collect();
    for vertex in [[-2.,-0.75], [2.,-0.75], [-2.,0.75], [2.,0.75],
                   [-1.,0.75], [1.,0.75], [-1.,2.25], [1.,2.25]] {
        assert!(cut_points.contains(&vertex), "missing cap corner {vertex:?}");
    }
    let [low,high]=half.volume_bounds;
    assert!(low <= (va+vb-0.969590417)/2. && high >= (va+vb-0.9695049371)/2. && high-low <= 0.005);
    for slope in [-0.125_f64,0.125] {
        let map=[[1.,0.,0.,0.],[slope,1.,0.,0.],[0.,0.,1.,0.],[0.,0.,0.,1.]];
        let tilted=brep_core::transform::affine(&cutter,map).unwrap();
        let flat=brep_core::cuboid([-3.,-0.0625,-3.],[3.,3.,3.]).unwrap();
        let mut reflected=map;
        reflected[1][0]=-slope;
        let opposite=brep_core::transform::affine(&cutter,reflected).unwrap();
        let active=body.tighter_profile_cutters(union,[&cutter,&tilted,&opposite],0.005).unwrap();
        assert_eq!(active,vec![1,2]);
        let central=body.subtract_crossed_boxes(union,[&tilted,&opposite],0.005).unwrap().unwrap();
        assert_eq!(central.topology.faces.len(),12);
        assert!(central.topology.shells[0].closed);
        for v in &central.topology.vertices {
            let [x,y,_]=v.point;
            assert!(y[0] <= -0.125*x[0].abs().min(x[1].abs())+1e-12);
        }
        let [lo,hi]=central.volume_bounds;
        assert!(lo<=5.261252852501812 && hi>=5.261523561951314 && hi-lo<=0.005,"{lo}..{hi}");
        let mut shallow_map=map;
        shallow_map[1][0]=slope/2.;
        let shallow=brep_core::transform::affine(&cutter,shallow_map).unwrap();
        let leaning=body.subtract_crossed_boxes(union,[&shallow,&tilted],0.005).unwrap().unwrap();
        assert!(leaning.topology.shells[0].closed);
        assert_eq!(leaning.topology.faces.len(),12);
        let [lo,hi]=leaning.volume_bounds;
        assert!(lo<=5.960005282478207 && hi>=5.960277966304503 && hi-lo<=0.005,"{lo}..{hi}");
        for v in &leaning.topology.vertices {
            for k in [slope,slope/2.] {
                let [x,y,_]=v.point;
                assert!(y[0]<=(k*x[0]).max(k*x[1])+1e-12);
            }
        }
        let three=body.subtract_crossed_boxes(union,[&flat,&tilted,&opposite],0.005).unwrap().unwrap();
        assert_eq!(three.topology.faces.len(),13);
        assert!(three.topology.shells[0].closed);
        assert_eq!(three.topology.edges.iter().filter(|e|e.curve=="plane-plane:section").count(),2);
        let [lo,hi]=three.volume_bounds;
        assert!(lo <= 5.167573620481008 && hi >= 5.167784482763318 && hi-lo<=0.005,"{lo}..{hi}");
        let cut=body.subtract_symmetry_box(union,&tilted,0.005).unwrap().unwrap();
        for pair in [[&cutter,&tilted],[&tilted,&cutter]] {
            let crossed=body.subtract_crossed_boxes(union,pair,0.005).unwrap().unwrap();
            assert_eq!(crossed.topology.bodies.len(),1);
            assert!(crossed.topology.shells[0].closed);
            let [low,high]=crossed.volume_bounds;
            assert!(low <= 5.726219554829888 && high >= 5.726279460917583 && high-low<=0.005, "{low}..{high}");
            let ridge=crossed.topology.edges.iter().find(|e| e.curve=="plane-plane:section").unwrap();
            let mut ends=ridge.vertices.map(|v|crossed.topology.vertices[v].point);
            ends.sort_by(|a,b|a[2][0].total_cmp(&b[2][0]));
            assert_eq!(ends,[[[0.;2],[0.;2],[-0.75;2]],[[0.;2],[0.;2],[2.25;2]]]);
        }
        for (level,ref_lo,ref_hi) in [(-0.0625, 5.3983103566738535, 5.398427525941917), (0.0625, 5.960382329483853, 5.960459293454851), (-0.1875, 4.493241067222002, 4.493396639625867), (0.1875, 6.168577788439175, 6.168623298562734)] {
            let flat=brep_core::cuboid([-3.,level,-3.],[3.,3.,3.]).unwrap();
            for pair in [[&flat,&tilted],[&tilted,&flat]] {
                let cut=body.subtract_crossed_boxes(union,pair,0.005).unwrap().unwrap();
                assert!(cut.volume_bounds[0]<=ref_lo && cut.volume_bounds[1]>=ref_hi && cut.volume_bounds[1]-cut.volume_bounds[0]<=0.005);
                let e=cut.topology.edges.iter().find(|e|e.curve=="plane-plane:section").unwrap();
                let mut pts=e.vertices.map(|v|cut.topology.vertices[v].point);
                pts.sort_by(|a,b|a[2][0].total_cmp(&b[2][0]));
                let bottom=-(0.75_f64.powi(2)-level.powi(2)).sqrt();
                let top=if (level/slope).abs()>(1.-level.powi(2)).sqrt() {-bottom} else {2.25};
                for (pt,z) in pts.iter().zip([bottom,top]) {
                    assert_eq!(pt[0],[level/slope;2]);
                    assert_eq!(pt[1],[level;2]);
                    assert!(pt[2][0]<=z && z<=pt[2][1]);
                }
            }
        }
        // Select dominating planes over the whole source width. For levels
        // between the end planes the sloped and lower flat faces both remain.
        for (level,expected) in [(0.0625,vec![0,1]),(-0.0625,vec![1,2]),(-0.25,vec![2])] {
            let next=brep_core::cuboid([-3.,level,-3.],[3.,3.,3.]).unwrap();
            let active=body.tighter_profile_cutters(union,[&cutter,&tilted,&next],0.005).unwrap();
            assert_eq!(active,expected);
        }
        for level in [-0.375,-0.25,0.25,0.375] {
            let flat=brep_core::cuboid([-3.,level,-3.],[3.,3.,3.]).unwrap();
            let expected=body.subtract_symmetry_box(union,if level<0. {&flat} else {&tilted},0.005).unwrap().unwrap();
            let result=body.subtract_crossed_boxes(union,[&flat,&tilted],0.005).unwrap().unwrap();
            assert_eq!(result.topology,expected.topology);
            assert_eq!(result.volume_bounds,expected.volume_bounds);
        }
        assert_eq!(cut.volume_bounds,half.volume_bounds);
        assert_eq!(cut.topology.bodies.len(),1);
        let x=1./(1.+slope*slope).sqrt();
        let z=(0.75_f64.powi(2)-(slope*x).powi(2)).sqrt();
        for x in [-x,x] {
            assert!(cut.topology.vertices.iter().any(|v|v.point.iter().zip([x,slope*x,z]).all(|(b,y)|b[0]<=y && y<=b[1])));
        }
        for p in cut.topology.vertices.iter().map(|v|v.point) {
            assert!(p[1][0] <= (slope*p[0][0]).max(slope*p[0][1])+1e-12);
        }
    }
    // Independent circular-section oracle. The two section rectangles are
    // nested as |y| increases, so their union area decreases as well.
    let area=|y:f64| {
        let x=(1.-y*y).sqrt();
        let z=(0.75_f64.powi(2)-y*y).sqrt();
        4.*x+8.*z-2.*x*(z-0.25)
    };
    let dy=0.25/4096.;
    let slab_lo=(1..=4096).map(|i|dy*area(f64::from(i)*dy)).sum::<f64>();
    let slab_hi=(0..4096).map(|i|dy*area(f64::from(i)*dy)).sum::<f64>();
    for level in [-0.25,0.25] {
        let cutter=brep_core::cuboid([-3.,level,-3.],[3.,3.,3.]).unwrap();
        let cut=body.subtract_symmetry_box(union,&cutter,0.005).unwrap().unwrap();
        let [l,h]=cut.volume_bounds;
        let (sl,sh)=if level>0. {(slab_lo,slab_hi)} else {(-slab_hi,-slab_lo)};
        assert!(l <= (va+vb-0.969590417)/2.+sl && h >= (va+vb-0.9695049371)/2.+sh && h-l<=0.005);
        assert_eq!(cut.topology.bodies.len(),1);
        assert!(cut.topology.vertices.iter().all(|v| v.point[1][1] <= level));
    }
    let [lo,hi]=body.volume_bounds();
    assert!(lo<=0.96950493 && 0.96959042<=hi && hi-lo<=0.002, "volume {lo}..{hi}");
}

#[test]
fn pocket_level_coincides_with_wall_transition() {
    let [a,b]=full_periodic_cylinder::exact_pocket_pair();
    let source=brep_core::operations::intersect_independent_profiles(&a,&b,0.75).unwrap().expect("unit-weight intersecting profiles");
    for (lo,hi,vertices,edges) in [(2.2265625,2.5,6,11),(2.,2.2265625,8,13)] {
        let cutter=brep_core::cuboid([4.921875,-7.,lo],[7.,7.,hi]).unwrap();
        let pocket=source.two_wall_pocket(&cutter,0.75).unwrap().expect("exact coincident level");
        let t=&pocket.topology;
        let reference=if lo==2.2265625 {[442.715732822218,442.78852305790946]} else {[443.26258552374634,443.33528188212136]};
        let [min,max]=pocket.volume_bounds;
        assert!(min<=reference[0] && max>=reference[1] && max-min<=0.75);
        assert_eq!((t.vertices.len(),t.edges.len(),t.faces.len()),(vertices,edges,7));
        assert!(t.shells[0].closed);
        assert_eq!(t.vertices.iter().filter(|v|v.point[0]==[4.921875;2] && v.point[2]==[2.2265625;2]).count(),2);
        assert!(t.edges.iter().all(|e|e.vertices[0]!=e.vertices[1]));
        for (i,e) in t.edges.iter().enumerate(){
            for (clock,id) in [0.,1.].into_iter().zip(e.vertices) {
                assert_eq!(pocket.edge_point_bounds(i,clock).unwrap(),t.vertices[id].point);
            }
        }
    }
}

#[test]
fn cap_rim_tangencies_keep_their_order_and_split_into_simple_contacts() {
    let mut counts=Vec::new();
    for z in [-29.75,-29.625,-29.5] {
        let [a,b]=full_periodic_cylinder::tangent_cap_pair(z);
        let [lower,_]=brep_core::operations::independent_profile_cap_contacts(&a,&b).unwrap().unwrap();
        let mut angular: Vec<_> = (0..lower.len()).collect();
        let angle = |i: usize| lower[i].point[1][0].atan2(lower[i].point[0][0]);
        angular.sort_by(|&i,&j| angle(i).total_cmp(&angle(j)));
        for (&i,&j) in angular.iter().zip(angular.iter().cycle().skip(1)) {
            assert_eq!(lower[i].next_rim_contact,Some(j));
            assert_eq!(lower[i].rim_inside_second[1],lower[j].rim_inside_second[0]);
        }
        let near:Vec<_>=lower.iter().filter(|p|p.point[0][0]>15. && p.point[0][1]<40.).collect();
        if z == -29.625 {
            for (op,expected,vol) in [("intersection",&a,15360.),("union",&b,2420000.)] {
                let (selected,[lo,hi])=brep_core::operations::contained_profile_boolean(&a,&b,op,false,1.).unwrap().unwrap();
                assert_eq!(&selected,expected);
                assert!(lo<=vol && hi>=vol && hi-lo<=1.);
            }
            let (cavity,bounds)=brep_core::operations::contained_profile_boolean(&a,&b,"difference",true,1.).unwrap().unwrap();
            brep_core::solid_audit::audit_solid(&cavity).expect("audit touching cavity from serialized topology");
            let mut inverted = cavity.clone();
            for face in &mut inverted.shells[cavity.bodies[0].inner_shells[0]].faces {
                face.reversed = !face.reversed;
            }
            assert!(brep_core::solid_audit::audit_solid(&inverted).is_err());
            assert_eq!(bounds,[2404640.;2]);
            for (source, op, first, expected) in [
                (&a,"union",true,2420000.), (&b,"difference",false,15360.),
                (&b,"intersection",true,2404640.), (&a,"intersection",true,0.),
            ] {
                let (_, measured) = brep_core::operations::profile_cavity_boolean(&cavity,source,op,first,1.).unwrap().unwrap();
                assert_eq!(measured,[expected;2]);
            }
            assert_eq!(cavity.shells.len(),2);
            assert_eq!(cavity.bodies.len(),1);
            assert_eq!(cavity.bodies[0].inner_shells,vec![1]);
            assert_eq!(cavity.shells[0],b.shells[0]);
            for (original,inner) in a.shells[0].faces.iter().zip(&cavity.shells[1].faces){
                assert_eq!(inner.face,b.faces.len()+original.face);
                assert_ne!(inner.reversed,original.reversed);
            }
            for swapped in [false,true] {
                let result=brep_core::operations::contained_profile_boolean(&a,&b,"xor",swapped,1.).unwrap().unwrap();
                assert_eq!(result,(cavity.clone(),bounds));
            }
            let (empty,v)=brep_core::operations::contained_profile_boolean(&a,&b,"difference",false,1.).unwrap().unwrap();
            assert!(empty.bodies.is_empty());assert_eq!(v,[0.;2]);
            assert_eq!(near.len(),2);
            for c in &near {
                assert_eq!(c.multiplicity,2);
                assert_eq!(c.rim_inside_second,[true,true]);
                assert_eq!(c.branch_inside_first,[false,false]);
                assert!(c.point[0][0]<=29.25 && c.point[0][1]>=29.25);
                assert!(c.point[1][0].abs().min(c.point[1][1].abs())<=41.25 &&
                    c.point[1][0].abs().max(c.point[1][1].abs())>=41.25);
            }
        } else { assert!(near.iter().all(|c|c.multiplicity==1)); }
        counts.push(near.len());
    }
    assert_eq!(counts,[4,2,0]);
}

#[test]
fn cap_rim_cycle_at_partial_intersection_with_a_tangent_end() {
    let [a,b] = full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625,59.375);
    let [bottom,top] = brep_core::operations::independent_profile_cap_contacts(&a,&b).unwrap().unwrap();
    let (body,[lo,hi])=brep_core::operations::profile_end_cut_intersection(&a,&b,0.01).unwrap().unwrap();
    // Independent midpoint integration of the explicit weight-one section.
    let reference=455999.9532373114;
    assert!(lo<=reference && reference<=hi && hi-lo<=0.01 && hi<456000.);
    assert_eq!((body.bodies.len(),body.shells.len(),body.faces.len(),body.edges.len(),body.vertices.len()),(1,1,5,8,6));
    assert!(body.shells[0].closed);
    let (rest,loss)=brep_core::operations::profile_end_cut_difference(&a,&b,0.01).unwrap().unwrap();
    assert_eq!((rest.bodies.len(),rest.shells.len(),rest.faces.len(),rest.edges.len(),rest.vertices.len()),(2,2,6,6,4));
    assert!(rest.shells.iter().all(|s|s.closed));
    for (material,count,expected) in [(4,1,2420000.-reference),(6,3,2876000.-2.*reference),(7,1,2876000.-reference)] {
        let (out,[lower,upper])=brep_core::operations::profile_end_cut_region(&a,&b,0.1,material).unwrap().unwrap();
        assert_eq!(out.bodies.len(),count);
        assert!(out.shells.iter().all(|s|s.closed));
        assert!(lower<=expected && expected<=upper && upper-lower<=0.1);
        let wall=&out.faces[b.faces.iter().position(|f|f.surface.periodic_u).unwrap()];
        assert_eq!(wall.holes.len(),2);
    }

    assert!(loss[0]<=456000.-reference && loss[1]>=456000.-reference && loss[1]-loss[0]<=0.01);

    assert_eq!(bottom.len(),2);
    assert!(bottom.iter().all(|c| c.multiplicity==2 && c.rim_inside_second==[true,true]));
    assert_eq!(top.len(),4);
    assert!(top.iter().all(|c| c.multiplicity==1));
    assert_eq!(top.iter().filter(|c| c.rim_inside_second[1]).count(),2);
    assert!(bottom.iter().all(|c| c.next_wall_contact.is_none()));
    for (index,contact) in top.iter().enumerate() {
        for t in [0.,0.25,0.5,0.75,1.] {
            let p = brep_core::operations::profile_cap_trim_point(&a,&b,1,index,t).unwrap();
            if t==0. { assert_eq!(p,contact.point); }
            if t==1. { assert_eq!(p,top[contact.next_rim_contact.unwrap()].point); }
            let [x,y,z] = p.map(|b| (b[0]+b[1])/2.);
            let residual = |r:f64,u:f64| {
                let t = 1. - (1. - (u.abs()/r).min(1.)).sqrt();
                y.abs() - r*(1.-t*t)
            };
            let da = residual(48.,x);
            let db = residual(55.,0.8*z-0.6*x);
            assert!(da <= 1e-6 && db <= 1e-6);
            assert!((if contact.rim_inside_second[1] {da} else {db}).abs()<1e-6);
        }
    }
    let mut incident = vec![0;top.len()];
    for (i, from) in top.iter().enumerate() {
        if let Some([cap,j]) = from.next_wall_contact {
            assert_eq!(cap,1);
            assert_ne!(i,j);
            assert_eq!(from.point[1][0].is_sign_positive(),top[j].point[1][0].is_sign_positive());
            assert!(from.branch_inside_first[1] && top[j].branch_inside_first[0]);
            // Weight-one quadrants obey x=r(1-t²), |y|=r(2t-t²).
            // Recover z independently along the interior of each reported arc.
            let extent = |r:f64,y:f64| {
                let t = 1. - (1. - y.abs()/r).sqrt();
                r * (1. - t*t)
            };
            let shore = (0.8*from.point[2][0]-0.6*from.point[0][0]).signum();
            for step in 1..16 {
                let t=f64::from(step)/16.;
                let y=from.point[1][0]*(1.-t)+top[j].point[1][0]*t;
                let x=from.point[0][0].signum()*extent(48.,y);
                let z=(shore*extent(55.,y)+0.6*x)/0.8;
                assert!(z > -29.625 && z < 29.75);
            }
            incident[i]+=1;
            incident[j]+=1;
        }
    }
    assert_eq!(incident,vec![1;4]);
    for cap in [&bottom,&top] {
        let mut index = 0;
        let mut visited = vec![false;cap.len()];
        for _ in 0..cap.len() {
            assert!(!visited[index]);
            visited[index]=true;
            let next=cap[index].next_rim_contact.unwrap();
            assert_eq!(cap[index].rim_inside_second[1],cap[next].rim_inside_second[0]);
            index=next;
        }
        assert_eq!(index,0);
    }
    // Reverse B's extrusion direction and local normal by a half turn about Y.
    // The centered symmetric finite body occupies exactly the same point set.
    let flipped = brep_core::transform::affine(&b,[
        [-1.,0.,0.,0.],[0.,1.,0.,0.],[0.,0.,-1.,0.],[0.,0.,0.,1.]
    ]).unwrap();
    let rotated = brep_core::operations::independent_profile_cap_contacts(&a,&flipped).unwrap().unwrap();
    for (expected,actual) in [bottom,top].iter().zip(rotated) {
        assert_eq!(expected.len(),actual.len());
        for (left,right) in expected.iter().zip(actual) {
            assert_eq!(left.point,right.point);
            assert_eq!(left.next_wall_contact,right.next_wall_contact);
            assert_eq!(left.branch_inside_first,right.branch_inside_first);
        }
    }
    assert!(brep_core::operations::contained_profile_boolean(&a,&b,"intersection",false,1.).unwrap().is_none());
}

#[test]
fn independent_slab_cuts_retained_end_intersection() {
    let [a,b]=full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625,59.375);
    for (z,op,expected) in [([-3.,4.],"intersection",53760.),([0.,60.],"difference",227520.)] {
        let cutter=brep_core::cuboid([-50.,-50.,z[0]],[50.,50.,z[1]]).unwrap();
        let brep_core::operations::EndCutSlab::Solid(model,bounds)=brep_core::operations::clip_end_cut_slab(&a,&b,1,&cutter,op,0.01).unwrap().unwrap() else {panic!("Expected complete axial prism")};
        assert_eq!(bounds,[expected;2]);
        assert!(brep_core::solid_audit::audit_solid(&model).unwrap().ok);
        let mut heights=model.vertices.iter().map(|v|v.point[2]).collect::<Vec<_>>();
        heights.sort_by(f64::total_cmp);
        heights.dedup();
        assert_eq!(heights,if op=="intersection"{z}else{[-29.625,0.]});
    }
    let upper=brep_core::cuboid([-50.,-50.,0.],[50.,50.,60.]).unwrap();
    let central=brep_core::cuboid([-50.,-50.,-3.],[50.,50.,4.]).unwrap();
    for (material,bodies,expected) in [(1,1,228479.9532373114),(2,2,0.0467626886)] {
        let brep_core::operations::EndCutSlab::Trimmed{vertical,topology,volume}=
            brep_core::operations::clip_end_cut_slab(&a,&b,material,&upper,"intersection",0.1).unwrap().unwrap()
            else {panic!("Expected trimmed upper layer")};
        assert_eq!(topology.bodies.len(),bodies);
        assert!(topology.shells.iter().all(|s|s.closed));
        assert!(volume[0]<=expected && volume[1]>=expected && volume[1]-volume[0]<=0.1);
        let brep_core::operations::EndCutSlab::Solid(next,bounds)=
            brep_core::operations::clip_end_cut_slab(&vertical,&b,material,&central,"intersection",0.1).unwrap().unwrap()
            else {panic!("Expected complete inner layer or empty material")};
        assert_eq!(bounds,[if material==1 {30720.} else {0.};2]);
        assert_eq!(next.bodies.len(),usize::from(material==1));
    }
    let brep_core::operations::EndCutSlab::Split{intervals,volume,topology,layer_volumes}=
        brep_core::operations::clip_end_cut_slab(&a,&b,1,&central,"difference",0.1).unwrap().unwrap()
        else {panic!("Expected two disjoint axial layers")};
    assert_eq!(intervals,[[-29.625,-3.],[4.,29.75]]);
    assert_eq!(topology.bodies.len(),2);
    assert!(topology.shells.iter().all(|s|s.closed));
    assert_eq!(layer_volumes[0],[204480.;2]);
    assert!(volume[0]<=402239.9532373114 && volume[1]>=402239.9532373114 && volume[1]-volume[0]<=0.1);
    let brep_core::operations::EndCutSlab::Solid(gap,bounds)=
        brep_core::operations::clip_end_cut_intervals(&a,&b,1,&intervals,&central,"intersection",0.1).unwrap().unwrap()
        else {panic!("Expected empty gap")};
    assert!(gap.bodies.is_empty());assert_eq!(bounds,[0.;2]);
    let round_cutter=full_periodic_cylinder::round_slab(80.,-3.,4.);
    let brep_core::operations::EndCutSlab::Split{intervals:curved_ranges,volume:curved_volume,..}=
        brep_core::operations::clip_end_cut_slab(&a,&b,1,&round_cutter,"difference",0.1).unwrap().unwrap()
        else {panic!("Expected curved cutter to remove the same axial layer")};
    assert_eq!(curved_ranges,intervals);assert_eq!(curved_volume,volume);
    let narrow=full_periodic_cylinder::round_slab(10.,-3.,4.);
    let Some(brep_core::operations::EndCutSlab::Pocket { topology, volume, .. }) =
        brep_core::operations::clip_end_cut_slab(&a, &b, 1, &narrow, "difference", 0.1).unwrap()
    else { panic!("A narrow interior cutter must leave one body with a cavity") };
    assert_eq!(topology.bodies.len(), 1);
    assert_eq!(topology.bodies[0].inner_shells.len(), 1);
    assert_eq!(topology.shells.len(), 2);
    assert!(topology.shells.iter().all(|shell| shell.closed));
    let expected = 455999.9532373114 - 700. * std::f64::consts::PI;
    assert!(volume[0] <= expected && expected <= volume[1] && volume[1] - volume[0] <= 0.1);
}

#[test]
fn partial_width_cutter_intersects_retained_end_profile() {
    let [a,b]=full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625,59.375);
    let partial=brep_core::cuboid([0.,-50.,-3.],[50.,50.,4.]).unwrap();
    let brep_core::operations::EndCutSlab::Solid(side,volume)=brep_core::operations::clip_end_cut_slab(&a,&b,1,&partial,"intersection",0.1).unwrap().unwrap()
        else {panic!("Expected lateral half-profile")};
    assert!(side.shells.iter().all(|s|s.closed));
    assert!(volume[0]<=26880. && volume[1]>=26880. && volume[1]-volume[0]<=0.1);
    for (min,max,expected) in [([36.,-50.,-3.],[50.,50.,4.],4368.),([36.,0.,-3.],[50.,50.,4.],2184.),([1.,2.,-3.],[4.,6.,4.],84.),([20.,2.,29.5],[25.,6.,31.],5.)] {
        let tool=brep_core::cuboid(min,max).unwrap();
        let brep_core::operations::EndCutSlab::Solid(result,bounds)=brep_core::operations::clip_end_cut_slab(&a,&b,1,&tool,"intersection",0.1).unwrap().unwrap()
            else {panic!("Expected closed side section")};
        assert_eq!(bounds,[expected;2]);
        assert!(brep_core::solid_audit::audit_solid(&result).unwrap().ok);
    }
}

#[test]
fn end_intersection_pockets_cavities_and_through_holes() {
    use brep_core::operations::{clip_end_cut_slab,EndCutSlab};
    let [a,b]=full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625,59.375);
    for (z,depth,holes) in [
        ([29.5,31.],0.25,[0,1]), ([-31.,-28.625],1.,[1,0]),
        ([-2.,2.],4.,[0,0]), ([-31.,31.],59.375,[1,1])
    ] {
        let cutter=brep_core::cuboid([20.,2.,z[0]],[25.,6.,z[1]]).unwrap();
        let Some(EndCutSlab::Pocket{topology,volume,..})=clip_end_cut_slab(&a,&b,1,&cutter,"difference",0.1).unwrap()
            else {panic!("Expected rectangular subtraction")};
        assert_eq!(topology.bodies.len(),1);
        assert_eq!(topology.bodies[0].inner_shells.len(),usize::from(holes==[0,0]));
        assert!(topology.shells.iter().all(|s|s.closed));
        assert_eq!([topology.faces[0].holes.len(),topology.faces[1].holes.len()],holes);
        let expected=455999.9532373114-20.*depth;
        assert!(volume[0]<=expected && expected<=volume[1] && volume[1]-volume[0]<=0.1);
    }
}

fn assert_open_pocket(cutter: brep_core::Model, host: usize, holes: usize, removed: f64) {
    let [a, b] = full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625, 59.375);
    let Some(brep_core::operations::EndCutSlab::Pocket { topology, volume, .. }) =
        brep_core::operations::clip_end_cut_slab(&a, &b, 1, &cutter, "difference", 0.1).unwrap()
    else { panic!("Expected an open pocket on host face {host}") };
    assert_eq!(topology.bodies.len(), 1);
    assert_eq!(topology.shells.len(), 1);
    assert!(topology.shells[0].closed);
    assert_eq!(topology.faces[host].holes.len(), holes);
    let expected = 455999.9532373114 - removed;
    assert!(volume[0] <= expected && expected <= volume[1] && volume[1] - volume[0] <= 0.1,
        "Expected {expected} within {volume:?}");
}

#[test]
fn pocket_opens_on_rational_wall() {
    let cutter = brep_core::cuboid([36., 21., -3.], [50., 50., 4.]).unwrap();
    assert_open_pocket(cutter, 2, 2, 556.5);
}

#[test]
fn pocket_opens_on_circular_rim() {
    let cutter = full_periodic_cylinder::round_slab(2., 29.5, 31.);
    assert_open_pocket(cutter, 1, 1, std::f64::consts::PI);
}

#[test]
fn pocket_section_straddles_an_existing_cavity_wall() {
    let [a, b] = full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625, 59.375);
    let cutter = brep_core::cuboid([20., 2., -2.], [25., 6., 2.]).unwrap();
    let probe = brep_core::cuboid([22., 3., -1.], [28., 5., 1.]).unwrap();
    let Some(brep_core::operations::EndCutSlab::Solid(section, bounds)) =
        brep_core::operations::intersect_end_cut_pocket(&a, &b, &cutter, &probe, 0.1).unwrap()
    else { panic!("Missing section across the cavity wall") };
    assert_eq!(section.bodies.len(), 1);
    assert!(section.shells.iter().all(|shell| shell.closed));
    assert!(bounds[0] <= 12. && 12. <= bounds[1] && bounds[1] - bounds[0] <= 0.1);
}

#[test]
fn two_wall_box_bounds_volume_and_isolates_lateral_port() {
    use brep_core::operations::{independent_box_intersection_volume, profile_box_side_ports};
    let [a, b] = full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625, 59.375);
    let x = [-32., -26.];
    let z = [29.625, 29.75];
    let low = profile_box_side_ports(&a, &b, 1, 40., x, z).unwrap().unwrap();
    assert_eq!(low.len(), 1);
    assert_eq!(low[0][1], [40.; 2]);
    for (span, reference) in [(low[0][0], -31.191835884530846), (low[0][2], 29.663156168327223)] {
        assert!(span[0] <= span[1] && span[1] - span[0] < 1e-9);
        assert!((span[0] - reference).abs() < 1e-9);
    }
    assert!(profile_box_side_ports(&a, &b, 1, 43., x, z).unwrap().unwrap().is_empty());
    let high_x = profile_box_side_ports(&a, &b, 0, -26., [40.,43.], z).unwrap().unwrap();
    assert_eq!(high_x.len(), 1);
    assert_eq!(high_x[0][0], [-26.; 2]);
    let y = 2. * (48_f64 * 22.).sqrt() - 22.;
    let height = (5. * (2. * (55. * (55. - y)).sqrt() - (55. - y)) - 78.) / 4.;
    for (bounds, expected) in [(high_x[0][1], y), (high_x[0][2], height)] {
        assert!(bounds[0] <= expected && expected <= bounds[1]);
        assert!(bounds[1] - bounds[0] < 1e-9);
    }
    assert!(profile_box_side_ports(&a, &b, 0, -32., [40.,43.], z).unwrap().unwrap().is_empty());
    // Count all six box-face contacts. The lower face touches the branch
    // internally and must not be treated as another open end of the trim.
    let [layer, _] = full_periodic_cylinder::tangent_cap_pair_with_depth(z[0], z[1] - z[0]);
    let caps = brep_core::operations::independent_profile_cap_contacts(&layer, &b).unwrap().unwrap();
    let within_probe = |contact: &&brep_core::operations::IndependentCapContact| {
        let [cx, cy, _] = contact.point;
        cx[0] >= x[0] && cx[1] <= x[1] && cy[0] >= 40. && cy[1] <= 43.
    };
    let lower: Vec<_> = caps[0].iter().filter(within_probe).collect();
    assert_eq!(lower.len(), 1);
    assert_eq!(lower[0].multiplicity, 2);
    assert!(lower[0].point[0][0] <= -29.25 && -29.25 <= lower[0].point[0][1]);
    assert!(lower[0].point[1][0] <= 41.25 && 41.25 <= lower[0].point[1][1]);
    assert_eq!(caps[1].iter().filter(within_probe).count(), 0);
    use brep_core::operations::{profile_box_section_loop, SectionCarrier::*};
    let loop_at_entry = profile_box_section_loop(&a,&b,40.,x,z).unwrap().unwrap();
    let carriers = loop_at_entry.iter().map(|corner|corner.incoming).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(loop_at_entry.len(),5);
    assert_eq!(carriers, [MinVerticalWall, MaxTransverseWall, LowerCap, UpperCap, BoxMaxX].into_iter().collect());
    let side_contact = loop_at_entry.iter().zip(loop_at_entry.iter().cycle().skip(1))
        .find(|(p,r)| [p.incoming,r.incoming].contains(&MinVerticalWall)
            && [p.incoming,r.incoming].contains(&MaxTransverseWall)).unwrap().0;
    for (span,reference) in side_contact.point.iter().zip(low[0]) {
        assert!(span[0]<=reference[1] && reference[0]<=span[1]);
    }
    assert!(profile_box_section_loop(&a,&b,43.,x,z).unwrap().unwrap().is_empty());
    let segments = brep_core::operations::profile_box_wall_segments(
        &a, &b, [x[0],40.,z[0]], [x[1],43.,z[1]]
    ).unwrap().unwrap();
    assert_eq!(segments, vec![[low[0], lower[0].point], [lower[0].point, high_x[0]]]);
    let probe = brep_core::cuboid([x[0],40.,z[0]], [x[1],43.,z[1]]).unwrap();
    let Some(brep_core::operations::EndCutSlab::BoxSection {topology, volume, ..}) =
        brep_core::operations::clip_end_cut_slab(&a,&b,1,&probe,"intersection",0.001).unwrap()
    else { panic!("Missing two-wall solid"); };
    assert_eq!((topology.vertices.len(),topology.edges.len(),topology.faces.len()),(9,14,7));
    assert_eq!(topology.bodies.len(),1);
    assert!(topology.shells[0].closed);
    assert!(volume[0]<=1.00973994 && volume[1]>=1.00879664 && volume[1]-volume[0]<=0.001);
    let bounds = independent_box_intersection_volume(&a, &b, [x[0],40.,z[0]], [x[1],43.,z[1]], 0.001)
        .unwrap().unwrap();
    assert!(bounds[0] <= 1.00973994 && bounds[1] >= 1.00879664);
    assert!(bounds[1] - bounds[0] <= 0.001);
}

#[test]
fn two_wall_section_with_clear_lower_cap_keeps_one_vertical_patch() {
    let [a,b] = full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625,59.375);
    let probe = brep_core::cuboid([-32.,40.,29.5],[-26.,43.,29.75]).unwrap();
    let Some(brep_core::operations::EndCutSlab::BoxSection { topology,volume,.. }) =
        brep_core::operations::clip_end_cut_slab(&a,&b,1,&probe,"intersection",0.001).unwrap()
    else { panic!("Missing ordinary two-wall branch"); };
    assert_eq!((topology.vertices.len(),topology.edges.len(),topology.faces.len()),(8,12,6));
    assert_eq!(topology.bodies.len(),1);
    assert!(topology.shells[0].closed);
    assert!(volume[0]<=2.040195625 && volume[1]>=2.0392486539 && volume[1]-volume[0]<=0.001);
}

#[test]
fn two_wall_box_removes_branch_interval_below_the_cut() {
    let [a,b] = full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625,59.375);
    let probe = brep_core::cuboid([-32.,40.,29.640625],[-26.,43.,29.75]).unwrap();
    let Some(brep_core::operations::EndCutSlab::BoxSection { topology, volume, .. }) =
        brep_core::operations::clip_end_cut_slab(&a,&b,1,&probe,"intersection",0.001).unwrap()
    else { panic!("Missing section with two lower-rim crossings"); };
    assert_eq!((topology.vertices.len(),topology.edges.len(),topology.faces.len()),(10,15,7));
    assert_eq!(topology.bodies.len(),1);
    assert!(topology.shells[0].closed);
    assert_eq!(topology.edges.iter().filter(|e|e.curve=="wall:first-second").count(),2);
    assert!(volume[0]<=0.8807960371 && volume[1]>=0.8803838086 && volume[1]-volume[0]<=0.001);
}

#[test]
fn two_wall_face_charts_round_trip_every_oriented_coedge() {
    use brep_core::operations::{box_section_edge_bounds,box_section_uv_bounds};
    let [a,b]=full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625,59.375);
    let cutter=brep_core::cuboid([-32.,40.,29.640625],[-26.,43.,29.75]).unwrap();
    let clocks=[0.,0.125,0.5,0.875,1.];
    let (topology,world)=box_section_edge_bounds(&a,&b,&cutter,&clocks,0.01).unwrap().unwrap();
    let (_,uv)=box_section_uv_bounds(&a,&b,&cutter,&clocks,0.01).unwrap().unwrap();
    for (face,ring) in topology.faces.iter().zip(uv) {
        let coedges=&topology.loops[face.outer].coedges;
        assert_eq!(coedges.len(),ring.len());
        for (coedge,samples) in coedges.iter().zip(ring) {
            for (i,[u,v]) in samples.into_iter().enumerate() {
                assert!(u[0]<=u[1] && v[0]<=v[1] && u[1]-u[0]<1e-9 && v[1]-v[0]<1e-9);
                let point=face.surface.evaluate(u[0].midpoint(u[1]),v[0].midpoint(v[1])).unwrap().point;
                let expected=world[coedge.edge][if coedge.reversed {clocks.len()-1-i} else {i}];
                for (x,[lo,hi]) in point.iter().zip(expected) {
                    assert!(lo-1e-9<=*x && *x<=hi+1e-9,"{point:?} outside {expected:?}");
                }
            }
        }
    }
}

#[test]
fn two_wall_nested_difference_retains_the_layer_between_caps() {
    use brep_core::operations::{EndCutSlab, subtract_box_section_probe};

    let [a, b] = full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625, 59.375);
    let outer = brep_core::cuboid([-32., 40., 29.5], [-26., 43., 29.75]).unwrap();
    let inner = brep_core::cuboid([-32., 40., 29.640625], [-26., 43., 29.75]).unwrap();
    let Some(EndCutSlab::BoxSection { topology, volume, .. }) =
        subtract_box_section_probe(&a, &b, &outer, &inner, 0.001).unwrap()
    else { panic!("Missing curved layer between nested caps"); };
    assert_eq!(topology.bodies.len(), 1);
    assert_eq!(topology.shells.len(), 1);
    assert!(topology.shells[0].closed);
    assert_eq!((topology.vertices.len(), topology.edges.len(), topology.faces.len()), (9, 13, 6));
    let shared: Vec<_> = topology.edges.iter().filter(|edge| edge.curve == "wall:first-second").collect();
    assert_eq!(shared.len(), 1);
    let seam = shared[0];
    for endpoint in seam.vertices {
        assert_eq!(topology.vertices[endpoint].point[2], [29.640625; 2]);
    }
    let mut incidence = vec![[0usize; 2]; topology.edges.len()];
    for face_use in &topology.shells[0].faces {
        let face = &topology.faces[face_use.face];
        for coedge in &topology.loops[face.outer].coedges {
            incidence[coedge.edge][usize::from(coedge.reversed ^ face_use.reversed)] += 1;
        }
    }
    assert!(incidence.iter().all(|uses| *uses == [1, 1]));
    // Direct endpoint-sum enclosure of the remaining layer on 32768 intervals.
    let reference = [1.1590987794, 1.1591656223];
    assert!(volume[0] <= reference[1] && volume[1] >= reference[0]);
    assert!(volume[0] > 0. && volume[0] <= volume[1] && volume[1] - volume[0] <= 0.001);
    // Extending the subtrahend outside the original cutter must leave the
    // entire trimmed boundary, including the shared curve, unchanged.
    let overrun = brep_core::cuboid([-33., 39., 29.640625], [-25., 44., 30.]).unwrap();
    let Some(EndCutSlab::BoxSection { topology: extended, volume: bounds, .. }) =
        subtract_box_section_probe(&a, &b, &outer, &overrun, 0.001).unwrap()
    else { panic!("Missing layer after through cut"); };
    assert_eq!(extended, topology);
    assert_eq!(bounds, volume);

}

#[test]
fn two_wall_middle_cut_preserves_two_separate_solids() {
    use brep_core::operations::{EndCutSlab, subtract_box_section_probe};
    let [a,b] = full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625,59.375);
    let outer = brep_core::cuboid([-32.,40.,29.5],[-26.,43.,29.75]).unwrap();
    let middle = brep_core::cuboid([-33.,39.,29.640625],[-25.,44.,29.6484375]).unwrap();
    let Some(EndCutSlab::SeparatedBoxSections { topology, cutters, volume }) =
        subtract_box_section_probe(&a,&b,&outer,&middle,0.01).unwrap()
    else { panic!("Missing separated layers") };
    assert_eq!(topology.bodies.len(), 2);
    assert_eq!(topology.shells.len(), 2);
    assert!(topology.shells.iter().all(|shell| shell.closed));
    assert_ne!(topology.bodies[0].outer_shell,topology.bodies[1].outer_shell);
    assert!(cutters[0].vertices.iter().all(|v| v.point[2] <= 29.640625));
    assert!(cutters[1].vertices.iter().all(|v| v.point[2] >= 29.6484375));
    assert!(volume[0] <= 1.9756733581 && volume[1] >= 1.9754152548);
    assert!(volume[0] <= volume[1] && volume[1]-volume[0] <= 0.01);
}

#[test]
fn two_wall_symmetric_difference_matches_disjoint_layers_in_both_orders() {
    use brep_core::operations::{EndCutSlab, symmetric_box_sections};
    let [a,b] = full_periodic_cylinder::tangent_cap_pair_with_depth(-29.625,59.375);
    let slab = |z0,z1| brep_core::cuboid([-32.,40.,z0],[-26.,43.,z1]).unwrap();
    let bounds = [29.5,29.640625,29.6484375,29.75];
    let [low,first,second,high] = bounds;
    let parts = [slab(low,first),slab(second,high)];
    let overlapping = [slab(low,second),slab(first,high)];
    let mut expected = None;
    for [left,right] in [[&parts[0],&parts[1]], [&parts[1],&parts[0]],
                         [&overlapping[0],&overlapping[1]], [&overlapping[1],&overlapping[0]]] {
        let Some(EndCutSlab::SeparatedBoxSections { cutters,topology,volume }) =
            symmetric_box_sections(&a,&b,left,right,0.01).unwrap()
        else { panic!("Missing symmetric difference"); };
        assert_eq!(cutters,parts);
        assert_eq!(topology.bodies.len(),2);
        assert!(volume[0] <= 1.9756733581 && volume[1] >= 1.9754152548);
        if let Some((ref boundary, bounds)) = expected {
            assert_eq!(&topology,boundary);
            assert_eq!(volume,bounds);
        } else { expected=Some((topology,volume)); }
    }
}
