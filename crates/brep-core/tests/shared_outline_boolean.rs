//! Booleans of solids that begin at one outline, and of solids with twisted walls. The
//! expected volumes are integrals of the areas of the flat sections.
use brep_core::{
    LoftPlane, LoftSection, Model, analysis, boolean, branching_loft, extrude_polygon, sketch,
};
use nurbs_core::curve::Curve;

fn circle(radius: f64, [x, y]: [f64; 2]) -> Vec<Curve> {
    let mut wire = sketch::circle_wire(radius).unwrap();
    for p in wire.iter_mut().flat_map(|c| &mut c.control_points) {
        p[0] += x;
        p[1] += y;
    }
    wire
}

fn level(height: f64, loops: Vec<Vec<Curve>>) -> LoftSection {
    LoftSection {
        loops,
        plane: LoftPlane::level(height),
    }
}

/// Union, intersection and both differences.
fn check(a: &Model, b: &Model, want: [f64; 4]) {
    let done = [
        boolean(a, b, "union"),
        boolean(a, b, "intersection"),
        boolean(a, b, "difference"),
        boolean(b, a, "difference"),
    ];
    for (model, want) in done.into_iter().zip(want) {
        let model = model.unwrap();
        model.validate().unwrap();
        let mass = analysis::mass_properties(&model, 1e-7, 4_000_000).unwrap();
        let got = mass.signed_volume_mm3;
        assert!((got - want).abs() < 1e-4, "{got} is not {want}");
    }
}

#[test]
fn slanted_cones_from_one_circle() {
    let leg = |centre: [f64; 2], radius: f64| {
        let round = circle(10., [0., 0.]);
        let sections = [
            level(0., vec![round]),
            level(20., vec![circle(radius, centre)]),
        ];
        branching_loft(&sections, 1e-7).unwrap()
    };
    let a = leg([-8.63195, 4.29232], 3.6648);
    let b = leg([2.01433, 7.86112], 6.89864);
    let want = [5344.9336898, 2334.2998455, 808.9423336, 2201.6915107];
    check(&a, &b, want);
}

#[test]
fn a_box_cuts_a_twisted_post() {
    let square = |angle: f64| {
        let (sin, cos) = angle.sin_cos();
        let corners = [[-10., -10.], [10., -10.], [10., 10.], [-10., 10.]];
        let turned = corners.map(|[x, y]: [f64; 2]| [cos * x - sin * y, sin * x + cos * y]);
        vec![
            sketch::polygon_wire(turned.to_vec()).unwrap(),
            sketch::circle_wire(1.).unwrap(),
        ]
    };
    let sections = [level(0., square(-0.1)), level(20., square(0.1))];
    let post = branching_loft(&sections, 1e-7).unwrap();
    let outline = [[-4., -15.], [4., -15.], [4., -4.], [-4., -4.]];
    let cutter = extrude_polygon(&outline, 5., 16.).unwrap();
    let (union, both, rest) = (8327.4978323, 524.5145222, 443.4854778);
    check(&post, &cutter, [union, both, union - both - rest, rest]);
}
