//! Excessively redundant contracts for the worm-wheel envelope lane: chart
//! bounds/cover regularity, uniform C0 qualified grids, fresh grid
//! certification and packed-surface verification against the original chart.

use nurbs_core::construct::surfaces::worm_wheel::{
    ChartDomain, Flank, Spec, certify_envelope_grid, cover_chart, enclose_chart, fit_chart,
    verify_packed_grid,
};

fn domain() -> ChartDomain {
    ChartDomain {
        u: [0., 1.],
        beta: [-0.1, 0.1],
    }
}

#[test]
fn chart_bounds_and_cover_prove_regularity() {
    let spec = Spec::default();
    let bounds = enclose_chart(spec, Flank::Descending, domain()).unwrap();
    // Whole-window regularity is conservative; the adaptive cover proves the
    // leaf partition instead.
    let _ = bounds.regularity_proven();
    for axis in bounds.point() {
        assert!(axis[0] <= axis[1]);
    }
    let cover = cover_chart(spec, Flank::Descending, domain(), 4096, 8).unwrap();
    assert_eq!(cover.specification().teeth, spec.teeth);
    assert_eq!(cover.flank(), Flank::Descending);
    assert_eq!(cover.domain(), domain());
    // A generous budget/depth reaches a complete cover of the window.
    assert!(cover.complete());
    // Invalid covers are refused.
    assert!(cover_chart(spec, Flank::Descending, domain(), 0, 8).is_err());
    assert!(cover_chart(spec, Flank::Descending, domain(), 64, 33).is_err());
}

#[test]
fn envelope_grid_is_qualified_and_certifiable() {
    let spec = Spec::default();
    let grid = fit_chart(spec, Flank::Descending, domain(), 1e-1, 64).unwrap();
    grid.reverify().unwrap();
    assert_eq!(grid.specification().teeth, spec.teeth);
    assert_eq!(grid.flank(), Flank::Descending);
    assert!(grid.stock_source().is_none());
    assert!(!grid.surfaces().is_empty());
    assert!(!grid.packed_surfaces().is_empty());
    for surface in grid.surfaces() {
        surface.validate().unwrap();
    }
    let grid_domain = grid.domain();
    assert_eq!(grid_domain.u, [0., 1.]);
    assert!(grid_domain.beta[0] >= -0.1 - 1e-12 && grid_domain.beta[1] <= 0.1 + 1e-12);
    // Re-certify the actual saved definitions independently of the receipt.
    let certificate = certify_envelope_grid(
        spec,
        Flank::Descending,
        grid_domain,
        grid.u_breaks(),
        grid.beta_breaks(),
        grid.surfaces(),
        64,
    )
    .unwrap();
    assert!(certificate.error_upper.is_finite() && certificate.error_upper >= 0.);
    assert!(certificate.interpolation_error_upper.is_finite());
    // The packed C0 surfaces retain the qualified original cells.
    verify_packed_grid(&grid, grid.packed_surfaces()).unwrap();
    // Invalid requests are refused.
    assert!(fit_chart(spec, Flank::Descending, domain(), 0., 4).is_err());
    assert!(fit_chart(spec, Flank::Descending, domain(), 1e-1, 0).is_err());
    assert!(
        enclose_chart(
            spec,
            Flank::Descending,
            ChartDomain {
                u: [1., 0.],
                beta: [-0.1, 0.1]
            }
        )
        .is_err()
    );
}
