//! Redundant contracts for transport-level B-rep model operations: affine
//! batches, validation reports, snapshots and history envelopes.
//!
//! The existing suites already exercise these paths feature-by-feature. This
//! suite deliberately re-checks them through independent counts, exact
//! round-trips and tamper envelopes, including atomic failure behaviour.

use brep_core::analysis::mass_properties;
#[cfg(feature = "codec")]
use brep_core::transactions::{
    MAX_MODEL_HISTORY_BYTES, ModelSnapshot, ModelStore, history_from_json, history_to_json,
};
use brep_core::{Model, analytic, boolean, cuboid, extrude_polygon_with_holes, transform};

fn rotation_z(angle: f64, offset: [f64; 3]) -> [[f64; 4]; 4] {
    let (sin, cos) = angle.sin_cos();
    [
        [cos, -sin, 0., offset[0]],
        [sin, cos, 0., offset[1]],
        [0., 0., 1., offset[2]],
        [0., 0., 0., 1.],
    ]
}

fn translation(offset: [f64; 3]) -> [[f64; 4]; 4] {
    [
        [1., 0., 0., offset[0]],
        [0., 1., 0., offset[1]],
        [0., 0., 1., offset[2]],
        [0., 0., 0., 1.],
    ]
}

fn volume(model: &Model) -> f64 {
    mass_properties(model, 1e-7, 2_000_000)
        .unwrap()
        .signed_volume_mm3
}

#[test]
fn proper_rigid_placement_predicate_accepts_frames_and_rejects_improper_ones() {
    assert!(transform::is_proper_rigid_placement(translation([
        1., -2., 3.
    ])));
    assert!(transform::is_proper_rigid_placement(rotation_z(
        0.73,
        [4., 5., 6.]
    )));

    let mut improper = rotation_z(0.4, [0.; 3]);
    improper[0][0] = -improper[0][0];
    assert!(!transform::is_proper_rigid_placement(improper));

    for invalid in [
        [
            [2., 0., 0., 0.],
            [0., 2., 0., 0.],
            [0., 0., 2., 0.],
            [0., 0., 0., 1.],
        ],
        [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 1., 1.],
        ],
        [
            [1., 0., 0., f64::NAN],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
        [
            [1., 0.5, 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
        [[0.; 4]; 4],
    ] {
        assert!(
            !transform::is_proper_rigid_placement(invalid),
            "{invalid:?}"
        );
    }
}

#[test]
fn affine_batch_preserves_request_order_and_fails_atomically() {
    let source = analytic::cylinder(2., 3.).unwrap();
    let before = format!("{source:?}");
    let matrices = [
        translation([1., 0., 0.]),
        translation([0., 2., 0.]),
        translation([0., 0., 3.]),
    ];
    let batch = transform::affine_batch(&source, &matrices).unwrap();
    assert_eq!(batch.len(), matrices.len());
    for (index, model) in batch.iter().enumerate() {
        model.validate().unwrap();
        assert_eq!(
            format!("{source:?}"),
            before,
            "batch {index} mutated source"
        );
        let single = transform::affine(&source, matrices[index]).unwrap();
        assert_eq!(model, &single);
        let measured = mass_properties(model, 1e-7, 2_000_000).unwrap();
        assert!((measured.signed_volume_mm3 - volume(&source)).abs() < 1e-6);
    }
    assert!(transform::affine_batch(&source, &[]).unwrap().is_empty());

    let failed = transform::affine_batch(
        &source,
        &[
            translation([1., 0., 0.]),
            [[0.; 4]; 4],
            translation([3., 0., 0.]),
        ],
    );
    assert!(failed.is_err());
    assert_eq!(format!("{source:?}"), before);
}

#[test]
fn validation_reports_exact_entity_counts_and_honest_solid_status() {
    let cases = [
        cuboid([0., 0., 0.], [2., 3., 4.]).unwrap(),
        analytic::cylinder(2., 5.).unwrap(),
        analytic::tube(3., 1., 2.).unwrap(),
        analytic::sphere(2.).unwrap(),
        analytic::torus(4., 1.).unwrap(),
        extrude_polygon_with_holes(
            &[[0., 0.], [5., 0.], [5., 5.], [0., 5.]],
            &[vec![[1., 1.], [1., 2.], [2., 2.], [2., 1.]]],
            0.,
            3.,
        )
        .unwrap(),
        boolean(
            &cuboid([0.; 3], [4.; 3]).unwrap(),
            &cuboid([2., 2., 2.], [5., 5., 5.]).unwrap(),
            "union",
        )
        .unwrap(),
    ];
    for model in cases {
        let report = model.validate().unwrap();
        assert!(report.topology_valid);
        assert_eq!(report.vertex_count, model.vertices.len());
        assert_eq!(report.edge_count, model.edges.len());
        assert_eq!(report.loop_count, model.loops.len());
        assert_eq!(report.face_count, model.faces.len());
        assert_eq!(report.shell_count, model.shells.len());
        assert_eq!(report.body_count, model.bodies.len());
        assert_eq!(report.boundary_edge_count, 0);
        assert_ne!(report.solid_geometry_status, "certified");
        assert!(!report.geometry_agreement.is_empty());
    }

    let empty = Model::empty(1e-7).unwrap();
    let report = empty.validate().unwrap();
    assert_eq!(
        (
            report.vertex_count,
            report.edge_count,
            report.loop_count,
            report.face_count,
            report.shell_count,
            report.body_count,
            report.boundary_edge_count,
        ),
        (0, 0, 0, 0, 0, 0, 0)
    );
}

#[test]
fn continuous_validation_agrees_with_sampled_validation_on_clean_primitives() {
    for model in [
        cuboid([0., 0., 0.], [2., 3., 4.]).unwrap(),
        analytic::cylinder(1.5, 4.).unwrap(),
        analytic::sphere_exact(2.).unwrap(),
    ] {
        let sampled = model.validate().unwrap();
        let continuous = model.validate_continuous(100_000).unwrap();
        assert!(continuous.topology_valid);
        assert_eq!(sampled.vertex_count, continuous.vertex_count);
        assert_eq!(sampled.edge_count, continuous.edge_count);
        assert_eq!(sampled.face_count, continuous.face_count);
        assert_eq!(continuous.geometry_agreement, "continuous_with_tolerance");
        assert_eq!(continuous.solid_geometry_status, "not_certified");
        model.validate().unwrap();
    }

    let mut corrupted = cuboid([0.; 3], [2.; 3]).unwrap();
    corrupted.edges[0].curve.weights[0] = 0.;
    assert!(corrupted.validate_continuous(100_000).is_err());
}

#[test]
#[cfg(feature = "codec")]
fn snapshot_roundtrip_is_byte_identical_and_rejects_envelope_tampering() {
    for model in [
        cuboid([0.; 3], [2., 3., 4.]).unwrap(),
        analytic::torus(4., 1.).unwrap(),
        boolean(
            &cuboid([0.; 3], [4.; 3]).unwrap(),
            &cuboid([2., 2., 2.], [5., 5., 5.]).unwrap(),
            "difference",
        )
        .unwrap(),
    ] {
        let snapshot = ModelSnapshot::new(model.clone()).unwrap();
        let encoded = snapshot.to_json().unwrap();
        let restored = ModelSnapshot::from_json(&encoded).unwrap();
        assert_eq!(restored.model(), &model);
        assert_eq!(restored.to_json().unwrap(), encoded);

        let mut value = value_codec::from_str::<value_codec::Value>(&encoded).unwrap();
        value
            .as_object_mut()
            .unwrap()
            .insert("unexpected".into(), value_codec::json!(true));
        assert!(ModelSnapshot::from_json(&value_codec::to_string(&value).unwrap()).is_err());

        let mut wrong_version = value_codec::from_str::<value_codec::Value>(&encoded).unwrap();
        wrong_version["schemaVersion"] = value_codec::json!(2);
        assert!(
            ModelSnapshot::from_json(&value_codec::to_string(&wrong_version).unwrap()).is_err()
        );

        let mut missing_identity = value_codec::from_str::<value_codec::Value>(&encoded).unwrap();
        missing_identity["model"]
            .as_object_mut()
            .unwrap()
            .remove("topologyIds");
        assert!(
            ModelSnapshot::from_json(&value_codec::to_string(&missing_identity).unwrap()).is_err()
        );

        assert!(ModelSnapshot::from_json("not json").is_err());
        assert!(ModelSnapshot::from_json("null").is_err());
    }
}

#[test]
#[cfg(feature = "codec")]
fn history_roundtrip_restores_stacks_and_resets_revision() {
    let source = cuboid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let mut store = ModelStore::new(ModelSnapshot::new(source).unwrap());
    for step in 0..3 {
        let tx = store
            .checkout()
            .prepare(|model| {
                model.tolerance_mm = 1e-7 + step as f64 * 1e-10;
                Ok(())
            })
            .unwrap();
        store.commit(tx).unwrap();
    }
    assert!(store.undo().unwrap());
    let expected_current = store.snapshot().model().clone();
    let encoded = history_to_json(&store).unwrap();
    assert!(encoded.len() <= MAX_MODEL_HISTORY_BYTES);

    let mut restored = history_from_json(&encoded).unwrap();
    assert_eq!(restored.revision(), 0);
    assert_eq!(restored.history_lengths(), store.history_lengths());
    assert_eq!(restored.snapshot().model(), &expected_current);
    // A fresh store identity is required after transport: undo/redo must work
    // on the restored stacks, while old checkouts stay stale.
    assert!(restored.undo().unwrap());
    assert!(restored.redo().unwrap());
    assert_eq!(
        history_from_json(&history_to_json(&restored).unwrap())
            .unwrap()
            .history_lengths(),
        restored.history_lengths()
    );
}

#[test]
#[cfg(feature = "codec")]
fn history_decoder_rejects_bad_envelopes_and_over_budget_stacks() {
    let source = cuboid([0.; 3], [2.; 3]).unwrap();
    let mut store = ModelStore::new(ModelSnapshot::new(source).unwrap());
    for step in 0..2 {
        let tx = store
            .checkout()
            .prepare(|model| {
                model.tolerance_mm = 1e-7 + step as f64 * 1e-10;
                Ok(())
            })
            .unwrap();
        store.commit(tx).unwrap();
    }
    let encoded = history_to_json(&store).unwrap();
    let value = value_codec::from_str::<value_codec::Value>(&encoded).unwrap();

    let mut wrong_format = value.clone();
    wrong_format["format"] = value_codec::json!("brep-model-snapshot");
    assert!(history_from_json(&value_codec::to_string(&wrong_format).unwrap()).is_err());

    let mut wrong_version = value.clone();
    wrong_version["schemaVersion"] = value_codec::json!(2);
    assert!(history_from_json(&value_codec::to_string(&wrong_version).unwrap()).is_err());

    let mut missing_current = value.clone();
    missing_current.as_object_mut().unwrap().remove("current");
    assert!(history_from_json(&value_codec::to_string(&missing_current).unwrap()).is_err());

    let mut extra = value.clone();
    extra
        .as_object_mut()
        .unwrap()
        .insert("extra".into(), value_codec::json!(0));
    assert!(history_from_json(&value_codec::to_string(&extra).unwrap()).is_err());

    let mut bad_snapshot = value.clone();
    bad_snapshot["current"]
        .as_object_mut()
        .unwrap()
        .insert("format".into(), value_codec::json!("wrong"));
    assert!(history_from_json(&value_codec::to_string(&bad_snapshot).unwrap()).is_err());

    // More than 32 stored snapshots is rejected before decoding geometry.
    let snapshot = value_codec::from_str::<value_codec::Value>(
        &ModelSnapshot::new(cuboid([0.; 3], [1.; 3]).unwrap())
            .unwrap()
            .to_json()
            .unwrap(),
    )
    .unwrap();
    let mut over_budget = value.clone();
    over_budget["undo"] = value_codec::Value::Array(vec![snapshot; 33]);
    assert_eq!(
        history_from_json(&value_codec::to_string(&over_budget).unwrap())
            .err()
            .expect("over-budget history must be refused")
            .code,
        "BREP_HISTORY_RESOURCE_LIMIT"
    );

    assert!(history_from_json("").is_err());
    assert!(history_from_json("null").is_err());
    assert!(history_from_json(&"x".repeat(MAX_MODEL_HISTORY_BYTES + 1)).is_err());
}

#[test]
#[cfg(feature = "codec")]
fn canonical_empty_model_survives_snapshot_and_history_transport() {
    let empty = Model::empty(1e-7).unwrap();
    let snapshot = ModelSnapshot::new(empty.clone()).unwrap();
    let encoded = snapshot.to_json().unwrap();
    let restored = ModelSnapshot::from_json(&encoded).unwrap();
    assert_eq!(restored.model(), &empty);
    assert!(restored.model().is_empty());
    assert!(restored.model().validate().is_ok());

    let store = ModelStore::new(restored);
    let history = history_to_json(&store).unwrap();
    let restored_store = history_from_json(&history).unwrap();
    assert!(restored_store.snapshot().model().is_empty());
    assert_eq!(restored_store.revision(), 0);
    assert_eq!(restored_store.history_lengths(), (0, 0));
}

#[test]
fn model_clone_equality_and_transform_identity_contracts() {
    let source = analytic::cylinder(2., 4.).unwrap();
    let clone = source.clone();
    assert_eq!(source, clone);
    assert_eq!(source.1, clone.1);
    assert_eq!(format!("{source:?}"), format!("{clone:?}"));

    let translated = transform::affine(&source, translation([5., -2., 1.])).unwrap();
    assert_ne!(translated, source);
    assert_eq!(
        (translated.vertices.len(), translated.faces.len()),
        (source.vertices.len(), source.faces.len())
    );
    assert!((volume(&translated) - volume(&source)).abs() < 1e-6);
    assert_eq!(translated.1.faces.len(), translated.faces.len());
    assert_eq!(translated.1.edges.len(), translated.edges.len());
    assert_eq!(translated.1.vertices.len(), translated.vertices.len());
}
