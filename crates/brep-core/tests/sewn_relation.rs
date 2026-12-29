//! Where bodies lie whose edges follow their faces within a tolerance only.
use brep_core::sewn_relation::{Limits, Report, relate};
use brep_core::{Model, boolean, cuboid, cylinder, shell_distance, transform::affine};

type V3 = [f64; 3];

const LIMITS: Limits = Limits {
    cells: 1_000_000,
    domain_cells: 8_000_000,
};

fn at(m: &Model, d: V3) -> Model {
    let row = |i: usize| std::array::from_fn(|k| if k == 3 { d[i] } else { f64::from(i == k) });
    affine(m, [row(0), row(1), row(2), [0., 0., 0., 1.]]).unwrap()
}

/// A plate with a hole whose cylinder is off its edges, as an import leaves it.
fn worn_plate() -> Model {
    let plate = cuboid([0.; 3], [30., 20., 6.]).unwrap();
    let hole = at(&cylinder(4., 10.).unwrap(), [15., 10., -2.]);
    let mut m = boolean(&plate, &hole, "difference").unwrap();
    m.tolerance_mm = 1e-3;
    for f in m.faces.iter_mut().filter(|f| f.surface.degree_u > 1) {
        for p in f.surface.control_points.iter_mut().flatten() {
            p[0] += 5e-4;
        }
    }
    m
}

fn relation(a: &Model, b: &Model) -> Report {
    let apart = shell_distance::distance(a, b, 1e-3, 1e-7, 100_000, 1_000_000).unwrap();
    relate(a, b, apart.lower_bound_mm, LIMITS).unwrap()
}

#[test]
fn bodies_with_open_seams_are_apart_inside_or_overlapping() {
    let plate = worn_plate();
    let reach = 4e-3;
    let pin = at(&cylinder(2., 20.).unwrap(), [15., 10., -7.]);
    let inside = cuboid([2., 2., 2.], [4., 4., 4.]).unwrap();
    let around = cuboid([-9.; 3], [40.; 3]).unwrap();
    let corner = cuboid([25., 15., 3.], [50., 40., 30.]).unwrap();
    let thick = at(&cylinder(5., 20.).unwrap(), [15., 10., -7.]);
    for (other, overlap) in [
        (&pin, false),
        (&inside, true),
        (&around, true),
        (&corner, true),
        (&thick, true),
    ] {
        for r in [relation(&plate, other), relation(other, &plate)] {
            assert_eq!(r.overlap, Some(overlap));
            assert!(r.reach_mm.unwrap().contains(&reach));
        }
    }
    // The point that proves the overlap lies in both bodies.
    let inner = relation(&plate, &corner).inner.unwrap();
    assert!((0..3).all(|k| inner.point[k] <= [30., 20., 6.][k] + 1e-9));
    assert!((0..3).all(|k| inner.point[k] >= [25., 15., 3.][k] - 1e-9));
}

#[test]
fn touching_bodies_stay_undecided() {
    let plate = worn_plate();
    let on_top = cuboid([2., 2., 6.], [8., 8., 9.]).unwrap();
    let r = relation(&plate, &on_top);
    assert_eq!((r.overlap, r.inner), (None, None));
}

#[test]
fn edges_off_the_faces_widen_the_gap_or_give_no_answer() {
    let mut plate = worn_plate();
    let far = cuboid([50.; 3], [60.; 3]).unwrap();
    // The hole is 0.0005 mm off its edges, more than this tolerance.
    plate.tolerance_mm = 1e-5;
    let r = relate(&plate, &far, 20., LIMITS).unwrap();
    assert_eq!(r.overlap, Some(false));
    assert_eq!(r.reach_mm.unwrap()[0], 4e-3);
    for f in plate.faces.iter_mut().filter(|f| f.surface.degree_u > 1) {
        for p in f.surface.control_points.iter_mut().flatten() {
            p[0] += 0.1;
        }
    }
    let r = relate(&plate, &far, 20., LIMITS).unwrap();
    assert_eq!((r.overlap, r.reach_mm), (None, None));
}

#[test]
fn the_solid_distance_brings_the_answer_for_sewn_bodies() {
    use brep_core::{boundary_embedding, face_contacts, solid_distance, volume_validity};
    let limits = solid_distance::Limits {
        validity: volume_validity::Limits {
            boundary: boundary_embedding::Limits {
                exact_work: 1_000_000,
                trim_pairs: 10_000,
                trim_cells: 100_000,
                trim_domain_cells: 1_000_000,
                spans: 1000,
                contacts: face_contacts::Limits {
                    pairs: 10_000,
                    cells: 100_000,
                    domain_cells: 1_000_000,
                    cells_per_pair: 1000,
                    domain_cells_per_pair: 10_000,
                },
            },
            nesting_pairs: 100,
            nesting_cells: 100_000,
            nesting_domain_cells: 1_000_000,
            orientation_cells: 100_000,
            orientation_domain_cells: 1_000_000,
            orientation_spans: 100,
        },
        pairs: 100,
        contact_pairs: 1000,
        cells: 100_000,
        domain_cells: 1_000_000,
    };
    let plate = worn_plate();
    let beside = cuboid([33., 0., 0.], [40., 20., 6.]).unwrap();
    let r = solid_distance::distance(&plate, &beside, 1e-3, 1e-7, limits).unwrap();
    assert_eq!((r.reason, r.converged), ("volume-validity-unproven", false));
    let sewn = r.sewn.unwrap();
    assert_eq!(sewn.overlap, Some(false));
    let [low, high] = sewn.distance_interval_mm;
    assert!(low <= 3. && 3. <= high && high - low <= 1e-3);
    // Exact bodies need no such answer.
    let block = cuboid([0.; 3], [30., 20., 6.]).unwrap();
    let r = solid_distance::distance(&block, &beside, 1e-3, 1e-7, limits).unwrap();
    assert!(r.converged && r.sewn.is_none());
}
