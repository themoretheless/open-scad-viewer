use mesh_topology::regions::{Bend, Line, Regions, Shape, regions};
use polygon_core::Mesh;
use polygon_core::solid::boolean::{Operation, Options, boolean};
use polygon_core::solid::primitives::{cube, cylinder, sphere};

fn found(mesh: &Mesh) -> Regions {
    let found = regions(&mesh.view(), 30.).unwrap();
    let triangles: usize = found.faces.iter().map(|f| f.triangles).sum();
    assert_eq!(triangles, mesh.indices.len() / 3);
    assert_eq!(found.face_of.len(), triangles);
    found
}

fn moved(mesh: Mesh, by: [f64; 3]) -> Mesh {
    let [x, y, z] = by;
    mesh.transform([
        [1., 0., 0., x],
        [0., 1., 0., y],
        [0., 0., 1., z],
        [0., 0., 0., 1.],
    ])
    .unwrap()
}

fn cut(a: &Mesh, b: &Mesh) -> Mesh {
    boolean(a, b, Operation::Difference, &Options::default())
        .unwrap()
        .mesh
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3 * b.abs().max(1.)
}

fn round_walls(found: &Regions) -> Vec<(f64, f64, f64, bool)> {
    let wall = |f: &mesh_topology::regions::Face| match f.shape {
        Shape::Cylinder {
            radius,
            length,
            sweep_degrees,
            inner,
            ..
        } => Some((radius, length, sweep_degrees, inner)),
        _ => None,
    };
    found.faces.iter().filter_map(wall).collect()
}

#[test]
fn a_box_has_six_flat_faces_and_twelve_straight_edges() {
    let found = found(&cube([10., 20., 30.], false).unwrap());
    assert_eq!((found.faces.len(), found.edges.len()), (6, 12));
    assert!(near(found.faces[0].area, 600.) && near(found.faces[5].area, 200.));
    assert!(
        found
            .faces
            .iter()
            .all(|f| matches!(f.shape, Shape::Plane { .. }))
    );
    for edge in &found.edges {
        assert_eq!(
            (edge.bend, edge.line, edge.closed),
            (Bend::Convex, Line::Straight, false)
        );
        assert!(near(edge.angle_degrees, 90.));
    }
    assert!(near(found.edges[0].length, 30.) && near(found.edges[11].length, 10.));
}

#[test]
fn a_hole_is_a_round_inner_wall_with_two_round_rims() {
    let plate = cube([40., 40., 5.], true).unwrap();
    let hole = moved(cylinder(20., 4., 4., 48, true).unwrap(), [6., -3., 0.]);
    let found = found(&cut(&plate, &hole));
    assert_eq!(found.faces.len(), 7);
    let Shape::Cylinder {
        origin,
        axis,
        radius,
        length,
        sweep_degrees,
        inner,
    } = found
        .faces
        .iter()
        .find(|f| !matches!(f.shape, Shape::Plane { .. }))
        .unwrap()
        .shape
    else {
        panic!("not a cylinder")
    };
    assert!(near(radius, 4.) && near(length, 5.) && inner);
    assert_eq!(sweep_degrees, 360.);
    assert!(near(axis[2], 1.));
    assert!(near(origin[0], 6.) && near(origin[1], -3.) && near(origin[2], -2.5));
    let rims: Vec<_> = found.edges.iter().filter(|e| e.closed).collect();
    assert_eq!(rims.len(), 2);
    for rim in rims {
        assert_eq!(rim.bend, Bend::Convex);
        let Line::Arc {
            center,
            radius,
            sweep_degrees,
            ..
        } = rim.line
        else {
            panic!("not round")
        };
        assert!(near(radius, 4.) && near(center[0], 6.) && sweep_degrees == 360.);
    }
}

#[test]
fn a_boss_on_a_plate_meets_it_in_a_concave_edge() {
    let plate = cube([40., 40., 5.], true).unwrap();
    let boss = cylinder(10., 6., 6., 36, false).unwrap();
    let union = boolean(&plate, &boss, Operation::Union, &Options::default())
        .unwrap()
        .mesh;
    let found = found(&union);
    assert_eq!(round_walls(&found).len(), 1);
    let concave: Vec<_> = found
        .edges
        .iter()
        .filter(|e| e.bend == Bend::Concave)
        .collect();
    assert_eq!(concave.len(), 1);
    assert!(matches!(concave[0].line, Line::Arc { radius, .. } if near(radius, 6.)));
}

#[test]
fn roundings_are_apart_from_the_walls_they_touch() {
    // A stadium: two flat walls that pass into two half cylinders.
    let ends = [-10., 10.].map(|x| moved(cylinder(4., 5., 5., 32, false).unwrap(), [x, 0., 0.]));
    let bar = moved(cube([20., 10., 4.], false).unwrap(), [-10., -5., 0.]);
    let one = boolean(&bar, &ends[0], Operation::Union, &Options::default())
        .unwrap()
        .mesh;
    let slot = boolean(&one, &ends[1], Operation::Union, &Options::default())
        .unwrap()
        .mesh;
    let found = found(&slot);
    assert_eq!(found.faces.len(), 6);
    let walls = round_walls(&found);
    assert_eq!(walls.len(), 2);
    for (radius, length, sweep, inner) in walls {
        assert!(near(radius, 5.) && near(length, 4.) && near(sweep, 180.) && !inner);
    }
    assert_eq!(
        found
            .edges
            .iter()
            .filter(|e| e.bend == Bend::Smooth)
            .count(),
        4
    );
}

#[test]
fn a_slanted_cut_does_not_change_the_radius() {
    let rod = cylinder(30., 5., 5., 24, true).unwrap();
    let side = moved(cylinder(30., 3., 3., 20, true).unwrap(), [0., 0., 0.]);
    let turned = side.transform([
        [0., 0., 1., 0.],
        [0., 1., 0., 0.],
        [-1., 0., 0., 0.],
        [0., 0., 0., 1.],
    ]);
    let walls = round_walls(&found(&cut(&rod, &turned.unwrap())));
    assert_eq!(walls.len(), 2);
    assert!(near(walls[0].0, 5.) && !walls[0].3);
    assert!(near(walls[1].0, 3.) && walls[1].3);
}

#[test]
fn cones_and_balls_are_named() {
    let cone = found(&cylinder(10., 5., 2., 40, false).unwrap());
    let Shape::Cone {
        apex,
        half_angle_degrees,
        radii,
        inner,
        ..
    } = cone.faces[0].shape
    else {
        panic!("not a cone: {:?}", cone.faces[0].shape)
    };
    assert!(near(apex[2], 50. / 3.) && near(radii[0], 2.) && near(radii[1], 5.) && !inner);
    assert!(near(half_angle_degrees, 0.3_f64.atan().to_degrees()));
    let pointed = found(&cylinder(10., 5., 0., 40, false).unwrap());
    assert!(matches!(pointed.faces[0].shape, Shape::Cone { .. }));
    for n in [16, 24, 60] {
        let ball = found(&moved(sphere(7., n).unwrap(), [1., 2., 3.]));
        assert_eq!(ball.faces.len(), 1);
        let Shape::Sphere {
            center,
            radius,
            inner,
        } = ball.faces[0].shape
        else {
            panic!("not a ball: {n} {:?}", ball.faces[0].shape)
        };
        assert!(
            near(radius, 7.) && near(center[2], 3.) && !inner,
            "{n} {radius} {center:?}"
        );
    }
}

#[test]
fn an_elliptic_wall_is_only_curved() {
    let rod = cylinder(10., 5., 5., 48, false).unwrap();
    let flat = rod.transform([
        [1.2, 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ]);
    let found = found(&flat.unwrap());
    assert_eq!(found.faces.len(), 3);
    assert!(found.faces.iter().any(|f| f.shape == Shape::Curved));
}

#[test]
fn positions_rounded_to_32_bits_give_the_same_faces() {
    let plate = moved(cube([400., 40., 5.], true).unwrap(), [1000., 0., 0.]);
    let hole = moved(cylinder(20., 0.5, 0.5, 48, true).unwrap(), [1100., 7., 0.]);
    let mut mesh = cut(&plate, &hole);
    for value in &mut mesh.positions {
        *value = f64::from(*value as f32);
    }
    let found = found(&mesh);
    assert_eq!(found.faces.len(), 7);
    assert!(near(round_walls(&found)[0].0, 0.5));
}
