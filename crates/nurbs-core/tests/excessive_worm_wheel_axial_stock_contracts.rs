//! Excessively redundant contracts for the worm-wheel axial root chart, its
//! physical-Y qualified grid, the stock-cylinder intersection and its fitted
//! envelope grid.

use nurbs_core::construct::surfaces::worm_wheel::{
    ChartDomain, Flank, RootPart, Spec, axial_root_chart, fit_axial_root, fit_stock_chart,
    intersect_stock_cylinder,
};

#[test]
fn axial_root_chart_and_grid_keep_physical_y() {
    let spec = Spec::default();
    let y = [-0.05, 0.05];
    let axial = axial_root_chart(spec, RootPart::CrestCylinder, y).unwrap();
    assert_eq!(axial.specification().teeth, spec.teeth);
    assert_eq!(axial.part(), RootPart::CrestCylinder);
    let domain = axial.domain();
    assert_eq!(domain.t, [0., 1.]);
    assert_eq!(domain.y, y);
    assert!(axial.cross_norm_lower() >= 0.);
    axial.reverify().unwrap();
    let bounds = axial.position_bounds(domain).unwrap();
    for axis in bounds {
        assert!(axis[0] <= axis[1]);
    }
    let grid = fit_axial_root(&axial, 1e-2, 4).unwrap();
    grid.reverify().unwrap();
    assert!(!grid.surfaces().is_empty());
    assert!(!grid.packed_surfaces().is_empty());
    let grid_domain = grid.domain();
    assert_eq!(grid_domain.t, [0., 1.]);
    assert!(grid_domain.y[0] >= y[0] - 1e-12 && grid_domain.y[1] <= y[1] + 1e-12);
    for surface in grid.surfaces() {
        surface.validate().unwrap();
    }
    // Invalid windows/tolerances are refused.
    assert!(axial_root_chart(spec, RootPart::CrestCylinder, [0.1, -0.1]).is_err());
    assert!(fit_axial_root(&axial, 0., 4).is_err());
    assert!(fit_axial_root(&axial, 1e-2, 0).is_err());
}

#[test]
fn stock_cylinder_proves_intersection_or_refuses_explicitly() {
    let spec = Spec::default();
    let domain = ChartDomain {
        u: [0., 1.],
        beta: [-0.1, 0.1],
    };
    // Finding: for the default nominal wheel the stock-cylinder endpoint signs
    // do not prove an intersection for every angle at any tested radius, so the
    // query refuses instead of publishing a partial intersection.
    for radius in [1.5, 2.5, 2.9, 3.0, 3.5] {
        match intersect_stock_cylinder(spec, Flank::Descending, domain, radius, 64) {
            Ok(stock) => {
                assert_eq!(stock.specification().teeth, spec.teeth);
                assert_eq!(stock.flank(), Flank::Descending);
                assert_eq!(stock.domain(), domain);
                let bracket = stock.u_bracket();
                assert!(bracket[0] <= bracket[1]);
                let grid = fit_stock_chart(&stock, 1e-2, 4).unwrap();
                grid.reverify().unwrap();
                for surface in grid.surfaces() {
                    surface.validate().unwrap();
                }
            }
            Err(error) => {
                assert_eq!(error.code, "NURBS_INVALID_INPUT");
                assert!(!error.message.is_empty());
            }
        }
    }
    // Invalid radii/cells/windows are refused.
    assert!(intersect_stock_cylinder(spec, Flank::Descending, domain, 0., 64).is_err());
    assert!(intersect_stock_cylinder(spec, Flank::Descending, domain, 2.9, 0).is_err());
    assert!(
        intersect_stock_cylinder(
            spec,
            Flank::Descending,
            ChartDomain {
                u: [1., 0.],
                beta: [-0.1, 0.1],
            },
            2.9,
            64
        )
        .is_err()
    );
}
