//! Booleans of solids that share a cone, a sphere or a torus, also with the patches of
//! one turned against those of the other: neither has an edge where the other has one.
use brep_core::analysis::mass_properties;
use brep_core::{Model, boolean, cuboid, frustum, sphere, torus, transform::affine};

fn turned(model: &Model, angle: f64) -> Model {
    let (s, c) = angle.sin_cos();
    let mut out = model.clone();
    let put = |p: &mut [f64]| {
        let (x, y) = (p[0], p[1]);
        p[0] = c * x - s * y;
        p[1] = s * x + c * y;
    };
    out.vertices.iter_mut().for_each(|v| put(&mut v.point));
    for e in &mut out.edges {
        e.curve.control_points.iter_mut().for_each(|p| put(p));
    }
    for f in &mut out.faces {
        (f.surface.control_points.iter_mut().flatten()).for_each(|p| put(p));
    }
    out.validate().unwrap();
    out
}

fn volume(model: &Model) -> f64 {
    model.validate().unwrap();
    mass_properties(model, 1e-5, 20_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn slab(low: f64, high: f64) -> Model {
    cuboid([-40., -40., low], [40., 40., high]).unwrap()
}

/// Takes a slice out, puts it back turned, joins a lower part with the whole and takes
/// it away again. Returns the number of faces after the refill.
fn round_trip(solid: &Model, slice: [f64; 2], angle: f64) -> usize {
    let whole = volume(solid);
    let near = |found: f64, wanted: f64| {
        assert!((found - wanted).abs() < 2e-4 * whole, "{found} {wanted}");
    };
    let slab = slab(slice[0], slice[1]);
    let cut = boolean(solid, &slab, "difference").unwrap();
    let mid = boolean(solid, &slab, "intersection").unwrap();
    near(volume(&cut) + volume(&mid), whole);
    let full = boolean(&cut, &turned(&mid, angle), "union").unwrap();
    near(volume(&full), whole);
    let again = turned(solid, angle);
    near(volume(&boolean(&cut, &again, "union").unwrap()), whole);
    let rest = boolean(&again, &cut, "difference").unwrap();
    near(volume(&rest), volume(&mid));
    full.faces.len()
}

#[test]
fn a_slice_of_a_cone_goes_back() {
    let cone = frustum(8., 3., 10.).unwrap();
    assert_eq!(round_trip(&cone, [4., 6.], 0.3), 6);
}

/// The solid along another axis and away from the origin.
fn tilted(model: &Model) -> Model {
    let (s, c) = 0.7f64.sin_cos();
    let row = [
        [c, 0., s, 5.],
        [0., 1., 0., -3.],
        [-s, 0., c, 2.],
        [0., 0., 0., 1.],
    ];
    affine(model, row).unwrap()
}

#[test]
fn a_slice_of_a_sphere_goes_back() {
    let ball = sphere(8.).unwrap();
    assert_eq!(round_trip(&ball, [4., 6.], 0.3), 8);
    // The part with the pole.
    assert_eq!(round_trip(&ball, [6., 9.], 0.), 8);
}

#[test]
fn a_slice_of_a_torus_goes_back() {
    let ring = torus(12., 6.).unwrap();
    assert_eq!(round_trip(&ring, [2., 3.], 0.), 16);
    assert_eq!(round_trip(&ring, [2., 3.], 0.3), 16);
}

#[test]
fn round_faces_join_in_any_position() {
    for (solid, slice, faces) in [
        (sphere(8.).unwrap(), [4., 6.], 8),
        (torus(12., 6.).unwrap(), [2., 3.], 16),
    ] {
        let slab = tilted(&slab(slice[0], slice[1]));
        let solid = tilted(&solid);
        let cut = boolean(&solid, &slab, "difference").unwrap();
        let mid = boolean(&solid, &slab, "intersection").unwrap();
        let full = boolean(&cut, &mid, "union").unwrap();
        assert_eq!(full.faces.len(), faces);
        assert!((volume(&full) - volume(&solid)).abs() < 1e-5);
        // The joined faces take part in the next operation.
        let again = boolean(&full, &slab, "difference").unwrap();
        assert!((volume(&again) - volume(&cut)).abs() < 1e-5);
    }
}
