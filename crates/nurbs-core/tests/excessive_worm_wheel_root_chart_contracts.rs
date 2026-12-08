//! Excessively redundant contracts for the worm-wheel root-contact chart and
//! its qualified quintic envelope grid.
//!
//! The nominally derived crest/cylinder chart must certify regularity on a
//! small beta window and its fitted grid must re-verify against the original
//! root source; invalid windows/part combinations are typed refusals.

use nurbs_core::construct::surfaces::worm_wheel::ChartDomain;
use nurbs_core::construct::surfaces::worm_wheel::{
    Flank, RootPart, Spec, fit_root_chart, root_chart,
};

#[test]
fn root_chart_certifies_and_fits_a_qualified_grid() {
    let spec = Spec::default();
    let beta = [-0.1, 0.1];
    let root = root_chart(spec, RootPart::CrestCylinder, beta).unwrap();
    assert_eq!(root.specification().teeth, spec.teeth);
    assert_eq!(root.part(), RootPart::CrestCylinder);
    assert_eq!(root.domain(), ChartDomain { u: [0., 1.], beta });
    root.reverify().unwrap();
    let bounds = root.position_bounds(root.domain()).unwrap();
    for axis in bounds {
        assert!(axis[0] <= axis[1]);
    }
    // A fitted grid retains the original chart and re-verifies from source.
    let grid = fit_root_chart(&root, 1e-2, 4).unwrap();
    grid.reverify().unwrap();
    assert!(!grid.surfaces().is_empty());
    assert!(!grid.packed_surfaces().is_empty());
    let domain = grid.domain();
    assert_eq!(domain.u, [0., 1.]);
    assert!(domain.beta[0] <= domain.beta[1]);
    assert!(domain.beta[0] >= beta[0] - 1e-12 && domain.beta[1] <= beta[1] + 1e-12);
    for surface in grid.surfaces() {
        surface.validate().unwrap();
    }
    assert!(!grid.u_breaks().is_empty() && !grid.beta_breaks().is_empty());
    let certificate = grid.certificate();
    assert!(certificate.error_upper.is_finite() && certificate.error_upper >= 0.);
    // The same construction works for the descending crest edge.
    let edge = root_chart(spec, RootPart::CrestEdge(Flank::Descending), [-0.05, 0.05]).unwrap();
    edge.reverify().unwrap();
    // Invalid windows and tolerances are refused.
    assert!(root_chart(spec, RootPart::CrestCylinder, [0.1, -0.1]).is_err());
    let root = root_chart(spec, RootPart::CrestCylinder, beta).unwrap();
    assert!(fit_root_chart(&root, 0., 4).is_err());
    assert!(fit_root_chart(&root, 1e-2, 0).is_err());
}
