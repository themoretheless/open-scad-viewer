//! T01.4 acceptance: IGES box in both sheet and solid modes and both M1 plate
//! versions are compared with OCCT; malformed association pointers and
//! truncated loops are rejected.
use sha2::{Digest, Sha256};

const BOX_SHEETS: &str = include_str!("fixtures/iges/occt/box-0.igs");
const BOX_SOLID: &str = include_str!("fixtures/iges/occt/box-1.igs");
const M1_SHEETS: &str = include_str!("fixtures/iges/occt/M1-before-sheets.igs");
const M1_SOLID: &str = include_str!("fixtures/iges/occt/M1-before-solid.igs");
const CYLINDER_SHEETS: &str = include_str!("fixtures/iges/occt/cylinder-0.igs");
const CYLINDER_SOLID: &str = include_str!("fixtures/iges/occt/cylinder-1.igs");
const SPHERE_SHEETS: &str = include_str!("fixtures/iges/occt/sphere-0.igs");
const SPHERE_SOLID: &str = include_str!("fixtures/iges/occt/sphere-1.igs");

/// File, SHA-256, counts reported by OCCT, area, volume and centroid.
type OcctRow = (&'static str, &'static str, usize, usize, usize, f64, f64, [f64; 3]);

const OCCT: [OcctRow; 8] = [
    ("box-0.igs", "6f47493895c377597c69650f631e561888ba42e848eba537a9f27b1d03ad4ce0", 6, 0, 0, 148.0, 0.0, [0.0, 0.0, 0.0]),
    ("box-1.igs", "bc0afcc484f547deb79b7515b96c3331036380d91fc29b3b438d9c20d1895399", 6, 1, 1, 148.0, 120.0, [2.0, 2.5, 3.0]),
    ("M1-before-sheets.igs", "7d59c074103b9fd2fad70747b7bf1aea6f75dfd1ff1710af1a7e991e321ebb82", 7, 0, 0, 11321.061929821124, 0.0, [0.0, 0.0, 0.0]),
    ("M1-before-solid.igs", "a6586d9a493eac405bdf1d85f503d43c00f0dc0976e3d55ae62feebad22f4524", 7, 1, 1, 11321.061929829746, 47396.814210510754, [40.254525878811265, 25.0, 6.0]),
    ("cylinder-0.igs", "ab5b5207f93d1e8712d3e5de437a29def2c245feb56c07c0af6676f7762cf6b8", 3, 0, 0, 207.34511513261617, 0.0, [0.0, 0.0, 0.0]),
    ("cylinder-1.igs", "9abac23ac39bc745a3b71c02d438b738d7e4b893ce2c590cc90fc4efdecd9480", 3, 1, 1, 207.34511513692638, 226.19467105846508, [-5.8113838624271675e-16, 2.2707191909920798e-16, 4.000000000000001]),
    ("sphere-0.igs", "8bddb331d8de520299a9ac18da36b5ad9c6ca20d8fd83b44fbe3ee55165a0b19", 1, 0, 0, 314.1592653499999, 0.0, [0.0, 0.0, 0.0]),
    ("sphere-1.igs", "91c69200fd1ae4bb12cda85f2b29550047b697c84c76c2a8728156b6f51b4f2d", 1, 1, 1, 314.1592653589794, 523.598775598299, [3.130234960457071e-17, -1.1127863561900768e-17, -1.49213974509621e-16]),
];

fn fixture(name: &str) -> &'static str {
    match name {
        "box-0.igs" => BOX_SHEETS,
        "box-1.igs" => BOX_SOLID,
        "M1-before-sheets.igs" => M1_SHEETS,
        "M1-before-solid.igs" => M1_SOLID,
        "cylinder-0.igs" => CYLINDER_SHEETS,
        "cylinder-1.igs" => CYLINDER_SOLID,
        "sphere-0.igs" => SPHERE_SHEETS,
        "sphere-1.igs" => SPHERE_SOLID,
        _ => unreachable!(),
    }
}

fn sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn near(actual: f64, expected: f64, tolerance: f64) -> bool {
    (actual - expected).abs() <= tolerance
}

fn bounds(model: &brep_core::Model) -> [[f64; 3]; 2] {
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for point in model
        .vertices
        .iter()
        .map(|vertex| vertex.point.as_slice())
        .chain(model.edges.iter().flat_map(|edge| edge.curve.control_points.iter().map(Vec::as_slice)))
    {
        for axis in 0..3 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    [low, high]
}

/// Polygon area of one UV loop after sampling every pcurve. For the planar
/// IGES charts in these fixtures the UV axes are orthonormal physical axes, so
/// shoelace area is the physical area. Loops keep their authored orientation
/// (outer CCW, holes CW), so a face sum is outer + holes.
fn loop_area(model: &brep_core::Model, loop_index: usize) -> f64 {
    let mut points: Vec<[f64; 2]> = Vec::new();
    for coedge in &model.loops[loop_index].coedges {
        let domain = coedge.pcurve.domain();
        for sample in 0..4096 {
            let t = domain[0] + (domain[1] - domain[0]) * sample as f64 / 4096.;
            let p = coedge.pcurve.evaluate(t).unwrap().point;
            points.push([p[0], p[1]]);
        }
    }
    let mut area = 0.;
    for index in 0..points.len() {
        let a = points[index];
        let b = points[(index + 1) % points.len()];
        area += a[0] * b[1] - b[0] * a[1];
    }
    area * 0.5
}

fn planar_area(model: &brep_core::Model) -> (f64, usize) {
    let mut area = 0.;
    let mut count = 0;
    for face in &model.faces {
        if face.surface.degree_u != 1 || face.surface.degree_v != 1 {
            continue;
        }
        count += 1;
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            area += loop_area(model, wire);
        }
    }
    (area, count)
}

#[test]
fn frozen_iges_fixtures_match_the_occt_measurement_manifest() {
    for (name, hash, ..) in OCCT {
        assert_eq!(sha256(fixture(name)), hash, "{name}");
    }
}

#[test]
fn box_opens_as_six_sheets_in_mode_zero_and_one_solid_in_mode_one() {
    let (sheets, _, report) = cad_step::import_iges_v2(BOX_SHEETS).unwrap();
    assert_eq!(report.entity_count, 49);
    assert_eq!(sheets.faces.len(), 6);
    assert_eq!(sheets.shells.len(), 6);
    assert_eq!(sheets.bodies.len(), 0);
    assert!(sheets.shells.iter().all(|shell| !shell.closed));
    let [low, high] = bounds(&sheets);
    assert_eq!(low, [0., 0., 0.]);
    assert_eq!(high, [4., 5., 6.]);
    let (area, planar) = planar_area(&sheets);
    assert_eq!(planar, 6);
    assert!(near(area, OCCT[0].5, 1e-9), "box sheet area {area}");

    let (solid, _, report) = cad_step::import_iges_v2(BOX_SOLID).unwrap();
    assert_eq!(report.entity_count, 52);
    assert_eq!(solid.faces.len(), 6);
    assert_eq!(solid.shells.len(), 1);
    assert!(solid.shells[0].closed);
    assert_eq!(solid.bodies.len(), 1);
    let mass = brep_core::analysis::mass_properties(&solid, 1e-7, 2_000_000).unwrap();
    assert!(near(mass.surface_area_mm2, OCCT[1].5, 1e-6), "box area {}", mass.surface_area_mm2);
    assert!(near(mass.signed_volume_mm3, OCCT[1].6, 1e-6), "box volume {}", mass.signed_volume_mm3);
    for axis in 0..3 {
        assert!(near(mass.centroid[axis], OCCT[1].7[axis], 1e-6), "box centroid {axis}");
    }
}

#[test]
fn m1_plate_opens_as_sheets_and_as_a_solid_matching_occt() {
    let (sheets, _, report) = cad_step::import_iges_v2(M1_SHEETS).unwrap();
    assert_eq!(report.entity_count, 73);
    assert_eq!(sheets.faces.len(), 7);
    assert_eq!(sheets.shells.len(), 7);
    assert_eq!(sheets.bodies.len(), 0);
    assert!(sheets.shells.iter().all(|shell| !shell.closed));
    let [low, high] = bounds(&sheets);
    assert_eq!(low, [0., 0., 0.]);
    assert_eq!(high, [80., 50., 12.]);
    let (plane_area, planar) = planar_area(&sheets);
    assert_eq!(planar, 6);
    // The seventh sheet is the exact revolved cylinder: r=4, height=12.
    let cylinder = sheets
        .faces
        .iter()
        .find(|face| face.surface.degree_v == 2)
        .expect("revolved cylinder sheet");
    assert_eq!(cylinder.surface.control_points.len(), 2);
    assert_eq!(cylinder.surface.control_points[0].len(), 9);
    let p = cylinder.surface.evaluate(0., 0.).unwrap().point;
    let q = cylinder.surface.evaluate(1., 0.).unwrap().point;
    assert!(near((p[0] - 20.).hypot(p[1] - 25.), 4., 1e-9));
    assert!(near((q[0] - 20.).hypot(q[1] - 25.), 4., 1e-9));
    assert!(near(q[2] - p[2], 12., 1e-9));
    let cylinder_area = 2. * std::f64::consts::PI * 4. * 12.;
    assert!(
        near(plane_area + cylinder_area, OCCT[2].5, 1e-3),
        "M1 sheet area {} vs {}",
        plane_area + cylinder_area,
        OCCT[2].5
    );

    let (solid, _, report) = cad_step::import_iges_v2(M1_SOLID).unwrap();
    assert_eq!(report.entity_count, 70);
    assert_eq!(solid.faces.len(), 7);
    assert_eq!(solid.shells.len(), 1);
    assert!(solid.shells[0].closed);
    assert_eq!(solid.bodies.len(), 1);
    let mass = brep_core::analysis::mass_properties(&solid, 1e-7, 2_000_000).unwrap();
    assert!(near(mass.surface_area_mm2, OCCT[3].5, 1e-5), "M1 area {}", mass.surface_area_mm2);
    assert!(near(mass.signed_volume_mm3, OCCT[3].6, 1e-5), "M1 volume {}", mass.signed_volume_mm3);
    for axis in 0..3 {
        assert!(near(mass.centroid[axis], OCCT[3].7[axis], 1e-5), "M1 centroid {axis}");
    }
}

#[test]
fn back_pointer_associativity_form_fourteen_imports_the_same_box() {
    let mut lines = BOX_SHEETS.lines().map(str::to_owned).collect::<Vec<_>>();
    let first = lines
        .iter()
        .position(|line| {
            line.as_bytes()[72] == b'D' && line[73..].trim().parse::<usize>() == Ok(1)
        })
        .unwrap();
    lines[first + 1].replace_range(32..40, &format!("{:8}", 14));
    let form14 = lines.join("\n") + "\n";
    let (model, _, _) = cad_step::import_iges_v2(&form14).unwrap();
    assert_eq!(model.faces.len(), 6);
    assert_eq!(model.bodies.len(), 0);
    assert_eq!(model.shells.len(), 6);
}

/// Rewrite one parameter record while keeping the 80-column physical layout.
fn rewrite_parameters(text: &str, old: &str, new: &str) -> String {
    assert!(old.len() <= 64 && new.len() <= 64);
    let mut changed = false;
    let lines = text
        .lines()
        .map(|line| {
            if !changed && line.as_bytes().get(72) == Some(&b'P') && line.starts_with(old) {
                changed = true;
                format!("{new:64}{}", &line[64..])
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>();
    assert!(changed, "parameter record not found: {old}");
    lines.join("\n") + "\n"
}

#[test]
fn invalid_association_pointer_is_rejected_with_de_context() {
    let broken = rewrite_parameters(
        M1_SHEETS,
        "402,7,3,19,35,57,73,95,111;",
        "402,7,3,999999,35,57,73,95,111;",
    );
    let error = cad_step::import_iges_v2(&broken).unwrap_err();
    assert_eq!(error.code, "BREP_IGES_V2_REFUSED");
    assert!(error.message.contains("DE 999999"), "{}", error.message);
    assert!(error.message.contains("DE 1"), "{}", error.message);
}

#[test]
fn truncated_loop_contour_is_rejected_with_its_de() {
    let broken = rewrite_parameters(
        BOX_SOLID,
        "508,4,0,17,1,0,0,0,17,2,1,0,0,17,3,1,0,0,17,4,0,0;",
        "508,5,0,17,1,0,0,0,17,2,1,0,0,17,3,1,0,0,17,4,0,0;",
    );
    let error = cad_step::import_iges_v2(&broken).unwrap_err();
    assert_eq!(error.code, "BREP_IGES_V2_REFUSED");
    assert!(error.message.contains("DE 15"), "{}", error.message);
    assert!(error.message.contains("Truncated IGES loop DE 15"), "{}", error.message);
}

#[test]
fn cylinder_opens_as_three_sheets_and_as_one_solid_matching_occt() {
    let (sheets, _, report) = cad_step::import_iges_v2(CYLINDER_SHEETS).unwrap();
    assert_eq!(report.entity_count, 27);
    assert_eq!(sheets.faces.len(), 3);
    assert_eq!(sheets.shells.len(), 3);
    assert_eq!(sheets.bodies.len(), 0);
    assert!(sheets.shells.iter().all(|shell| !shell.closed));
    let [low, high] = bounds(&sheets);
    assert_eq!(low, [-3., -3., 0.]);
    assert_eq!(high, [3., 3., 8.]);
    let (plane_area, planar) = planar_area(&sheets);
    assert_eq!(planar, 2);
    let lateral = 2. * std::f64::consts::PI * 3. * 8.;
    assert!(
        near(plane_area + lateral, OCCT[4].5, 1e-3),
        "cylinder sheet area {} vs {}",
        plane_area + lateral,
        OCCT[4].5
    );

    let (solid, _, report) = cad_step::import_iges_v2(CYLINDER_SOLID).unwrap();
    assert_eq!(report.entity_count, 30);
    assert_eq!(solid.faces.len(), 3);
    assert_eq!(solid.shells.len(), 1);
    assert!(solid.shells[0].closed);
    assert_eq!(solid.bodies.len(), 1);
    let mass = brep_core::analysis::mass_properties(&solid, 1e-7, 2_000_000).unwrap();
    assert!(near(mass.surface_area_mm2, OCCT[5].5, 1e-5), "cylinder area {}", mass.surface_area_mm2);
    assert!(near(mass.signed_volume_mm3, OCCT[5].6, 1e-5), "cylinder volume {}", mass.signed_volume_mm3);
    for axis in 0..3 {
        assert!(near(mass.centroid[axis], OCCT[5].7[axis], 1e-5), "cylinder centroid {axis}");
    }
}

#[test]
fn sphere_opens_as_one_sheet_and_one_solid_matching_occt() {
    let (sheet, _, report) = cad_step::import_iges_v2(SPHERE_SHEETS).unwrap();
    assert_eq!(report.entity_count, 14);
    assert_eq!(sheet.faces.len(), 1);
    assert_eq!(sheet.shells.len(), 1);
    assert!(!sheet.shells[0].closed);
    assert_eq!(sheet.bodies.len(), 0);
    let face = &sheet.faces[0];
    assert_eq!((face.surface.degree_u, face.surface.degree_v), (2, 2));
    let u_domain = [
        face.surface.knots_u[face.surface.degree_u],
        face.surface.knots_u[face.surface.control_points.len()],
    ];
    let v_domain = [
        face.surface.knots_v[face.surface.degree_v],
        face.surface.knots_v[face.surface.control_points[0].len()],
    ];
    for iu in 0..=4 {
        for iv in 0..=8 {
            let u = u_domain[0] + (u_domain[1] - u_domain[0]) * iu as f64 / 4.;
            let v = v_domain[0] + (v_domain[1] - v_domain[0]) * iv as f64 / 8.;
            let p = face.surface.evaluate(u, v).unwrap().point;
            assert!(near(p[0].hypot(p[1]).hypot(p[2]), 5., 1e-9), "sphere radius u={u} v={v}");
        }
    }
    for (u, v, expected) in [
        (0., 0., [5., 0., 0.]),
        (0., std::f64::consts::PI, [-5., 0., 0.]),
        (0., std::f64::consts::FRAC_PI_2, [0., -5., 0.]),
        (0., 3. * std::f64::consts::FRAC_PI_2, [0., 5., 0.]),
        (std::f64::consts::FRAC_PI_2, 0., [0., 0., 5.]),
        (-std::f64::consts::FRAC_PI_2, 0., [0., 0., -5.]),
    ] {
        let p = face.surface.evaluate(u, v).unwrap().point;
        for axis in 0..3 {
            assert!(near(p[axis], expected[axis], 1e-9), "sphere axis {axis}: {p:?}");
        }
    }
    // Pole/seam topology: two pole vertices, two seam edges and two collapsed
    // pole edges form the periodic rectangle. The OCCT sheet area is in the
    // manifest; the radius/pole samples above certify the spherical geometry.
    assert_eq!(sheet.vertices.len(), 2);
    assert_eq!(sheet.edges.len(), 4);
    assert_eq!(sheet.edges.iter().filter(|edge| edge.degenerate).count(), 2);
    assert_eq!(sheet.loops[0].coedges.len(), 4);

    let (solid, _, report) = cad_step::import_iges_v2(SPHERE_SOLID).unwrap();
    assert_eq!(report.entity_count, 16);
    assert_eq!(solid.faces.len(), 1);
    assert_eq!(solid.shells.len(), 1);
    assert!(solid.shells[0].closed);
    assert_eq!(solid.bodies.len(), 1);
    let mass = brep_core::analysis::mass_properties(&solid, 1e-7, 2_000_000).unwrap();
    assert!(near(mass.surface_area_mm2, OCCT[7].5, 1e-5), "sphere area {}", mass.surface_area_mm2);
    assert!(near(mass.signed_volume_mm3, OCCT[7].6, 1e-5), "sphere volume {}", mass.signed_volume_mm3);
    for axis in 0..3 {
        assert!(near(mass.centroid[axis], OCCT[7].7[axis], 1e-5), "sphere centroid {axis}");
    }
}
