use super::*;
#[test]
fn unresolved_fitting_mode_does_not_create_enormous_physical_poles() {
    let x = least_squares_metric(
        vec![vec![1., 1e-15], vec![0., 1e-30]],
        vec![1., 1e-15],
        &[],
        &[(vec![1., 1e-15], 1.)],
        true,
    )
    .unwrap();
    assert!((x[0] - 1.).abs() < 1e-10 && x[1].abs() < 1e-10, "{x:?}");
}
