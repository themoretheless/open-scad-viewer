//! Excessively redundant contracts for direct algebraic CST construction and
//! source-formula section area/moment enclosures.

use nurbs_core::construct::curves::airfoil::{
    CstProfile, cst_algebraic, cst_section_moments, cst_section_properties,
};

fn profile() -> CstProfile {
    CstProfile {
        n1: 0.5,
        n2: 1.0,
        upper: vec![0.2, 0.15, 0.1],
        lower: vec![-0.2, -0.15, -0.1],
    }
}

#[test]
fn algebraic_cst_construction_is_enclosed() {
    let model = cst_algebraic(&profile(), 1.0, 1_000_000).unwrap();
    model.curve().validate().unwrap();
    assert_eq!(model.chord(), 1.0);
    assert!(model.max_error() >= 0.);
    assert!(model.work_used() > 0);
    assert!(model.parameter_power() >= 1);
    assert_eq!(model.source().upper, profile().upper);
    // Integer n1 admits the p=1 clock.
    let integer = cst_algebraic(
        &CstProfile {
            n1: 1.0,
            n2: 1.0,
            upper: vec![0.1, 0.05],
            lower: vec![-0.1, -0.05],
        },
        2.0,
        1_000_000,
    )
    .unwrap();
    integer.curve().validate().unwrap();
    assert_eq!(integer.parameter_power(), 1);
    // Validation contracts.
    assert!(cst_algebraic(&profile(), 0., 1_000_000).is_err());
    assert!(
        cst_algebraic(
            &CstProfile {
                n1: 0.,
                ..profile()
            },
            1.,
            1_000_000,
        )
        .is_err()
    );
    assert!(
        cst_algebraic(
            &CstProfile {
                upper: vec![],
                lower: vec![],
                ..profile()
            },
            1.,
            1_000_000,
        )
        .is_err()
    );
    assert!(cst_algebraic(&profile(), 1., 0).is_err());
}

#[test]
fn cst_section_properties_and_moments_are_bounded() {
    let model = cst_algebraic(&profile(), 1.0, 1_000_000).unwrap();
    let properties = cst_section_properties(&model, 1_000_000).unwrap();
    assert!(properties.area[0] <= properties.area[1]);
    assert!(properties.area[0] > 0.);
    for component in &properties.centroid {
        assert!(component[0] <= component[1]);
    }
    assert!(properties.work_used > 0);
    let moments = cst_section_moments(&model, 1_000_000).unwrap();
    for component in &moments.about_origin {
        assert!(component[0] <= component[1]);
    }
    for component in &moments.about_centroid {
        assert!(component[0] <= component[1]);
    }
    assert!(moments.work_used > 0);
    // Unordered thickness coefficients are refused conservatively.
    let unordered = cst_algebraic(
        &CstProfile {
            n1: 0.5,
            n2: 1.0,
            upper: vec![0.1, 0.05],
            lower: vec![0.2, 0.05],
        },
        1.0,
        1_000_000,
    )
    .unwrap();
    assert!(cst_section_properties(&unordered, 1_000_000).is_err());
    assert!(cst_section_moments(&unordered, 1_000_000).is_err());
    // Zero work is a typed error.
    assert!(cst_section_properties(&model, 0).is_err());
    assert!(cst_section_moments(&model, 0).is_err());
}
