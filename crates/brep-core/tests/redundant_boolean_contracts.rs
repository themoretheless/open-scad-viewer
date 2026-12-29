//! Redundant Boolean-algebra and result-topology contracts.
//!
//! Axis-aligned boxes have exact interval-arithmetic volume oracles, so these
//! tests never use the same kernel operation to derive both sides of an
//! assertion. The rotated cases fall back to set identities (inclusion /
//! exclusion, difference, commutativity) that must hold for any regularized
//! Boolean, independently of how the boundary is constructed.

use brep_core::analysis::mass_properties;
use brep_core::{Model, boolean, cuboid, transform};
use brep_topology::explorer;

fn volume(model: &Model) -> f64 {
    if model.is_empty() {
        return 0.;
    }
    mass_properties(model, 1e-7, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn relative(actual: f64, expected: f64) -> f64 {
    if expected.abs() <= 1e-9 {
        (actual - expected).abs()
    } else {
        (actual - expected).abs() / expected.abs()
    }
}

fn assert_volume(actual: f64, expected: f64, what: &str) {
    assert!(
        relative(actual, expected) <= 1e-7,
        "{what}: actual={actual} expected={expected}"
    );
}

fn overlap_volume(a_min: [f64; 3], a_max: [f64; 3], b_min: [f64; 3], b_max: [f64; 3]) -> f64 {
    (0..3)
        .map(|axis| (a_max[axis].min(b_max[axis]) - a_min[axis].max(b_min[axis])).max(0.))
        .product()
}

fn assert_closed_result(model: &Model, expected_components: Option<usize>) {
    if model.is_empty() {
        return;
    }
    let report = model.validate().unwrap();
    assert!(report.topology_valid, "{report:?}");
    assert_eq!(report.boundary_edge_count, 0, "{report:?}");
    assert!(explorer::boundary_edges(&model.0).is_empty());
    assert!(explorer::non_manifold_edges(&model.0).is_empty());
    assert!(explorer::isolated_vertices(&model.0).is_empty());
    if let Some(expected_components) = expected_components {
        assert_eq!(
            explorer::connected_face_components(&model.0),
            expected_components
        );
    }
    assert_eq!(
        model
            .shells
            .iter()
            .map(|shell| shell.faces.len())
            .sum::<usize>(),
        model.faces.len()
    );
    assert!(model.shells.iter().all(|shell| shell.closed));

    let mut uses = vec![vec![]; model.edges.len()];
    for shell in &model.shells {
        for use_ in &shell.faces {
            let face = &model.faces[use_.face];
            for loop_ in std::iter::once(&face.outer).chain(&face.holes) {
                for coedge in &model.loops[*loop_].coedges {
                    uses[coedge.edge].push(coedge.reversed ^ use_.reversed);
                }
            }
        }
    }
    for (edge, directions) in uses.iter().enumerate() {
        if model.edges[edge].degenerate {
            continue;
        }
        assert_eq!(directions.len(), 2, "edge {edge} uses");
        assert_ne!(directions[0], directions[1], "edge {edge} orientation");
    }
}

#[test]
fn axis_aligned_box_booleans_match_the_interval_volume_oracle() {
    // A deterministic corpus that touches every arrangement class: disjoint,
    // face/edge/corner contact, partial overlap, containment and identity.
    type BoxCase = ([f64; 3], [f64; 3], [f64; 3], [f64; 3]);
    let corpus: [BoxCase; 8] = [
        ([0., 0., 0.], [2., 2., 2.], [3., 0., 0.], [5., 2., 2.]),
        ([0., 0., 0.], [2., 2., 2.], [2., 0., 0.], [4., 2., 2.]),
        ([0., 0., 0.], [4., 4., 4.], [2., 2., 2.], [6., 6., 6.]),
        ([0., 0., 0.], [4., 4., 4.], [3., 3., 3.], [5., 5., 5.]),
        ([0., 0., 0.], [4., 4., 4.], [0., 0., 0.], [4., 4., 4.]),
        ([0., 0., 0.], [4., 4., 4.], [-1., 3., 3.], [5., 5., 5.]),
        ([0., 0., 0.], [4., 4., 4.], [3.5, -1., -1.], [5., 5., 5.]),
        ([0., 0., 0.], [4., 4., 4.], [1., 1., 3.], [3., 3., 5.]),
    ];

    for (index, (a_min, a_max, b_min, b_max)) in corpus.into_iter().enumerate() {
        let a = cuboid(a_min, a_max).unwrap();
        let b = cuboid(b_min, b_max).unwrap();
        let va = volume(&a);
        let vb = volume(&b);
        let vi = overlap_volume(a_min, a_max, b_min, b_max);
        assert_volume(va, (0..3).map(|i| a_max[i] - a_min[i]).product(), "va");
        assert_volume(vb, (0..3).map(|i| b_max[i] - b_min[i]).product(), "vb");

        let op = |name: &str| {
            boolean(&a, &b, name).unwrap_or_else(|error| {
                panic!("corpus[{index}] {name}: {error:?}");
            })
        };
        let union = op("union");
        let intersection = op("intersection");
        let difference = op("difference");
        let xor = boolean(&a, &b, "xor");
        let expected_union = va + vb - vi;
        let expected_difference = va - vi;
        let expected_xor = va + vb - 2. * vi;
        assert_volume(volume(&union), expected_union, "union");
        assert_volume(volume(&intersection), vi, "intersection");
        assert_volume(volume(&difference), expected_difference, "difference");
        let union_components = [2, 1, 1, 1, 1, 1, 1, 1][index];
        assert_eq!(
            explorer::connected_face_components(&union.0),
            union_components,
            "corpus[{index}] union components"
        );
        assert_closed_result(&union, None);
        assert_closed_result(&intersection, Some(if vi == 0. { 0 } else { 1 }));
        assert_closed_result(
            &difference,
            Some(if expected_difference == 0. { 0 } else { 1 }),
        );
        assert_eq!(intersection.is_empty(), vi == 0., "intersection emptiness");

        // Overlapping boxes can produce a non-manifold seam between the two
        // removed regions of the symmetric difference; those cases refuse.
        let xor = match (index, xor) {
            (2 | 3 | 5 | 6 | 7, Err(error)) => {
                assert_eq!(error.code, "BREP_UNSUPPORTED_OPERATION");
                None
            }
            (_, Ok(result)) => Some(result),
            (_, Err(error)) => panic!("corpus[{index}] xor: {error:?}"),
        };
        if let Some(xor) = &xor {
            assert_volume(volume(xor), expected_xor, "xor");
            assert_closed_result(xor, None);
            assert_eq!(
                xor.is_empty(),
                expected_xor.abs() <= 1e-9,
                "corpus[{index}] xor emptiness: expected {expected_xor}, volume {}",
                volume(xor)
            );
        }
    }
}

#[test]
fn rotated_convex_boxes_obey_set_algebra_and_commutativity() {
    let angle: f64 = 0.55;
    let (sin, cos) = angle.sin_cos();
    let rotate = |point: [f64; 3]| {
        [
            cos * point[0] - sin * point[1] + 2.,
            sin * point[0] + cos * point[1] - 1.,
            point[2] + 0.5,
        ]
    };
    let place = |model: &Model| {
        transform::affine(
            model,
            [
                [cos, -sin, 0., 2.],
                [sin, cos, 0., -1.],
                [0., 0., 1., 0.5],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap()
    };
    let a = place(&cuboid([-2., -1., -1.], [2., 1., 1.]).unwrap());
    let b = place(&cuboid([-1., -2., -0.5], [1., 2., 1.5]).unwrap());
    let va = volume(&a);
    let vb = volume(&b);
    assert_volume(va, 4. * 2. * 2., "rotated a");
    assert_volume(vb, 2. * 4. * 2., "rotated b");
    // The transform must preserve the volume of each authored body even when
    // the points are not aligned with the world axes.
    let moved = rotate([1., 0.5, 0.25]);
    let moved_volume = volume(
        &transform::affine(
            &cuboid([0.; 3], [1.; 3]).unwrap(),
            [
                [cos, -sin, 0., moved[0]],
                [sin, cos, 0., moved[1]],
                [0., 0., 1., moved[2]],
                [0., 0., 0., 1.],
            ],
        )
        .unwrap(),
    );
    assert_volume(moved_volume, 1., "rigid transform volume");

    let union = boolean(&a, &b, "union").unwrap();
    let intersection = boolean(&a, &b, "intersection").unwrap();
    let difference = boolean(&a, &b, "difference").unwrap();
    let vu = volume(&union);
    let vi = volume(&intersection);
    let vd = volume(&difference);
    assert_volume(vu + vi, va + vb, "inclusion-exclusion");
    assert_volume(vd + vi, va, "difference decomposition");
    assert_volume(
        volume(&boolean(&b, &a, "union").unwrap()),
        vu,
        "union commutes",
    );
    assert_volume(
        volume(&boolean(&b, &a, "intersection").unwrap()),
        vi,
        "intersection commutes",
    );
    for result in [&union, &intersection, &difference] {
        assert_closed_result(result, None);
    }
}

#[test]
fn identities_and_regularized_empty_results_are_consistent() {
    let a = cuboid([0., 0., 0.], [3., 4., 5.]).unwrap();
    let va = volume(&a);
    for operation in ["union", "intersection"] {
        let result = boolean(&a, &a, operation).unwrap();
        assert_volume(volume(&result), va, operation);
        assert_closed_result(&result, Some(1));
    }
    for operation in ["difference", "xor"] {
        let result = boolean(&a, &a, operation).unwrap();
        assert!(result.is_empty(), "{operation}: {result:?}");
        assert!(result.validate().is_ok());
        assert_volume(volume(&result), 0., operation);
    }

    // A difference into an exactly matching cavity is a valid empty solid and
    // remains a legal operand for the next operation.
    let empty = boolean(
        &cuboid([0.; 3], [2.; 3]).unwrap(),
        &cuboid([0.; 3], [2.; 3]).unwrap(),
        "difference",
    )
    .unwrap();
    assert!(empty.is_empty());
    assert_volume(volume(&empty), 0., "empty volume");
    assert_closed_result(&empty, Some(0));
}

#[test]
fn nested_cavity_and_through_cut_preserve_shell_roles_and_volume() {
    let outer = cuboid([0., 0., 0.], [10., 10., 10.]).unwrap();
    let inner = cuboid([3., 3., 3.], [7., 7., 7.]).unwrap();
    let shelled = boolean(&outer, &inner, "difference").unwrap();
    assert_volume(volume(&shelled), 1000. - 64., "cavity volume");
    assert_eq!(shelled.bodies.len(), 1);
    assert_eq!(shelled.shells.len(), 2);
    assert_eq!(shelled.bodies[0].inner_shells.len(), 1);
    assert!(shelled.shells.iter().all(|shell| shell.closed));
    assert_closed_result(&shelled, None);

    // The cutter intersects only the two 3 mm thick walls; the middle 4 mm is
    // already cavity and must not be counted a second time.
    let cutter = cuboid([4., 4., -1.], [6., 6., 11.]).unwrap();
    let drilled = boolean(&shelled, &cutter, "difference").unwrap();
    assert_volume(volume(&drilled), 936. - 24., "drilled cavity volume");
    assert_closed_result(&drilled, None);

    // Unioning the original cavity back is an identity on the material set.
    let restored = boolean(&shelled, &inner, "union").unwrap();
    assert_volume(volume(&restored), 1000., "restored volume");
    assert_closed_result(&restored, Some(1));
}

#[test]
fn disconnected_union_uses_real_bodies_and_stays_operable() {
    let left = cuboid([0., 0., 0.], [2., 2., 2.]).unwrap();
    let right = cuboid([5., 0., 0.], [7., 2., 2.]).unwrap();
    let joined = boolean(&left, &right, "union").unwrap();
    assert_volume(volume(&joined), 16., "disjoint union volume");
    assert_eq!(joined.bodies.len(), 2);
    assert_eq!(joined.shells.len(), 2);
    assert_closed_result(&joined, Some(2));

    let cutter = cuboid([-1., -1., -1.], [3., 3., 3.]).unwrap();
    let cut = boolean(&joined, &cutter, "difference").unwrap();
    assert_volume(volume(&cut), 8., "one surviving component");
    assert_eq!(cut.bodies.len(), 1);
    assert_closed_result(&cut, Some(1));
}

#[test]
fn shared_boundary_contacts_do_not_create_nonmanifold_or_duplicate_faces() {
    let a = cuboid([0., 0., 0.], [2., 2., 2.]).unwrap();
    let b = cuboid([2., 0., 0.], [4., 2., 2.]).unwrap();
    let union = boolean(&a, &b, "union").unwrap();
    assert_volume(volume(&union), 16., "face contact union");
    assert_closed_result(&union, Some(1));
    // The shared internal face is removed; the outer boundary of the union is
    // a single 4 x 2 x 2 box with six faces (up to a legal split).
    assert_volume(volume(&union), 4. * 2. * 2., "box union volume");
    let intersection = boolean(&a, &b, "intersection").unwrap();
    assert!(intersection.is_empty());

    // Bodies that touch along an edge or in a corner only remain two
    // independently closed bodies.
    let edge_touching = cuboid([2., 2., 0.], [4., 4., 2.]).unwrap();
    let result = boolean(&a, &edge_touching, "union").unwrap();
    assert_volume(volume(&result), 16., "edge contact union");
    assert_closed_result(&result, Some(2));
    let corner_touching = cuboid([2., 2., 2.], [4., 4., 4.]).unwrap();
    let result = boolean(&a, &corner_touching, "union").unwrap();
    assert_volume(volume(&result), 16., "corner contact union");
    assert_closed_result(&result, Some(2));
}

#[test]
fn failed_or_unknown_operations_leave_operands_byte_identical() {
    let a = cuboid([0., 0., 0.], [3., 4., 5.]).unwrap();
    let mut sheet = cuboid([1., 1., 1.], [2., 2., 2.]).unwrap();
    sheet.bodies.clear();
    for shell in &mut sheet.shells {
        shell.closed = false;
    }
    sheet.rebuild_topology_ids();
    let before_a = format!("{a:?}");
    let before_sheet = format!("{sheet:?}");

    for operation in ["merge", "", "UNION", "subtract", "difference "] {
        let error = boolean(&a, &a, operation).unwrap_err();
        assert!(!error.code.is_empty(), "{operation:?}");
    }
    assert_eq!(format!("{a:?}"), before_a);
    assert_eq!(format!("{sheet:?}"), before_sheet);

    let error = boolean(&a, &sheet, "union").unwrap_err();
    assert_eq!(error.code, "BREP_SHEET_BOOLEAN_REQUIRES_SEMANTICS");
    assert_eq!(format!("{a:?}"), before_a);
    assert_eq!(format!("{sheet:?}"), before_sheet);
}

#[test]
fn deterministic_generic_box_corpus_obeys_exact_interval_volume_oracles() {
    // Deterministic xorshift corpus with generic quarter-millimetre
    // coordinates: no random-state dependency and no deliberate face/edge
    // coincidence, so every result exercises the general arrangement path.
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % 71) as f64 / 4. - 7.
    };
    let unit = |value: f64| value.rem_euclid(1.);
    let mut cases = 0;
    for _ in 0..20 {
        let a_min = [next(), next(), next()];
        let a_ext = [
            1. + 1.5 * unit(next()),
            1. + 1.5 * unit(next()),
            1. + 1.5 * unit(next()),
        ];
        // Keep B straddling A in every axis so the generic arrangement path is
        // exercised for overlap rather than wasting the corpus on misses.
        let b_min = [
            a_min[0] + 0.75 * unit(next()) - 0.5,
            a_min[1] + 0.75 * unit(next()) - 0.5,
            a_min[2] + 0.75 * unit(next()) - 0.5,
        ];
        let b_ext = [
            1.5 + 1.5 * unit(next()),
            1.5 + 1.5 * unit(next()),
            1.5 + 1.5 * unit(next()),
        ];
        let a_max = [
            a_min[0] + a_ext[0],
            a_min[1] + a_ext[1],
            a_min[2] + a_ext[2],
        ];
        let b_max = [
            b_min[0] + b_ext[0],
            b_min[1] + b_ext[1],
            b_min[2] + b_ext[2],
        ];
        let va = a_ext[0] * a_ext[1] * a_ext[2];
        let vb = b_ext[0] * b_ext[1] * b_ext[2];
        let vi = overlap_volume(a_min, a_max, b_min, b_max);
        if vi <= 1e-9 {
            continue;
        }
        let a = cuboid(a_min, a_max).unwrap();
        let b = cuboid(b_min, b_max).unwrap();
        assert_volume(volume(&a), va, "random a");
        assert_volume(volume(&b), vb, "random b");
        for (operation, expected) in [
            ("union", va + vb - vi),
            ("intersection", vi),
            ("difference", va - vi),
        ] {
            let result = boolean(&a, &b, operation).unwrap();
            assert_volume(volume(&result), expected, operation);
            assert_closed_result(&result, None);
        }
        cases += 1;
    }
    assert_eq!(cases, 20);
}
