use super::*;
use crate::mesh::{FACE_ID_COMPUTATIONS, JobOp};
use polygon_core::solid::boolean::Operation::{Difference, Intersection, Union};

fn call(v: Value) -> Value {
    crate::mesh::dispatch(v).unwrap()
}
fn id(v: Value) -> u32 {
    v.as_u64().unwrap() as u32
}
fn translated(source: u32, x: f64) -> u32 {
    let t = id(call(
        json!({"action":"transform","id":source,"operation":"translate","offset":[x,0.,0.]}),
    ));
    delete(&[source]);
    t
}
fn sphere(r: f64, x: f64) -> u32 {
    translated(
        id(call(json!({"action":"sphere","radius":r,"segments":24}))),
        x,
    )
}
fn cube(size: f64, x: f64) -> u32 {
    translated(
        id(call(
            json!({"action":"cube","size":[size,size,size],"center":true}),
        )),
        x,
    )
}
fn delete(ids: &[u32]) {
    call(json!({"action":"delete","ids":ids}));
}
fn mesh_of(id: u32) -> (Vec<f64>, Vec<u32>, Vec<u32>) {
    let b = crate::mesh::export_buffers(id).unwrap();
    (b.positions, b.indices, b.face_ids)
}
fn run(job: u32, budget: u32) -> (Value, u64) {
    let mut calls = 0;
    loop {
        calls += 1;
        let v = step(job, budget).unwrap();
        if v["state"] == "complete" {
            return (v["result"].clone(), calls);
        }
        assert_eq!(v["state"], "pending");
        assert!(v["done"].as_u64().unwrap() <= v["total"].as_u64().unwrap());
    }
}
fn operands() -> Vec<u32> {
    // Overlapping and separated operands exercise bound groups and batches.
    vec![
        cube(4., 0.),
        sphere(1.5, 1.5),
        sphere(1., -1.8),
        cube(1., 9.),
        sphere(0.8, 9.4),
    ]
}

#[test]
fn one_pair_of_dense_solids_takes_several_steps() {
    let ids = [0., 7.].map(|x| {
        translated(
            id(call(json!({"action":"sphere","radius":10.,"segments":64}))),
            x,
        )
    });
    let expected = id(call(
        json!({"action":"combine","ids":ids,"dimension":3,"operation":"union"}),
    ));
    let (result, steps) = run(start_boolean(&ids, JobOp::Boolean(Union)).unwrap(), 1);
    assert!(steps > 5, "{steps} steps");
    let got = id(result);
    assert_eq!(mesh_of(got), mesh_of(expected));
    delete(&[ids[0], ids[1], got, expected]);
}

#[test]
fn a_dense_hull_takes_several_steps() {
    let ids = [0., 27.].map(|x| {
        translated(
            id(call(json!({"action":"sphere","radius":10.,"segments":64}))),
            x,
        )
    });
    let expected = id(call(json!({"action":"hull","ids":ids,"dimension":3})));
    let (result, steps) = run(start_boolean(&ids, JobOp::Hull).unwrap(), 1);
    assert!(steps > 3, "{steps} steps");
    let got = id(result);
    assert_eq!(mesh_of(got), mesh_of(expected));
    delete(&[ids[0], ids[1], got, expected]);
}

#[test]
fn dense_sweeps_are_jobs_and_light_ones_are_made_at_once() {
    let profile = |radius: f64, x: f64, segments: usize| {
        let circle = id(call(
            json!({"action":"circle","radius":radius,"segments":segments}),
        ));
        let moved = id(call(
            json!({"action":"transform","id":circle,"operation":"translate","offset":[x,0.,0.]}),
        ));
        delete(&[circle]);
        moved
    };
    let twist = json!({"action":"extrude","height":50.,"slices":200,"twist":360.,"scale":[1.,0.5],"center":true});
    let turn = json!({"action":"revolve","angle":300.,"segments":200});
    for request in [twist, turn] {
        let with = |section: u32, job: bool| {
            let mut request = request.clone();
            request["id"] = json!(section);
            request["job"] = json!(job);
            call(request)
        };
        let dense = profile(5., 20., 96);
        let expected = id(with(dense, false));
        let started = with(dense, true);
        // The job keeps the profile it was started with.
        delete(&[dense]);
        let (result, steps) = run(started["job"].as_u64().unwrap() as u32, 1);
        assert!(steps > 3, "{steps} steps");
        let got = id(result);
        assert_eq!(mesh_of(got), mesh_of(expected));
        let light = profile(5., 20., 24);
        let at_once = id(with(light, true));
        let same = id(with(light, false));
        assert_eq!(mesh_of(at_once), mesh_of(same));
        delete(&[expected, got, light, at_once, same]);
    }
    let dense = profile(5., -2., 96);
    let refused = json!({"action":"revolve","id":dense,"angle":360.,"segments":300,"job":true});
    let job = call(refused)["job"].as_u64().unwrap() as u32;
    assert!(step(job, 1).is_err());
    delete(&[dense]);
    assert_eq!(live_jobs(), 0);
}

#[test]
fn minkowski_steps_match_the_one_shot_sum_and_can_stop() {
    // An L-shaped bar is not convex, so the decomposition takes steps of its own.
    let ids = vec![cube(4., 0.), cube(4., 1.5)];
    let bar = id(call(
        json!({"action":"combine","ids":ids,"dimension":3,"operation":"union"}),
    ));
    let bite = cube(3., 2.);
    let body = id(call(
        json!({"action":"combine","ids":[bar, bite],"dimension":3,"operation":"difference"}),
    ));
    let ball = sphere(0.5, 0.);
    let expected = id(call(json!({"action":"minkowski","id":body,"other":ball})));
    let job = start_boolean(&[body, ball], JobOp::Minkowski).unwrap();
    let (result, _) = run(job, 1);
    let got = id(result);
    assert_eq!(mesh_of(got), mesh_of(expected));
    let stopped = start_boolean(&[body, ball], JobOp::Minkowski).unwrap();
    assert_eq!(step(stopped, 1).unwrap()["state"], "pending");
    cancel(stopped);
    delete(&[ids[0], ids[1], bar, bite, body, ball, expected, got]);
    assert_eq!(live_jobs(), 0);
}

#[test]
fn profiles_combine_in_steps_like_in_one_call() {
    let square = id(call(
        json!({"action":"square","size":[70.,70.],"center":false}),
    ));
    let mut ids = vec![square];
    for i in 0..400 {
        let circle = id(call(json!({"action":"circle","radius":2.,"segments":48})));
        let offset = [f64::from(i % 20) * 3.5, f64::from(i / 20) * 3.5, 0.];
        ids.push(id(call(
            json!({"action":"transform","id":circle,"operation":"translate","offset":offset}),
        )));
        delete(&[circle]);
    }
    let rings = |id: u32| crate::encode(call(json!({"action":"polygons","id":id})));
    for (op, name) in [
        (JobOp::Boolean(Union), "union"),
        (JobOp::Boolean(Difference), "difference"),
        (JobOp::Boolean(Intersection), "intersection"),
    ] {
        let parts = if name == "intersection" {
            &ids[..2]
        } else {
            &ids
        };
        let expected = id(call(
            json!({"action":"combine","ids":parts,"dimension":2,"operation":name}),
        ));
        let (result, steps) = run(start_boolean(parts, op).unwrap(), 1);
        assert!(
            steps > if parts.len() > 2 { 10 } else { 1 },
            "{name}: {steps} steps"
        );
        let got = id(result);
        assert_eq!(rings(got).unwrap(), rings(expected).unwrap(), "{name}");
        delete(&[got, expected]);
    }
    let expected = id(call(json!({"action":"minkowski_profiles","ids":[ids[1], ids[2]]})));
    let (result, steps) = run(start_boolean(&ids[1..3], JobOp::Minkowski).unwrap(), 1);
    assert_eq!(rings(id(result.clone())).unwrap(), rings(expected).unwrap());
    assert!(steps <= 3, "{steps} steps for two convex outlines");
    delete(&[id(result), expected]);
    let body = cube(1., 0.);
    assert!(start_boolean(&[square, body], JobOp::Boolean(Union)).is_err());
    assert!(start_boolean(&[body, square], JobOp::Boolean(Union)).is_err());
    assert!(start_boolean(&ids, JobOp::Hull).is_err());
    delete(&[body]);
    delete(&ids);
    assert_eq!(live_jobs(), 0);
}

#[test]
fn a_profile_with_holes_turns_into_one_solid() {
    // A ring inside a ring: subtracting the turned holes used to exhaust the Boolean.
    let circle = |radius: f64| {
        id(call(
            json!({"action":"circle","radius":radius,"segments":96}),
        ))
    };
    let ids = [10., 8., 6., 4.].map(circle);
    let ring = |a: u32, b: u32| {
        id(call(
            json!({"action":"combine","ids":[a, b],"dimension":2,"operation":"difference"}),
        ))
    };
    let (outer, inner) = (ring(ids[0], ids[1]), ring(ids[2], ids[3]));
    let both = id(call(
        json!({"action":"combine","ids":[outer, inner],"dimension":2,"operation":"union"}),
    ));
    let moved = id(call(
        json!({"action":"transform","id":both,"operation":"translate","offset":[20.,0.,0.]}),
    ));
    let turned = id(call(
        json!({"action":"revolve","id":moved,"angle":360.,"segments":96}),
    ));
    let report = call(json!({"action":"inspect","id":turned}));
    let exact = std::f64::consts::PI * (100. - 64. + 36. - 16.) * std::f64::consts::TAU * 20.;
    let volume = report["volume"].as_f64().unwrap();
    assert!((volume / exact - 1.).abs() < 2e-3, "{volume} of {exact}");
    delete(&ids);
    delete(&[outer, inner, both, moved, turned]);
}

#[test]
fn boolean_steps_match_one_shot_combine_for_every_operation_and_budget() {
    for (op, name) in [
        (JobOp::Boolean(Union), "union"),
        (JobOp::Boolean(Difference), "difference"),
        (JobOp::Boolean(Intersection), "intersection"),
    ] {
        let ids = operands();
        let expected = id(call(
            json!({"action":"combine","ids":ids,"dimension":3,"operation":name}),
        ));
        let expected_mesh = mesh_of(expected);
        for budget in [1, 2, 1000] {
            let job = start_boolean(&ids, op).unwrap();
            let (result, _) = run(job, budget);
            let got = id(result);
            assert_eq!(mesh_of(got), expected_mesh, "{name} budget {budget}");
            delete(&[got]);
        }
        delete(&[expected]);
        delete(&ids);
    }
    assert_eq!(live_jobs(), 0);
}

#[test]
fn boolean_step_reports_bounded_progress_and_cancel_frees_state() {
    let ids = operands();
    let job = start_boolean(&ids, JobOp::Boolean(Union)).unwrap();
    let first = step(job, 1).unwrap();
    assert_eq!(first["state"], "pending");
    assert_eq!(first["kind"], "mesh-boolean");
    assert_eq!(first["steps"].as_u64(), Some(1));
    assert!(first["total"].as_u64().unwrap() >= 2);
    assert_eq!(live_jobs(), 1);
    cancel(job);
    assert_eq!(live_jobs(), 0);
    assert!(step(job, 1).is_err(), "cancelled handles refuse");
    cancel(job); // idempotent
    // Handles are never recycled, and a later job still runs to the same result.
    let next = start_boolean(&ids, JobOp::Boolean(Union)).unwrap();
    assert!(next > job);
    let (result, _) = run(next, 1);
    delete(&[id(result)]);
    delete(&ids);
}

#[test]
fn cancellation_at_every_step_leaves_no_jobs() {
    let ids = operands();
    let job = start_boolean(&ids, JobOp::Boolean(Difference)).unwrap();
    let (result, total_calls) = run(job, 1);
    delete(&[id(result)]);
    assert!(total_calls >= 2);
    for cut in 0..total_calls - 1 {
        let job = start_boolean(&ids, JobOp::Boolean(Difference)).unwrap();
        for _ in 0..cut {
            assert_eq!(step(job, 1).unwrap()["state"], "pending");
        }
        cancel(job);
        assert_eq!(live_jobs(), 0);
    }
    delete(&ids);
}

#[test]
fn render_job_matches_one_shot_render_and_owns_its_source() {
    let s = id(call(json!({"action":"sphere","radius":3,"segments":160})));
    let expected = crate::mesh::render_buffers(s, 0.6).unwrap();
    let results = crate::mesh_analysis::live_result_count();
    let job = start_render(s, 0.6).unwrap();
    let first = step(job, 1).unwrap();
    assert_eq!(first["kind"], "render-prepare");
    assert_eq!(first["state"], "pending");
    // Deleting the source mid-job cannot invalidate the owned snapshot.
    delete(&[s]);
    let (result, calls) = run(job, 1);
    assert!(calls >= 2, "render preparation yields between batches");
    let got = crate::mesh_analysis::take_render(result.as_u64().unwrap() as usize).unwrap();
    assert_eq!(got.vertices, expected.vertices);
    assert_eq!(got.indices, expected.indices);
    assert_eq!(got.merge_from, expected.merge_from);
    assert_eq!(got.merge_to, expected.merge_to);
    assert_eq!(got.face_ids, expected.face_ids);
    assert_eq!(crate::mesh_analysis::live_result_count(), results);
    assert_eq!(live_jobs(), 0);
}

#[test]
fn face_ids_are_computed_once_per_solid_across_export_and_render() {
    let s = id(call(json!({"action":"sphere","radius":2,"segments":32})));
    let before = FACE_ID_COMPUTATIONS.with(|c| c.get());
    let exported = crate::mesh::export_buffers(s).unwrap();
    let rendered = crate::mesh::render_buffers(s, 0.6).unwrap();
    let job = start_render(s, 0.6).unwrap();
    let (result, _) = run(job, 1000);
    let cooperative = crate::mesh_analysis::take_render(result.as_u64().unwrap() as usize).unwrap();
    assert_eq!(FACE_ID_COMPUTATIONS.with(|c| c.get()) - before, 1);
    assert_eq!(exported.face_ids, rendered.face_ids);
    assert_eq!(rendered.face_ids, cooperative.face_ids);
    // A different solid computes its own ids (no stale reuse).
    let other = id(call(json!({"action":"cube","size":[1,1,1],"center":false})));
    let other_ids = crate::mesh::export_buffers(other).unwrap().face_ids;
    assert_eq!(FACE_ID_COMPUTATIONS.with(|c| c.get()) - before, 2);
    assert_eq!(other_ids.len(), 12);
    assert_eq!(*other_ids.iter().max().unwrap(), 5);
    delete(&[s, other]);
}

#[test]
fn invalid_starts_refuse_without_admitting_jobs() {
    assert!(start_boolean(&[], JobOp::Boolean(Union)).is_err());
    assert!(start_boolean(&[u32::MAX], JobOp::Boolean(Union)).is_err());
    assert!(start_render(u32::MAX, 0.6).is_err());
    assert!(start_render(1, f64::NAN).is_err());
    assert!(step(u32::MAX, 1).is_err());
    assert_eq!(live_jobs(), 0);
}
