//! All physical comparisons are in millimetres. PCurves keep UV coordinates.
use brep_core::{
    Model, cuboid,
    retained_uv_boolean::build_uv_region_sheet,
    same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
};
use cad_step::{
    StepAssemblyOccurrence, StepLengthUnit as S, StepSharedAssembly, export_iges_v2_in_units,
    export_step_shared_assembly_in_units, export_step_v9_in_units,
    iges_interchange_v2::IgesLengthUnit as I, import_iges_v2, import_step_shared_assembly,
    import_step_v9,
};

const UNITS: [S; 4] = [S::Millimetre, S::Centimetre, S::Metre, S::Inch];

fn solid() -> Model {
    cuboid([-25.4, 10., 20.], [25.4, 12., 24.]).unwrap()
}
fn sheet() -> Model {
    let s = nurbs_core::patches::bezier(
        vec![
            vec![vec![0., 0., 1.], vec![0., 12., 3.]],
            vec![vec![25.4, 0., 3.], vec![25.4, 12., 2.]],
        ],
        None,
    )
    .unwrap();
    let patch = UvRegion {
        outer: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        holes: vec![],
    };
    build_uv_region_sheet(&s, &[patch], false, 1e-7, SameSurfaceUvLimits::default()).unwrap()
}
fn geometry(a: &Model, b: &Model) {
    assert_eq!(a.1, b.1);
    assert_eq!(a.loops, b.loops);
    assert_eq!(a.shells, b.shells);
    assert_eq!(a.bodies, b.bodies);
    for (x, y) in a.vertices.iter().zip(&b.vertices) {
        for k in 0..3 {
            assert!((x.point[k] - y.point[k]).abs() < 1e-10);
        }
    }
    for (x, y) in a.faces.iter().zip(&b.faces) {
        for (p, q) in x
            .surface
            .control_points
            .iter()
            .flatten()
            .zip(y.surface.control_points.iter().flatten())
        {
            for k in 0..3 {
                assert!((p[k] - q[k]).abs() < 1e-10);
            }
        }
    }
    b.validate_continuous(100_000).unwrap();
}
#[test]
fn step_units_bind_topology_after_spatial_conversion() {
    for m in [solid(), sheet()] {
        for u in UNITS {
            for share in [false, true] {
                let (text, _, sent) = export_step_v9_in_units(&m, u, share).unwrap();
                let (restored, _, r) = import_step_v9(&text).unwrap();
                assert!(r.identity.preserved && sent.identity.preserved);
                assert!((m.tolerance_mm - restored.tolerance_mm).abs() < 1e-14);
                geometry(&m, &restored);
            }
        }
    }
}
fn occurrence(t: f64) -> StepAssemblyOccurrence {
    StepAssemblyOccurrence {
        definition: 0,
        transform: [
            [0., -1., 0., t],
            [1., 0., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    }
}
#[test]
fn shared_part_and_rotation_do_not_scale_with_translation() {
    let a = StepSharedAssembly::from_placed_solids(
        vec![solid()],
        vec![occurrence(0.), occurrence(76.2)],
    )
    .unwrap();
    for u in UNITS {
        let text = export_step_shared_assembly_in_units(&a, u).unwrap();
        let b = import_step_shared_assembly(&text).unwrap();
        assert_eq!(b.definitions().len(), 1);
        assert_eq!(b.occurrences().len(), 2);
        let shift = b.occurrences()[1].transform;
        assert!((shift[0][3] - 76.2).abs() < 1e-11);
        assert_eq!(shift[1][0], 1.);
        assert_eq!(shift[0][1], -1.);
        assert!(
            (b.definitions()[0]
                .vertices
                .iter()
                .map(|v| v.point[0])
                .fold(f64::NEG_INFINITY, f64::max)
                - 25.4)
                .abs()
                < 1e-10
        );
        b.materialize(1)
            .unwrap()
            .validate_continuous(100_000)
            .unwrap();
    }
}
/// A live array of a Solid document: every copy is one placement of the same part.
#[test]
fn a_thousand_placements_share_one_part_and_return() {
    const COPIES: usize = 1000;
    let a = StepSharedAssembly::from_placed_solids(
        vec![solid()],
        (0..COPIES).map(|i| occurrence(i as f64 * 60.)).collect(),
    )
    .unwrap();
    let text = export_step_shared_assembly_in_units(&a, UNITS[0]).unwrap();
    assert_eq!(text.matches("=MANIFOLD_SOLID_BREP(").count(), 1);
    assert!(text.len() < 1_000_000, "{} bytes", text.len());
    let b = import_step_shared_assembly(&text).unwrap();
    assert_eq!((b.definitions().len(), b.occurrences().len()), (1, COPIES));
    assert!((b.occurrences()[COPIES - 1].transform[0][3] - 59_940.).abs() < 1e-9);
}
fn rewrite_form(text: &str, expected: usize, form: usize) -> String {
    let mut n = 0;
    let mut out = String::new();
    for line in text.lines() {
        let mut line = line.to_owned();
        assert_eq!(line.len(), 80);
        if &line[72..73] == "D"
            && line[73..].trim().parse::<usize>().unwrap() % 2 == 0
            && line[..8].trim() == "514"
        {
            n += 1;
            assert_eq!(line[32..40].trim().parse::<usize>().unwrap(), expected);
            line.replace_range(32..40, &format!("{form:>8}"));
        }
        out.push_str(&line);
        out.push('\n');
    }
    assert_eq!(n, 1);
    out
}
#[test]
fn iges_53_shell_forms_and_all_units_preserve_topology() {
    for (m, form) in [(solid(), 1), (sheet(), 2)] {
        for flag in [1, 2, 4, 5, 6, 7, 8, 9, 10, 11] {
            let u = I::from_flag(flag).unwrap();
            let (text, _, sent) = export_iges_v2_in_units(&m, u).unwrap();
            assert_eq!(sent.units.declared_flag, flag);
            let (restored, _, r) = import_iges_v2(&rewrite_form(&text, form, form)).unwrap();
            assert_eq!(r.units.applied_scale_to_mm, u.scale_to_mm());
            assert!(r.identity.preserved);
            geometry(&m, &restored);
        }
    }
}
#[test]
fn legacy_514_forms_need_an_identified_historical_writer() {
    for (m, form, old) in [(solid(), 1, 0), (solid(), 1, 2), (sheet(), 2, 1)] {
        let (text, _, _) = export_iges_v2_in_units(&m, I::Millimeter).unwrap();
        let flipped = rewrite_form(&text, form, old);
        assert!(import_iges_v2(&flipped).is_err());
        let legacy = flipped.replace("IGES2.4", "IGES2.3");
        let (restored, _, _) = import_iges_v2(&legacy).unwrap();
        geometry(&m, &restored);
    }
}
