#![cfg(feature = "codec")]
use brep_core::{
    cuboid,
    feature_ops::{
        full_round_curved::admitted::history::{Budget, History, codec},
        full_round_exact,
    },
};
fn source() -> History {
    let m = cuboid([0.; 3], [4., 8., 6.]).unwrap();
    let budget = Budget::default();
    let mut h = History::new(
        full_round_exact(&m, [5, 4, 3], budget.material).unwrap(),
        budget,
    )
    .unwrap();
    h.reselect([3, 2, 5].map(|i| m.1.faces[i])).unwrap();
    h.undo().unwrap();
    h
}
#[test]
fn all_revisions_follow_a_translated_clockwise_rotation() {
    let h = source();
    let m = [
        [0., 1., 0., 10.],
        [-1., 0., 0., 3.],
        [0., 0., 1., 7.],
        [0., 0., 0., 1.],
    ];
    let mut placed = h.placed(m).unwrap();
    assert_eq!(placed.cursor(), 0);
    assert_eq!(placed.selected_source_ids(), h.selected_source_ids());
    assert_eq!(placed.current().source().vertices[0].point, [10., 3., 7.]);
    assert_eq!(placed.current().source().vertices[2].point, [18., -1., 7.]);
    let copy = codec::restore(&codec::export(&placed).unwrap(), Budget::default()).unwrap();
    assert_eq!(copy.revisions().len(), 2);
    placed.redo().unwrap();
    let expected = [3, 2, 5].map(|i| h.current().source().1.faces[i]);
    assert_eq!(placed.selected_source_ids(), expected);
    assert_eq!(placed.current().source(), copy.current().source());
    assert_eq!(h.current().source().vertices[0].point, [0.; 3]);
}
#[test]
fn nonuniform_scale_and_invalid_last_row_do_not_relabel_an_ellipse_as_a_round() {
    let h = source();
    let mut m = [
        [1., 0., 0., 0.],
        [0., 2., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ];
    let old = codec::export(&h).unwrap();
    assert!(h.placed(m).is_err());
    m[1][1] = 1.;
    m[3][2] = 0.5;
    assert!(h.placed(m).is_err());
    assert_eq!(codec::export(&h).unwrap(), old);
}
