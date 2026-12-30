//! Parts with finished edges written as STEP for another kernel.
//!
//! With `STEP_CORPUS_OUTPUT=<dir>` each file gets a `<case>.expect.json` beside it;
//! `scripts/verify-step-roundtrip-corpus.py` compares both in OpenCascade, and
//! `scripts/verify-bracket-g2-sections.py` cuts the transition of the bracket.
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::gear::{GearSpec, gear};
use brep_core::{Model, analysis::mass_properties, prism, region_replacement::sew_open_rim_g2};
use cad_step::{StepAssemblyOccurrence, StepSharedAssembly, export_step_shared_assembly};
use nurbs_core::curve::Curve;
use std::path::PathBuf;

struct Expected {
    volume: f64,
    area: f64,
    centroid: [f64; 3],
    solids: usize,
}

fn write(name: &str, step: &str, expected: &Expected) {
    let Some(folder) = std::env::var_os("STEP_CORPUS_OUTPUT").map(PathBuf::from) else {
        return;
    };
    let Expected {
        volume,
        area,
        centroid: [x, y, z],
        solids,
    } = expected;
    let json = format!(
        "{{\"volume\":{volume:.17e},\"area\":{area:.17e},\"centroid\":[{x:.17e},{y:.17e},{z:.17e}],\"solids\":{solids}}}\n"
    );
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{name}.step")), step).unwrap();
    std::fs::write(folder.join(format!("{name}.expect.json")), json).unwrap();
}

fn measure(model: &Model) -> Expected {
    let found = mass_properties(model, 1e-7, 2_000_000).unwrap();
    Expected {
        volume: found.signed_volume_mm3,
        area: found.surface_area_mm2,
        centroid: found.centroid,
        solids: model.bodies.len(),
    }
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

#[test]
fn bracket_transition_survives_step() {
    let arm = |[x, y]: [f64; 2], [w, d]: [f64; 2]| {
        let corners = [[x, y], [x + w, y], [x + w, y + d], [x, y + d]];
        let wire: Vec<Curve> = (0..4)
            .map(|i| line(corners[i], corners[(i + 1) % 4]))
            .collect();
        prism::extrude(&[wire], 0., 26.).unwrap()
    };
    let body = brep_core::boolean(
        &arm([0., -6.], [30., 6.]),
        &arm([0., -6.], [6., 26.]),
        "union",
    )
    .unwrap();
    let ends = |edge: usize| body.edges[edge].vertices.map(|v| body.vertices[v].point);
    let inner = (0..body.edges.len())
        .find(|&e| ends(e).iter().all(|p| (p[0] - 6.).hypot(p[1]) < 1e-9))
        .unwrap();
    // The verifier expects 1 mm at Z = 0 and 1.5 mm at Z = 26.
    let setbacks = if ends(inner)[0][2] < 1. {
        [1., 1.5]
    } else {
        [1.5, 1.]
    };
    let (bracket, _) = sew_open_rim_g2(&body, inner, setbacks).unwrap();
    let (step, _, _) = cad_step::export_step_v9(&bracket).unwrap();
    let (restored, _, _) = cad_step::import_step_v9(&step).unwrap();
    restored.validate().unwrap();
    assert_eq!(restored.faces.len(), bracket.faces.len());
    write("bracket-g2", &step, &measure(&bracket));
}

/// The planetary spinner with a wider bore in its sun gear, beveled at one end and rounded at the other.
#[test]
fn bored_and_finished_spinner_is_one_step_assembly() {
    let spec = GearSpec {
        module: 1.5,
        teeth: 32,
        height: 10.,
        helix_angle_deg: -35.,
        herringbone: true,
        clearance: 0.1,
        backlash: 0.05,
        bore: 42.,
        ..GearSpec::default()
    };
    let sun = gear(&spec).unwrap();
    let mut sun =
        brep_core::boolean(&sun, &brep_core::cylinder(22., 10.).unwrap(), "difference").unwrap();
    for (z, finish) in [
        (10., Finish::Bevel { distance_mm: 0.2 }),
        (0., Finish::Round { radius_mm: 0.2 }),
    ] {
        let rim = (0..sun.edges.len())
            .find(|&e| {
                sun.edges[e].vertices.iter().all(|&v| {
                    let p = sun.vertices[v].point;
                    (p[0].hypot(p[1]) - 22.).abs() < 1e-6 && (p[2] - z).abs() < 1e-6
                })
            })
            .unwrap();
        sun = finish_edges(&sun, &[rim], finish).unwrap().model;
    }
    let ring = gear(&GearSpec {
        teeth: 40,
        helix_angle_deg: 35.,
        bore: 0.,
        internal: true,
        rim_width: 0.4,
        ..spec.clone()
    })
    .unwrap();
    let planet = gear(&GearSpec {
        teeth: 4,
        helix_angle_deg: 35.,
        bore: 0.,
        ..spec
    })
    .unwrap();
    let parts = [sun, ring, planet];
    let [a, b, c] = parts.each_ref().map(measure);
    let turned = |degrees: f64, x: f64, y: f64| {
        let (s, c) = degrees.to_radians().sin_cos();
        [
            [c, -s, 0., x],
            [s, c, 0., y],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ]
    };
    let mut uses = vec![(0, turned(0., 0., 0.)), (1, turned(0., 0., 0.))];
    for i in 0..18 {
        let orbit = 20. * f64::from(i);
        let (s, c) = orbit.to_radians().sin_cos();
        uses.push((2, turned(9. * orbit + 135., 27. * c, 27. * s)));
    }
    let uses = uses
        .into_iter()
        .map(|(definition, transform)| StepAssemblyOccurrence {
            definition,
            transform,
        });
    let assembly = StepSharedAssembly::from_placed_solids(parts.to_vec(), uses.collect()).unwrap();
    let step = export_step_shared_assembly(&assembly).unwrap();
    assert_eq!(step.matches("=MANIFOLD_SOLID_BREP(").count(), 3);
    let volume = a.volume + b.volume + 18. * c.volume;
    // The planets stand evenly around the axis, so only the height of the centroid needs their share.
    let middle =
        (a.volume * a.centroid[2] + b.volume * b.centroid[2] + 18. * c.volume * c.centroid[2])
            / volume;
    let whole = Expected {
        volume,
        area: a.area + b.area + 18. * c.area,
        centroid: [0., 0., middle],
        solids: 20,
    };
    write("spinner-bored-and-finished", &step, &whole);
}
