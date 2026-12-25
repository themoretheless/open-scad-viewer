//! T01.3 acceptance: a NIST AP242 original whose shared edge has no UV curve
//! is imported through certified pullback within the declared model tolerance.
//!
//! The fixture is the verbatim public-domain NIST MBE PMI corpus file
//! `nist_ctc_01_asme1_ap242-e1.stp`; the hash guard pins the exact bytes the
//! qualification record refers to.
use sha2::{Digest, Sha256};

const CTC01: &str = include_str!("fixtures/nist-ctc-01-ap242-e1.stp");
const CTC01_SHA256: &str = "85a5752da05f53c456ca3a9e038c90358e1d5a3141d1f0d6e5f0970f2356e821";

// OpenCascade 7.9 reference for the same file (`BRepGProp` volume/centroid and
// `TopExp_Explorer` face count), computed independently by the qualification
// environment from the unmodified original.
const OCCT_FACES: usize = 117;
const OCCT_VOLUME_MM3: f64 = 14_644_823.305_937_584;
const OCCT_CENTROID_MM: [f64; 3] = [
    -2.292_644_489_771_922_3,
    -1.363_451_680_192_216_7,
    -32.297_441_778_702_57,
];

fn near(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

#[test]
fn fixture_is_the_verbatim_nist_ctc_01_ap242_original() {
    let hex: String = Sha256::digest(CTC01.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(hex, CTC01_SHA256);
}

struct SharedEdge {
    index: usize,
    midpoint: [f64; 3],
    faces: Vec<usize>,
}

/// STEP edge #1725 is the half circle between vertices #2471/#2472 around
/// circle #998 (centre -160,45,0, radius 12.5, axis +Z). Its arc leaves the
/// centre through +Y-local, so its midpoint is the quadrant point.
fn locate_shared_edge(model: &brep_core::Model) -> SharedEdge {
    let start = [-149.030_217_976_37, 39.007_180_767_447_5, 0.0];
    let end = [-170.969_782_023_63, 50.992_819_232_552_5, 0.0];
    let quadrant_mid = [-154.007_180_767_448, 55.969_782_023_629_8, 0.0];
    let near_point = |p: &[f64], q: &[f64; 3]| {
        p.len() == 3 && p.iter().zip(q).all(|(a, b)| (a - b).abs() < 1e-5)
    };
    let mut found = Vec::new();
    for (index, edge) in model.edges.iter().enumerate() {
        let domain = edge.curve.domain();
        let a = edge.curve.evaluate(domain[0]).expect("edge start").point;
        let b = edge.curve.evaluate(domain[1]).expect("edge end").point;
        let oriented = near_point(&a, &start) && near_point(&b, &end);
        let reversed = near_point(&a, &end) && near_point(&b, &start);
        if !oriented && !reversed {
            continue;
        }
        let mid = edge
            .curve
            .evaluate((domain[0] + domain[1]) * 0.5)
            .expect("edge midpoint")
            .point;
        if !near_point(&mid, &quadrant_mid) {
            // The complementary half circle #1728 shares the same endpoints.
            continue;
        }
        let faces: Vec<usize> = model
            .faces
            .iter()
            .enumerate()
            .filter(|(_, face)| {
                std::iter::once(&face.outer)
                    .chain(&face.holes)
                    .any(|loop_id| {
                        model.loops[*loop_id]
                            .coedges
                            .iter()
                            .any(|coedge| coedge.edge == index)
                    })
            })
            .map(|(face, _)| face)
            .collect();
        found.push(SharedEdge {
            index,
            midpoint: [mid[0], mid[1], mid[2]],
            faces,
        });
    }
    assert_eq!(found.len(), 1, "expected exactly one #1725 half-circle");
    found.pop().unwrap()
}

/// Radius and centre of a full rational cylinder control net (nine U rows,
/// two V columns): opposite rows 0 and 4 sit at +r and -r around the axis.
fn cylinder_axis_and_radius(surface: &nurbs_core::surface::Surface) -> Option<([f64; 3], f64)> {
    if surface.degree_u != 2 || surface.degree_v != 1 {
        return None;
    }
    if surface.control_points.len() != 9 || surface.control_points[0].len() != 2 {
        return None;
    }
    let p0 = &surface.control_points[0][0];
    let p4 = &surface.control_points[4][0];
    let diameter = (0..3)
        .map(|axis| (p0[axis] - p4[axis]).powi(2))
        .sum::<f64>()
        .sqrt();
    let centre = std::array::from_fn(|axis| (p0[axis] + p4[axis]) * 0.5);
    Some((centre, diameter * 0.5))
}

#[test]
fn nist_ctc_01_ap242_opens_with_shared_edge_shell_and_reference_mass() {
    let (model, certificate, _report) =
        cad_step::import_step_v10(CTC01).expect("AP242 NIST import");
    assert_eq!(model.faces.len(), OCCT_FACES);
    assert_eq!(model.bodies.len(), 1, "one solid body");
    assert_eq!(model.shells.len(), 1, "one shell");
    assert!(model.shells[0].closed, "shell is closed");
    assert!(certificate.complete, "V8 topology certificate is complete");
    // GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT declares 0.01 mm in this original.
    assert_eq!(model.tolerance_mm, 0.01);

    let shared = locate_shared_edge(&model);
    assert_eq!(shared.faces.len(), 2, "edge #1725 belongs to two trimmed faces");
    let mut cylindrical = 0;
    for &face_id in &shared.faces {
        let face = &model.faces[face_id];
        if let Some((centre, radius)) = cylinder_axis_and_radius(&face.surface) {
            assert!(near(radius, 12.5, 1e-9), "cylinder #3509 radius {radius}");
            assert!(
                near(centre[0], -160.0, 1e-9)
                    && near(centre[1], 45.0, 1e-9)
                    && near(centre[2], 0.0, 1e-9),
                "cylinder #3509 centre {centre:?}"
            );
            cylindrical += 1;
        }
        // Both face uses carry a pcurve whose endpoints lift onto the common
        // edge vertices within the declared model tolerance.
        let mut uses = 0;
        for loop_id in std::iter::once(&face.outer).chain(&face.holes) {
            for coedge in &model.loops[*loop_id].coedges {
                if coedge.edge != shared.index {
                    continue;
                }
                uses += 1;
                let domain = coedge.pcurve.domain();
                let edge_vertices = model.edges[shared.index].vertices;
                let start_vertex = edge_vertices[usize::from(coedge.reversed)];
                let end_vertex = edge_vertices[usize::from(!coedge.reversed)];
                for (parameter, vertex_id) in [(domain[0], start_vertex), (domain[1], end_vertex)] {
                    let uv = coedge.pcurve.evaluate(parameter).expect("pcurve endpoint").point;
                    let lifted = face
                        .surface
                        .evaluate(uv[0], uv[1])
                        .expect("surface lift")
                        .point;
                    let vertex = model.vertices[vertex_id].point;
                    assert!(
                        (0..3).all(|axis| near(lifted[axis], vertex[axis], model.tolerance_mm)),
                        "pcurve endpoint {uv:?} lifts to {lifted:?}, vertex {vertex:?}"
                    );
                }
            }
        }
        assert_eq!(uses, 1, "one coedge use per adjacent face");
    }
    assert_eq!(cylindrical, 1, "one adjacent face is cylinder #3509");
    assert!(near(shared.midpoint[0], -154.007_180_767_448, 1e-4));

    let mass = brep_core::analysis::mass_properties(&model, 1e-6, 2_000_000)
        .expect("mass properties of imported AP242 solid");
    let relative = (mass.signed_volume_mm3 - OCCT_VOLUME_MM3).abs() / OCCT_VOLUME_MM3;
    assert!(
        relative < 1e-6,
        "volume {:.6} differs from OCCT {:.6} by {:.3e}",
        mass.signed_volume_mm3,
        OCCT_VOLUME_MM3,
        relative
    );
    for (axis, expected) in OCCT_CENTROID_MM.into_iter().enumerate() {
        assert!(
            near(mass.centroid[axis], expected, 1e-4),
            "centroid[{axis}] {} differs from OCCT {expected}",
            mass.centroid[axis]
        );
    }
}

/// The importer either computes the edge again from its two faces and says so, or
/// refuses it. Either way the answer names the edge.
fn changed_edge(anchor: &str, near: &str, far: &str, edge: usize) {
    assert!(CTC01.contains(anchor), "fixture entity changed");
    let imported = cad_step::import_step_geometry(&CTC01.replacen(anchor, near, 1)).expect("a small miss is repaired");
    let refit = |entity| imported.report.trim_repairs.iter().any(|r| r.action == "refitEdge" && r.entity == entity);
    assert!(refit(edge), "the repair must name the edge");
    assert!(imported.report.metadata_loss.iter().any(|loss| loss == "geometry.edge_refit"));
    let Err(error) = cad_step::import_step_geometry(&CTC01.replacen(anchor, far, 1)) else {
        panic!("a curve far from its faces must be refused");
    };
    assert!(
        error.message.contains(&format!("EDGE_CURVE #{edge}")),
        "refusal must name the edge, got: {}",
        error.message
    );
}

#[test]
fn a_shifted_edge_curve_is_repaired_or_refused_by_its_number() {
    // An interior control point of direct B-spline edge #1810. Its endpoints stay on the
    // model; the declared uncertainty is 0.01 mm.
    changed_edge(
        "#3681=CARTESIAN_POINT('',(-248.861730817485,-141.012520006499,-54.2984713516197));",
        "#3681=CARTESIAN_POINT('',(-248.611730817485,-141.012520006499,-54.2984713516197));",
        "#3681=CARTESIAN_POINT('',(-243.861730817485,-141.012520006499,-54.2984713516197));",
        1810,
    );
}

#[test]
fn a_moved_circle_is_repaired_or_refused_by_the_number_of_its_edge() {
    // The authored circle #998 of direct edge #1725 no longer passes through its vertices.
    changed_edge(
        "#998=CIRCLE('',#3966,12.5);",
        "#998=CIRCLE('',#3966,12.55);",
        "#998=CIRCLE('',#3966,13.5);",
        1725,
    );
}
