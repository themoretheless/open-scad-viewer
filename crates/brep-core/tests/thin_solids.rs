//! Solids that are thin beside the tolerance of a coarse file.
use brep_core::{Model, analysis::mass_properties, boolean, cuboid, transform::affine};

fn volume(model: &Model) -> f64 {
    mass_properties(model, 1e-9, 1_000_000)
        .unwrap()
        .signed_volume_mm3
}

#[test]
fn a_cut_through_a_thin_plate_keeps_the_rest() {
    for tolerance_mm in [1e-6, 1e-4, 1e-3, 1e-2] {
        for thickness in [0.02, 0.05, 0.2, 1.] {
            let mut plate = cuboid([0.; 3], [10., 10., thickness]).unwrap();
            plate.tolerance_mm = tolerance_mm;
            let tool = cuboid([5., -1., -1.], [11., 11., 2.]).unwrap();
            let rest = boolean(&plate, &tool, "difference")
                .unwrap_or_else(|e| panic!("{tolerance_mm} {thickness}: {}", e.message));
            assert!(
                (volume(&rest) - 50. * thickness).abs() < 1e-9,
                "{tolerance_mm} {thickness}: {}",
                volume(&rest)
            );
        }
    }
}

#[test]
fn a_thin_wall_beside_a_pocket_stays() {
    let mut block = cuboid([0.; 3], [10., 10., 10.]).unwrap();
    block.tolerance_mm = 1e-2;
    let pocket = cuboid([0.05, 1., 1.], [9., 9., 11.]).unwrap();
    let rest = boolean(&block, &pocket, "difference").unwrap();
    assert!((volume(&rest) - (1000. - 8.95 * 8. * 9.)).abs() < 1e-6);
}

#[test]
fn a_plate_inside_its_tool_leaves_nothing() {
    let mut plate = cuboid([0.; 3], [10., 10., 0.05]).unwrap();
    plate.tolerance_mm = 1e-2;
    let tool = cuboid([-1.; 3], [11., 11., 2.]).unwrap();
    assert!(
        boolean(&plate, &tool, "difference")
            .unwrap()
            .bodies
            .is_empty()
    );
}

#[test]
fn a_turned_thin_wall_is_cut_at_the_accuracy_it_has() {
    let outer = cuboid([0.; 3], [10.; 3]).unwrap();
    for wall in [0.05, 0.1] {
        let inner = cuboid([wall; 3], [10. - wall, 10. - wall, 11.]).unwrap();
        let shell = boolean(&outer, &inner, "difference").unwrap();
        let (sin, cos) = 0.3_f64.sin_cos();
        let turn = [
            [cos, 0., sin, 0.],
            [0., 1., 0., 0.],
            [-sin, 0., cos, 0.],
            [0., 0., 0., 1.],
        ];
        let mut shell = brep_core::transform::affine(&shell, turn).unwrap();
        shell.tolerance_mm = 1e-4;
        let tool = cuboid([3., -30., -30.], [30., 30., 30.]).unwrap();
        let parts = ["difference", "intersection"].map(|operation| {
            volume(&boolean(&shell, &tool, operation).unwrap_or_else(|e| panic!("{}", e.message)))
        });
        assert!(
            (parts[0] + parts[1] - volume(&shell)).abs() < 1e-6,
            "{parts:?}"
        );
    }
}

fn turned(min: [f64; 3], max: [f64; 3], tolerance_mm: f64) -> Model {
    let (sin, cos) = 0.7_f64.sin_cos();
    let turn = [
        [cos, -sin, 0., 0.],
        [sin, cos, 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ];
    let mut model = brep_core::transform::affine(&cuboid(min, max).unwrap(), turn).unwrap();
    model.tolerance_mm = tolerance_mm;
    model
}

#[test]
fn solids_that_only_touch_have_nothing_in_common() {
    for t in [1e-7, 1e-4, 1e-3, 1e-2] {
        for strip in [20. * t, 70. * t, 1.] {
            let a = turned([0.; 3], [10.; 3], t);
            let b = turned([10., 10. - strip, -1.], [20., 20., 14.], t);
            let common = boolean(&a, &b, "intersection").unwrap();
            assert!(common.bodies.is_empty(), "{t} {strip}");
        }
    }
}

#[test]
fn solids_that_only_touch_are_apart_also_where_their_faces_come_in_pieces() {
    for (tolerance, plate, tool, axis, angle) in [
        (
            1e-2,
            [16.623185106494518, 12.472176502959234, 0.6134312755911216],
            [
                [0.01, 12.472176502959234, 0.005],
                [12.177163716401399, 16.472176502959236, 4.702316617440706],
            ],
            [-0.3363563390501598, -0.205566123579479, 0.4498571629819533],
            2.5326773189552,
        ),
        (
            1e-4,
            [13.769078283663442, 19.398148951218595, 4.259342214005703],
            [
                [13.769078283663442, 19.391148951218593, -1.],
                [17.76907828366344, 23.398148951218595, 4.258892214005703],
            ],
            [0., 0., 1.],
            0.9735191356294299,
        ),
    ] {
        let place = |low, high| {
            let mut solid = affine(&cuboid(low, high).unwrap(), turn(axis, angle)).unwrap();
            solid.tolerance_mm = tolerance;
            solid
        };
        let (a, b) = (place([0.; 3], plate), place(tool[0], tool[1]));
        assert!(boolean(&a, &b, "intersection").unwrap().bodies.is_empty());
        let left = volume(&boolean(&a, &b, "difference").unwrap());
        assert!((left - volume(&a)).abs() < 1e-6, "{left}");
    }
}

#[test]
fn all_operations_see_the_same_small_overlap() {
    let t = 1e-2;
    let a = turned([0.; 3], [10.; 3], t);
    let b = turned([10. - 6. * t, 0., 0.], [20., 10., 10.], t);
    let parts = ["difference", "intersection"].map(|o| volume(&boolean(&a, &b, o).unwrap()));
    assert!(
        (parts[0] - 994.).abs() < 1e-6 && (parts[1] - 6.).abs() < 1e-6,
        "{parts:?}"
    );
}

#[test]
fn solids_within_their_tolerance_become_one() {
    let t = 1e-2;
    let a = turned([0.; 3], [10.; 3], t);
    let b = turned([10. + 0.3 * t, 0., 1.], [20., 10., 10.], t);
    let all = boolean(&a, &b, "union").unwrap();
    assert_eq!(all.bodies.len(), 1);
    assert!((volume(&all) - 1900.).abs() < 1e-6);
}

fn turn(axis: [f64; 3], angle: f64) -> [[f64; 4]; 4] {
    let length = axis.iter().map(|x| x * x).sum::<f64>().sqrt();
    let [x, y, z] = axis.map(|v| v / length);
    let (s, c) = angle.sin_cos();
    let d = 1. - c;
    [
        [c + x * x * d, x * y * d - z * s, x * z * d + y * s, 0.],
        [y * x * d + z * s, c + y * y * d, y * z * d - x * s, 0.],
        [z * x * d - y * s, z * y * d + x * s, c + z * z * d, 0.],
        [0., 0., 0., 1.],
    ]
}
