use brep_core::{
    GearSpec, gear,
    gear::{ToothEdit, edit_gear_tooth},
};

fn plan(sector: usize) -> ToothEdit {
    ToothEdit {
        sector,
        flank: 0,
        pole: 2,
        offset_mm: [0.001, -0.0005],
        preserve_tangents: true,
    }
}

#[test]
fn sparse_tooth_edits_keep_adjacent_flanks_and_names() {
    for (teeth, internal, helix, herringbone) in [
        (6, false, 0., false),
        (16, false, 20., true),
        (40, true, 15., false),
    ] {
        let spec = GearSpec {
            module: 1.5,
            teeth,
            internal,
            height: 5.,
            helix_angle_deg: helix,
            herringbone,
            clearance: 0.1,
            backlash: 0.05,
            rim_width: 2.,
            ..Default::default()
        };
        let root = gear(&spec).unwrap();
        let first = edit_gear_tooth(&root, &spec, plan(teeth - 1)).unwrap();
        assert_eq!(first.model.1, root.1);
        assert_eq!(first.model.vertices, root.vertices);
        assert_eq!(first.model.validate().unwrap().boundary_edge_count, 0);
        assert!(first.tangent_controls_preserved && first.residual_bytes_after > 0);
        let count = root.vertices.len() / if herringbone { 3 } else { 2 };
        let changed: Vec<_> = (0..count)
            .filter(|&i| root.edges[i] != first.model.edges[i])
            .collect();
        assert_eq!(changed, vec![first.bottom_edge]);
        for (i, (a, b)) in root.edges[first.bottom_edge]
            .curve
            .control_points
            .iter()
            .zip(&first.model.edges[first.bottom_edge].curve.control_points)
            .enumerate()
        {
            if i == 2 {
                assert_eq!(&a[..2], first.control_before);
                assert_eq!(&b[..2], first.control_after);
            } else {
                assert_eq!(a, b);
            }
        }
        let second = edit_gear_tooth(
            &first.model,
            &spec,
            ToothEdit {
                flank: 1,
                ..plan(0)
            },
        )
        .unwrap();
        assert_ne!(second.bottom_edge, first.bottom_edge);
        assert_eq!(
            second.model.edges[first.bottom_edge],
            first.model.edges[first.bottom_edge]
        );
        assert_eq!(second.model.1, root.1);
        assert_eq!(second.model.validate().unwrap().boundary_edge_count, 0);
        assert!(second.winding.iter().all(|w| w.abs() == 1));
        assert_eq!(second.radial_ranges.len(), if internal { 2 } else { 1 });
    }
}
#[test]
fn no_inferred_coordinates_when_stock_or_pole_does_not_agree() {
    let spec = GearSpec {
        teeth: 8,
        helix_angle_deg: -15.,
        ..Default::default()
    };
    let base = gear(&spec).unwrap();
    let saved = base.clone();
    let keep = plan(0);
    for invalid in [
        ToothEdit { pole: 0, ..keep },
        ToothEdit { pole: 1, ..keep },
        ToothEdit {
            pole: usize::MAX,
            ..keep
        },
        ToothEdit { flank: 2, ..keep },
        plan(8),
        ToothEdit {
            offset_mm: [0., 0.],
            ..keep
        },
        ToothEdit {
            offset_mm: [f64::NAN, 0.],
            ..keep
        },
    ] {
        assert!(edit_gear_tooth(&base, &spec, invalid).is_err());
    }
    assert!(
        edit_gear_tooth(
            &base,
            &GearSpec {
                height: 7.,
                ..spec.clone()
            },
            keep
        )
        .is_err()
    );
    let moved = brep_core::transform::affine(
        &base,
        [
            [1., 0., 0., 1.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    assert!(edit_gear_tooth(&moved, &spec, keep).is_err());
    assert_eq!(saved, base);
}
