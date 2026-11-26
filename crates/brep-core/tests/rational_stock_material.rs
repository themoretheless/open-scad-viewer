//! Check material against the complete opposing body (including its lower cap).
use brep_core::{Model, closed_solid};
use num_rational::BigRational as Q;
#[path = "support/closed_solid_policy.rs"]
mod admission;

#[test]
fn crossing_the_three_rational_stock_branches_changes_material_parity() {
    let source: Model =
        value_codec::from_str(include_str!("fixtures/rational-stock-rim/face.json")).unwrap();
    let stock: Model =
        value_codec::from_str(include_str!("fixtures/rational-stock-rim/stock.json")).unwrap();
    let solid = closed_solid::qualify(stock, admission::policy())
        .unwrap()
        .into_solid()
        .unwrap();
    for (numerator, inside) in [(1, true), (3, false), (5, true), (7, false)] {
        let uv = [
            Q::new(numerator.into(), 8.into()),
            Q::new(1.into(), 2.into()),
        ];
        let result = solid
            .classify_face_witness(&source, 0, &uv, &[[0., 0., 1.]], Default::default(), 1e-8)
            .unwrap();
        assert_eq!(result, Some(inside), "u={numerator}/8");
    }
}
