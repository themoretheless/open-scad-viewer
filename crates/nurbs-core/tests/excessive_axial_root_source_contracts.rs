//! Excessively redundant contracts for original axial root charts and their
//! tooth-period source instances.

use nurbs_core::construct::surfaces::worm_wheel::{
    AxialSource, Flank, RootPart, Spec, axial_instance, axial_root_chart,
};

fn try_chart(
    part: RootPart,
) -> Option<nurbs_core::construct::surfaces::worm_wheel::AxialRootChart> {
    match axial_root_chart(Spec::default(), part, [-0.5, 0.5]) {
        Ok(chart) => Some(chart),
        Err(_) => None,
    }
}

#[test]
fn axial_root_charts_and_instances_are_typed() {
    let mut certified = 0;
    for part in [
        RootPart::CrestCylinder,
        RootPart::CrestEdge(Flank::Descending),
        RootPart::CrestEdge(Flank::Ascending),
    ] {
        if let Some(chart) = try_chart(part) {
            certified += 1;
            chart.reverify().unwrap();
            let source = AxialSource::Root(chart);
            let _ = source.specification();
            let domain = source.domain();
            assert!(domain.t[0] <= domain.t[1] && domain.y[0] <= domain.y[1]);
            source.reverify().unwrap();
            let instance = axial_instance(&source, 0).unwrap();
            assert_eq!(instance.period(), 0);
            let instance_domain = instance.domain();
            assert!(instance_domain.t[0] <= instance_domain.t[1]);
            instance.reverify().unwrap();
            // Period must stay inside the original tooth count.
            assert!(axial_instance(&source, 40).is_err());
        }
    }
    assert!(certified >= 1);
}

#[test]
fn axial_root_chart_requests_validate_inputs() {
    // Out-of-range y windows and invalid periods remain typed.
    let wide = axial_root_chart(Spec::default(), RootPart::CrestCylinder, [-10., 10.]);
    assert!(wide.is_err());
    let finite = axial_root_chart(Spec::default(), RootPart::CrestCylinder, [-0.5, 0.5]);
    if let Ok(chart) = finite {
        let source = AxialSource::Root(chart);
        assert!(axial_instance(&source, 40).is_err());
        assert!(axial_instance(&source, 1000).is_err());
    }
}
