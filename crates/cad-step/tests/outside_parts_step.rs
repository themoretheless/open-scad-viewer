//! Parts of other CAD systems, one per STEP protocol, go into the kernel, get a wall moved
//! and go back out; and what another kernel has cut away since is read again.
//!
//! With `STEP_CORPUS_OUTPUT=<dir>` the untouched original, the original as the kernel writes
//! it and the changed part are kept with their measures, which
//! `scripts/verify-step-roundtrip-corpus.py` compares in OpenCascade.
//! `scripts/cut-step-outside.py` then cuts a box out of every changed part there, and
//! `STEP_RETURNED_INPUT=<dir>` reads the results.
use brep_core::direct_edit::{FaceShift, shift_faces};
use brep_core::{Model, analysis::mass_properties, boolean, cuboid};
use cad_step::{export_step_v9, import_step_geometry};
use nurbs_core::analysis::analytic_recognition::{
    AnalyticPrimitive, recognize_analytic_surface as recognize,
};
use nurbs_core::foundation::guards::Budget;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};

/// NIST, 2015: a ring with a groove.
const AP203: &str = include_str!("fixtures/nist-ftc-11-ap203.stp");
/// OpenCascade: a bent tube.
const AP214: &str = include_str!("../../../tests/fixtures/step-occt/M4-elbow.step");
/// NIST, 2021: a machined plate of 117 faces.
const AP242: &str = include_str!("fixtures/nist-ctc-01-ap242-e1.stp");

struct Case {
    name: &'static str,
    protocol: &'static str,
    text: &'static str,
    /// A point on the axis of a bore, its radius before and after.
    bore: ([f64; 3], f64, f64),
    /// Volume that the smaller or larger bore adds, by hand.
    added: f64,
    /// Another kernel cuts this box away.
    cut: [[f64; 3]; 2],
}

/// Half a ring of a round section above its middle, cut off inside of the groove at 0.425.
fn rim(radius: f64) -> f64 {
    let (middle, floor) = (17.5, 0.425f64);
    let r = radius;
    let inner = middle * PI * r * r / 4. - r.powi(3) / 3.;
    let half = (r * r - floor * floor).sqrt();
    let area = r * r / 2. * (floor / r).acos() - floor * half / 2.;
    let moment = (r * r * (r - floor) - (r.powi(3) - floor.powi(3)) / 3.) / 2.;
    2. * PI * (inner + middle * area + moment)
}

fn cases() -> [Case; 3] {
    [
        Case {
            name: "outside-ring-ap203",
            protocol: "AP203",
            text: AP203,
            bore: ([0., 0., -0.75], 16., 15.5),
            added: PI * (16f64.powi(2) - 15.5f64.powi(2)) * 1.5 + rim(2.) - rim(1.5),
            cut: [[20., -3., -5.], [40., 3., 5.]],
        },
        Case {
            name: "outside-tube-ap214",
            protocol: "AP214",
            text: AP214,
            bore: ([-15., 15., 0.], 4., 3.5),
            added: PI * (16. - 3.5f64.powi(2)) * (70. + 7.5 * PI),
            cut: [[-35., 0., -10.], [-28., 30., 10.]],
        },
        Case {
            name: "outside-plate-ap242",
            protocol: "AP242",
            text: AP242,
            bore: ([160., 45., -25.], 12.5, 13.),
            added: -PI * (169. - 156.25) * 50.,
            cut: [[90., -20., -200.], [110., 20., 200.]],
        },
    ]
}

/// A round wall around the axis through a point.
fn wall(model: &Model, at: [f64; 3], radius: f64) -> Option<usize> {
    (0..model.faces.len()).find(|&f| {
        let found = recognize(&model.faces[f].surface, 4. * model.tolerance_mm);
        let Ok(Some(found)) = found else { return false };
        let AnalyticPrimitive::Cylinder {
            point,
            axis,
            radius: own,
        } = found.primitive
        else {
            return false;
        };
        let away: [f64; 3] = std::array::from_fn(|k| at[k] - point[k]);
        let along: f64 = (0..3).map(|k| away[k] * axis[k]).sum();
        let off: f64 = (0..3).map(|k| (away[k] - along * axis[k]).powi(2)).sum();
        (own - radius).abs() < 1e-3 && off.sqrt() < 1e-2
    })
}

fn volume(model: &Model) -> f64 {
    let all = mass_properties(model, 1e-7, 2_000_000).unwrap();
    all.signed_volume_mm3
}

fn keep(folder: &Path, name: &str, step: &str, model: &Model) {
    let all = mass_properties(model, 1e-7, 2_000_000).unwrap();
    let [x, y, z] = all.centroid;
    let json = format!(
        "{{\"volume\":{:.17e},\"area\":{:.17e},\"centroid\":[{x:.17e},{y:.17e},{z:.17e}],\"solids\":{}}}\n",
        all.signed_volume_mm3,
        all.surface_area_mm2,
        model.bodies.len()
    );
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join(format!("{name}.step")), step).unwrap();
    std::fs::write(folder.join(format!("{name}.expect.json")), json).unwrap();
}

#[test]
fn a_wall_of_a_part_from_another_cad_moves_and_the_part_goes_back() {
    let folder = std::env::var_os("STEP_CORPUS_OUTPUT").map(PathBuf::from);
    for case in cases() {
        let Case { name, bore, .. } = case;
        let (at, from, to) = bore;
        let original = import_step_geometry(case.text).unwrap();
        assert_eq!(original.protocol, case.protocol, "{name}");
        let source = original.model;
        let before = volume(&source);
        let face = wall(&source, at, from).unwrap();
        let budget = Budget::new(20_000_000, 8, u64::MAX).unwrap();
        // The normal of a bore looks at its axis.
        let done = shift_faces(&source, &[face], FaceShift::Normal(from - to), &budget).unwrap();
        let changed = done.model;
        assert_eq!(changed.faces.len(), source.faces.len(), "{name}");
        assert!(wall(&changed, at, to).is_some() && wall(&changed, at, from).is_none());
        let after = volume(&changed);
        let error = (after - before - case.added).abs();
        assert!(
            error < 1e-6 * before,
            "{name}: {} instead of {}",
            after - before,
            case.added
        );
        for (kind, model) in [("original", &source), ("changed", &changed)] {
            let step = export_step_v9(model).unwrap().0;
            let back = import_step_geometry(&step).unwrap().model;
            assert_eq!(back.faces.len(), model.faces.len(), "{name} {kind}");
            let (got, want) = (volume(&back), volume(model));
            assert!(
                (got - want).abs() < 1e-8 * want,
                "{name} {kind}: {got} instead of {want}"
            );
            let round = [from, to][usize::from(kind == "changed")];
            assert!(wall(&back, at, round).is_some(), "{name} {kind}");
            if let Some(folder) = &folder {
                keep(folder, &format!("{name}-{kind}"), &step, model);
            }
        }
        if let Some(folder) = &folder {
            keep(folder, &format!("{name}-source"), case.text, &source);
            std::fs::write(
                folder.join(format!("{name}-changed.cut.json")),
                format!("{:?}\n", case.cut),
            )
            .unwrap();
        }
    }
}

/// Files that another kernel wrote after it changed the parts above.
#[test]
fn what_another_kernel_has_cut_is_read_again() {
    let Some(folder) = std::env::var_os("STEP_RETURNED_INPUT").map(PathBuf::from) else {
        return;
    };
    for case in cases() {
        for protocol in ["AP203", "AP214", "AP242"] {
            let name = format!("{}-returned-{protocol}", case.name);
            let read = |end: &str| std::fs::read_to_string(folder.join(format!("{name}.{end}")));
            let measured = read("measured.txt").unwrap();
            let measured: Vec<f64> = (measured.split_whitespace())
                .map(|x| x.parse().unwrap())
                .collect();
            let got = import_step_geometry(&read("step").unwrap())
                .unwrap_or_else(|e| panic!("{name}: {}", e.message));
            assert_eq!(got.protocol, protocol, "{name}");
            assert_eq!(got.model.bodies.len(), 1, "{name}");
            assert_eq!(got.model.faces.len(), measured[1] as usize, "{name}");
            let own = volume(&got.model);
            assert!(
                (own - measured[0]).abs() < 1e-6 * own,
                "{name}: {own} instead of {}",
                measured[0]
            );
            // The bore of the first change is still there.
            let (at, _, to) = case.bore;
            assert!(wall(&got.model, at, to).is_some(), "{name}");
        }
    }
}

/// Another kernel keeps its curves on the faces and its vertices only within its own tolerance.
#[test]
fn vertices_beside_their_curves_do_not_close_the_file() {
    let [ring, tube, _] = cases();
    for (case, miss) in [
        (&ring, 1e-6),
        (&ring, 2e-4),
        (&tube, 1e-6),
        (&tube, 2e-5),
        (&tube, 2e-4),
    ] {
        let part = import_step_geometry(case.text).unwrap().model;
        let [low, high] = case.cut;
        let block = cuboid(low, high).unwrap();
        let cut = boolean(&part, &block, "difference").unwrap();
        let text = export_step_v9(&cut).unwrap().0;
        let moved = moved_vertices(&text, miss);
        let got = import_step_geometry(&moved)
            .unwrap_or_else(|e| panic!("{} {miss}: {}", case.name, e.message));
        assert_eq!(got.model.faces.len(), cut.faces.len());
        let (own, want) = (volume(&got.model), volume(&cut));
        assert!(
            (own - want).abs() < 1e-5 * want,
            "{} {miss}: {own} instead of {want}",
            case.name
        );
    }
}

/// The text without the names of our kernel, every vertex moved by a fixed distance.
fn moved_vertices(text: &str, miss: f64) -> String {
    let mut text: Vec<String> = text.lines().map(str::to_owned).collect();
    let points: Vec<String> = (text.iter())
        .filter_map(|line| line.split_once("=VERTEX_POINT(")?.1.rsplit_once(",#"))
        .map(|(_, id)| format!("#{}=", id.trim_end_matches(");")))
        .collect();
    for (n, id) in points.iter().enumerate() {
        let line = text.iter_mut().find(|line| line.starts_with(id)).unwrap();
        let (head, rest) = line.split_once(",(").unwrap();
        let mut at: Vec<f64> = (rest.trim_end_matches("));").split(','))
            .map(|x| x.parse().unwrap())
            .collect();
        at[n % 3] += if n % 2 == 0 { miss } else { -miss };
        *line = format!("{head},({:?},{:?},{:?}));", at[0], at[1], at[2]);
    }
    let measure = "LENGTH_MEASURE(";
    let line = (text.iter_mut())
        .find(|line| line.contains("=UNCERTAINTY_MEASURE_WITH_UNIT("))
        .unwrap();
    let (head, rest) = line.split_once(measure).unwrap();
    *line = format!("{head}{measure}1.E-7{}", &rest[rest.find(')').unwrap()..]);
    text.join("\n")
        .replace("OSCAD_", "OTHER_")
        .replace("osv-", "other-")
}
