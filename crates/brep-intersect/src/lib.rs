//! Retained analytic intersections and traced Booleans.
//!
//! These public paths remain available to existing clients. The geometry,
//! topology certificates and tests live together in `brep-core`, so native
//! callers and bridge dispatch share one implementation.
pub use brep_core::intersection::pairs::*;

#[cfg(test)]
mod tests {
    use super::*;
    use brep_core::analytic;

    #[test]
    fn public_pair_types_and_core_results_are_interchangeable() {
        let first = analytic::torus(3., 1.).unwrap();
        let second = analytic::sphere(3.).unwrap();
        let report: nurbs_intersect::Report<SphereTorusComponent> =
            intersect_sphere_torus(&second, &first, nurbs_intersect::Options::default()).unwrap();
        assert!(report.unresolved.is_empty());
        assert_eq!(report.components.len(), 2);
        assert!(
            report
                .components
                .iter()
                .all(|c| matches!(c, SphereTorusComponent::Circle { .. }))
        );
        let _: fn(
            &brep_core::Model,
            &brep_core::Model,
            &str,
        ) -> nurbs_core::Result<brep_core::Model> = sphere_torus_boolean;
    }
}
