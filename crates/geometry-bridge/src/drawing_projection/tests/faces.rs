use super::*;
use nurbs_core::{surface::Surface, trim_domain::Location};

const BAND: f64 = 1e-5;

/// The trims of the flat face with these outlines. They have to reach all sides of the unit square, whose places are its parameters.
fn trims(outlines: &[Vec<Flat>]) -> FaceDomain {
    let wires: Vec<_> = outlines.iter().map(|p| brep_core::sketch::polygon_wire(p.clone()).unwrap()).collect();
    let loops = brep_core::planar_trim::orient_even_odd(&wires, 1e-7).unwrap();
    let model = brep_core::prism::extrude(&loops, 0., 1.).unwrap();
    let index = model.faces.iter().position(|face| face.surface.control_points.iter().flatten().all(|p| p[2] == 1.)).unwrap();
    FaceDomain::new(&model, index, TRIM).unwrap()
}
fn square(low: f64, high: f64) -> Vec<Flat> {
    vec![[low, low], [high, low], [high, high], [low, high]]
}
fn arch() -> Surface {
    Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: [[0., 0.], [0.5, 3.], [1., 0.]].map(|[x, z]| vec![vec![x, 0., z], vec![x, 1., z]]).to_vec(),
        weights: vec![vec![1.; 2]; 3],
        periodic_u: false,
        periodic_v: false,
    }
}
/// A tube along Y of the sheet, whose seam is its line nearest to the viewer.
fn tube() -> Surface {
    let ring = [[0., 1.], [-1., 1.], [-1., 0.], [-1., -1.], [0., -1.], [1., -1.], [1., 0.], [1., 1.], [0., 1.]];
    Surface {
        knots_u: vec![0., 0., 0., 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1., 1., 1.],
        control_points: ring.map(|[x, z]| vec![vec![5. * x, 0., 5. * z], vec![5. * x, 1., 5. * z]]).to_vec(),
        weights: (0..9).map(|i| vec![if i % 2 == 0 { 1. } else { std::f64::consts::FRAC_1_SQRT_2 }; 2]).collect(),
        ..arch()
    }
}
fn hides(shade: &Shade, at: [f64; 3]) -> bool {
    let mut work = 0;
    shade.hides(at, [1., 0.], BAND, &mut work).unwrap()
}

#[test]
fn a_curved_face_hides_what_lies_behind_it_and_not_behind_its_hole() {
    let (whole, open) = (curved(&arch(), trims(&[square(0., 1.)])).unwrap(), curved(&arch(), trims(&[square(0., 1.), square(0.35, 0.65)])).unwrap());
    assert_eq!(whole.bounds, [[0., 1.], [0., 1.], [0., 3.]]);
    for (at, behind, through) in [
        // The arch is 1.44 high at a place 0.4 from its foot.
        ([0.4, 0.4, -1.], true, true),
        ([0.4, 0.4, 1.43], true, true),
        ([0.4, 0.4, 1.45], false, false),
        ([0.2, 0.4, -1.], true, false),
        ([0.35 - 1e-4, 0.4, -1.], true, false),
        ([0.35 + 1e-4, 0.4, -1.], true, true),
        ([1. - 1e-4, 0.1, -1.], true, false),
        ([1. + 1e-4, 0.1, -1.], false, false),
    ] {
        assert_eq!(hides(&whole, at), behind, "{at:?}");
        assert_eq!(hides(&open, at), behind && !through, "{at:?}");
    }
}
#[test]
fn a_seam_does_not_open_a_face() {
    // Its parameters end at the seam, but the face goes on. The hole is on the far side.
    let surface = tube();
    let shade = curved(&surface, trims(&[square(0., 1.), square(0.35, 0.65)])).unwrap();
    let Shape::Curved { domain, .. } = &shade.shape else { unreachable!() };
    assert!(domain.classify([[0., 1e-6], [0.5, 0.5]], 1000).unwrap().location == Location::Unresolved);
    for x in [0., 1e-9, -3e-6, 1e-5, -4e-5, 0.3] {
        assert!(hides(&shade, [x, 0.5, 4.]), "{x}");
        assert!(!hides(&shade, [x, 0.5, 5.]) && !hides(&shade, [x, 1. + 1e-4, 4.]), "{x}");
        // Behind the hole the near side of the tube still hides everything.
        assert!(hides(&shade, [x, 0.5, -6.]), "{x}");
    }
    // A notch at the seam does open it: 0.028 of the ring from the seam towards the left.
    let notch = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.9], [1e-3, 0.9], [1e-3, 0.1], [0., 0.1]];
    let shade = curved(&surface, trims(&[notch.to_vec()])).unwrap();
    for (x, y, hidden) in [(0.01, 0.5, true), (0., 0.5, false), (-0.014, 0.5, false), (-0.028, 0.5, false), (-0.029, 0.5, true), (0., 0.05, true)] {
        assert_eq!(hides(&shade, [x, y, 4.]), hidden, "{x} {y}");
    }
}
#[test]
fn a_flat_face_hides_only_inside_its_band() {
    let model = brep_core::cuboid([1., 2., 3.], [5., 9., 4.]).unwrap();
    let mut shades = vec![];
    add(&model, "top", &mut shades).unwrap();
    sort(&mut shades);
    // The sheet looks down with Y turned over: the box is 1..5 by -9..-2, and its top is 4 high.
    assert!(shades.windows(2).all(|s| s[0].bounds[2][1] >= s[1].bounds[2][1]));
    let flat: Vec<_> = shades.iter().filter(|s| matches!(s.shape, Shape::Planar(_))).collect();
    assert_eq!(flat.len(), 2);
    let mut work = 0;
    let meshes = Meshes::new(vec![]);
    let mut asked = |at: [f64; 3], along: Flat| covered(at, along, &meshes, &shades, BAND, &mut work).unwrap();
    for (inside, expected) in [(-1., false), (-1e-4, false), (0.5 * BAND, false), (2. * BAND, true), (1., true)] {
        assert_eq!(asked([1. + inside, -5., 0.], [0.6, 0.8]), expected, "{inside}");
        assert_eq!(asked([3., -9. + inside, 0.], [0.6, 0.8]), expected, "{inside}");
    }
    assert!(!asked([3., -5., 4.], [1., 0.]) && asked([3., -5., 4. - 2.1 * BAND], [1., 0.]) && asked([3., -5., 3.], [1., 0.]));
    // Right below an edge only a line that runs along it is hidden.
    assert!(asked([1., -5., 0.], [0., 1.]) && !asked([1., -5., 0.], [1., 0.]) && !asked([1., -9.5, 0.], [0., 1.]));
    assert!(work > 0);
}
