//! Materialize authored edge and UV intervals for the native STEP writer.
use super::{Model, Result};
use std::borrow::Cow;

pub(super) fn exchange_model(source: &Model) -> Result<Cow<'_, Model>> {
    if !source
        .loops
        .iter()
        .flat_map(|wire| &wire.coedges)
        .any(|c| c.edge_interval().is_some())
    {
        return Ok(Cow::Borrowed(source));
    }
    let mut work = 1_000_000;
    let exchange = brep_core::closed_solid::exact_active_edge_restrictions(source, &mut work)?;
    exchange.validate_continuous(100_000)?;
    Ok(Cow::Owned(exchange))
}

#[cfg(test)]
mod tests {
    use super::*;
    use brep_core::Coedge;
    use nurbs_core::curve::Curve;

    #[test]
    fn step_v9_uses_active_carrier_and_independent_uv_intervals() {
        let mut source = brep_core::cuboid([0.; 3], [4.; 3]).unwrap();
        let edge = 0;
        let original = source.edges[edge].curve.clone();
        let a = &original.control_points[0];
        let b = &original.control_points[1];
        let extend = |t: f64| a.iter().zip(b).map(|(a, b)| a + t * (b - a)).collect();
        source.edges[edge].curve = Curve::from_polyline(vec![extend(-0.5), extend(1.5)]).unwrap();
        for coedge in source.loops.iter_mut().flat_map(|wire| &mut wire.coedges) {
            if coedge.edge != edge {
                continue;
            }
            let pcurve = coedge.pcurve.reverse().unwrap();
            let [start, end] = pcurve.domain();
            *coedge = Coedge::new(edge, coedge.reversed, pcurve)
                .with_edge_interval(brep_topology::CoedgeTrim {
                    curve_parameter: [0.25, 0.75],
                    pcurve_parameter: [end, start],
                    periodic_lift: [[0; 2]; 2],
                })
                .unwrap();
        }
        let before = source.clone();
        let prepared = exchange_model(&source).unwrap();
        assert_eq!(prepared.edges[edge].curve.domain(), [0.25, 0.75]);
        assert_eq!(
            prepared.edges[edge].curve.control_points,
            original.control_points
        );
        assert_eq!(prepared.1, source.1);
        assert!(
            prepared
                .loops
                .iter()
                .flat_map(|wire| &wire.coedges)
                .all(|c| c.trim().is_none())
        );
        let (step, _, _) = super::super::export_step_v9(&source).unwrap();
        let (restored, _, _) = crate::import_step_v9(&step).unwrap();
        assert_eq!(restored.faces.len(), source.faces.len());
        assert_eq!(restored.edges.len(), source.edges.len());
        assert_eq!(restored.bodies.len(), 1);
        assert!(restored.shells[0].closed);
        assert_eq!(source, before);
    }

    fn close_endpoint_fixture(origin: f64) -> Model {
        let mut source = brep_core::cuboid([origin; 3], [origin + 4.; 3]).unwrap();
        let original = source.edges[0].curve.clone();
        let extend = |t: f64| original.control_points[0].iter().zip(&original.control_points[1])
            .map(|(a, b)| a + t * (b - a)).collect();
        source.edges[0].curve = Curve::from_polyline(vec![extend(-0.25), extend(2.25)]).unwrap();
        for c in source.loops.iter_mut().flat_map(|wire| &mut wire.coedges).filter(|c| c.edge == 0) {
            *c = c.clone().with_edge_interval(brep_topology::CoedgeTrim {
                curve_parameter: [0.1, 0.5],
                pcurve_parameter: c.pcurve.domain(),
                periodic_lift: [[0; 2]; 2],
            }).unwrap();
        }
        source.validate_active_edge_geometry().unwrap();
        source
    }

    #[test]
    fn exact_endpoint_residual_survives_export_preparation() {
        let source = close_endpoint_fixture(0.);
        let prepared = exchange_model(&source).unwrap();
        // For a length-ten carrier, -1 + 10 * binary64(0.1) is exactly 2^-54.
        assert!(prepared.edges[0].curve.control_points[0].contains(&2f64.powi(-54)));
        super::super::export_step_v9(&source).unwrap();
    }

    #[test]
    fn step_v9_refuses_a_rounded_restriction_even_with_close_endpoints() {
        // Translating the same geometry makes 4 + 2^-54 unrepresentable.
        let source = close_endpoint_fixture(4.);
        let error = super::super::export_step_v9(&source).err().unwrap();
        assert_eq!(error.code, "BREP_CLOSED_SOLID_UNPROVED");
        assert!(error.message.contains("represented exactly"), "{error:?}");
    }
}
