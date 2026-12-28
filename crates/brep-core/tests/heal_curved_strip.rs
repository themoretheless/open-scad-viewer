//! Fillets and chamfers between curved faces are taken out: the faces beside
//! them are continued to their section, and the body is the one without them.
use brep_core::aag::Aag;
use brep_core::aag_fillets::find_fillet_chains;
use brep_core::direct_edit::{
    DeleteFaceOptions, DeleteFaceStrategy, FeatureRef, delete_face, suppress_feature,
};
use brep_core::{Model, analysis::mass_properties};
use nurbs_core::curve::Curve;
use nurbs_core::foundation::guards::Budget;
use std::f64::consts::PI;

fn budget() -> Budget {
    Budget::new(20_000_000, 8, 120_000).unwrap()
}

fn line(a: [f64; 2], b: [f64; 2]) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    }
}

/// An arc below half a turn, given by its ends and the crossing of tangents.
fn arc(a: [f64; 2], corner: [f64; 2], b: [f64; 2]) -> Curve {
    let to = |p: [f64; 2]| (p[0] - corner[0]).hypot(p[1] - corner[1]);
    let chord = (a[0] - b[0]).hypot(a[1] - b[1]);
    Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![a.to_vec(), corner.to_vec(), b.to_vec()],
        weights: vec![1., chord / 2. / to(a), 1.],
        periodic: false,
    }
}

fn volume(model: &Model) -> f64 {
    model.validate().unwrap();
    mass_properties(model, 1e-9, 5_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn near(model: &Model, expected: f64) {
    let volume = volume(model);
    assert!(
        (volume - expected).abs() < 1e-7 * expected,
        "{volume} instead of {expected}"
    );
}

fn unfillet(model: &Model) -> Model {
    let aag = Aag::build(model, &budget()).unwrap();
    let chains = find_fillet_chains(model, &aag, &budget()).unwrap();
    let mut out = model.clone();
    assert_eq!(chains.len(), 1, "{chains:?}");
    for chain in chains {
        out = suppress_feature(&out, &FeatureRef::FilletChain(chain), &budget())
            .unwrap()
            .model;
    }
    out
}

fn delete(model: &Model, inside: impl Fn([f64; 3]) -> bool) -> (Model, usize) {
    let all = |f: &brep_core::Face| {
        let ring = &model.loops[f.outer].coedges;
        ring.iter()
            .flat_map(|c| model.edges[c.edge].vertices)
            .all(|v| inside(model.vertices[v].point))
    };
    let face = model.faces.iter().position(all).unwrap();
    for strategy in [DeleteFaceStrategy::Extend, DeleteFaceStrategy::Auto] {
        let options = DeleteFaceOptions::with_strategy(strategy);
        let report = delete_face(model, face, options, &budget()).unwrap();
        if strategy == DeleteFaceStrategy::Auto {
            return (report.model, report.deleted_with.len());
        }
    }
    unreachable!()
}

#[test]
fn rounded_and_chamfered_ends_of_a_shaft() {
    let ([r, h], round) = ([5., 10.], 1.);
    let outline = |end: Vec<Curve>, a: [f64; 2], b: [f64; 2]| {
        let mut all = vec![line([0., 0.], [r, 0.]), line([r, 0.], a)];
        all.extend(end);
        all.extend([line(b, [0., h]), line([0., h], [0., 0.])]);
        brep_core::revolve_region(&[all], 1e-6).unwrap()
    };
    let (a, b) = ([r, h - round], [r - round, h]);
    let model = outline(vec![arc(a, [r, h], b)], a, b);
    near(&unfillet(&model), 25. * PI * 10.);

    let model = outline(vec![line(a, b)], a, b);
    let (sharp, with) = delete(&model, |p| p[2] > 8.9 && p[0].hypot(p[1]) > 3.9);
    near(&sharp, 25. * PI * 10.);
    assert!(with <= 3);
}

#[test]
fn fillet_between_a_cone_and_a_collar() {
    // A cone from radius 6 at z = 0 to radius 3 at z = 9 stands on a collar.
    let slope = [-1f64 / 10f64.sqrt(), 3. / 10f64.sqrt()];
    let (corner, cut) = ([6., 2.], 0.8);
    let (a, b) = (
        [corner[0] + cut, corner[1]],
        [corner[0] + slope[0] * cut, corner[1] + slope[1] * cut],
    );
    let profile = vec![
        line([0., 0.], [9., 0.]),
        line([9., 0.], [9., 2.]),
        line([9., 2.], a),
        arc(a, corner, b),
        line(b, [3., 11.]),
        line([3., 11.], [0., 11.]),
        line([0., 11.], [0., 0.]),
    ];
    let model = brep_core::revolve_region(&[profile], 1e-6).unwrap();
    near(
        &unfillet(&model),
        PI * (81. * 2. + 9. * (36. + 18. + 9.) / 3.),
    );
}

#[test]
fn fillet_between_a_flat_and_a_round_wall() {
    // A half disc of radius 5 with one corner cut across.
    let on = |angle: f64| [5. * angle.cos(), 5. * angle.sin()];
    let cross = |a: f64, b: f64| {
        let middle = on((a + b) / 2.);
        middle.map(|x| x / ((b - a) / 2.).cos())
    };
    let start = 0.2;
    let profile = vec![
        line([-5., 0.], [4., 0.]),
        line([4., 0.], on(start)),
        arc(on(start), cross(start, 1.7), on(1.7)),
        arc(on(1.7), cross(1.7, PI), [-5., 0.]),
    ];
    let model = brep_core::prism::extrude(&[profile], 0., 3.).unwrap();
    let (sharp, with) = delete(&model, |p| p[0] > 3.9 && p[1] < 1.1);
    near(&sharp, 25. * PI / 2. * 3.);
    assert_eq!(with, 0);
}
