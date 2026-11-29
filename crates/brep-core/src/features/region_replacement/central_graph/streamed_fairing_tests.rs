#[test]
fn streamed_rows_retain_physical_column_scale_and_pivot_order() {
    // Minimize (2x-2)^2+y^2+(x-y)^2: x=8/9, y=4/9.
    let result = super::least_squares(
        vec![vec![2., 0.], vec![0., 1.]],
        vec![2., 0.],
        &[vec![(0, 1.), (1, -1.)]],
    )
    .unwrap();
    assert!(
        (result[0] - 8. / 9.).abs() < 1e-12 && (result[1] - 4. / 9.).abs() < 1e-12,
        "{result:?}"
    );
}
