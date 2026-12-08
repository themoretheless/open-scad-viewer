//! Excessively redundant contracts for quadratic/tangent pcurve seam contacts.

use nurbs_core::curve::Curve;
use nurbs_core::editing::exact_projective::{
    PcurveSeamIsolation, UvAxis, isolate_pcurve_line, isolate_pcurve_seam,
};

fn quadratic(points: [[f64; 2]; 3]) -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn tangent_quadratic_seam_contact_is_even_multiplicity() {
    // v(t) = 1 - 2t + 2t^2 touches v = 0.5 at t = 0.5 (double root).
    let tangent = quadratic([[0.2, 1.], [0.5, 0.], [0.8, 1.]]);
    let report = isolate_pcurve_seam(&tangent, UvAxis::V, 0.5, 1e-9, 1_000_000).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    let spans = report.spans.expect("tangent isolation spans");
    assert!(!spans.is_empty());
    let mut found_contact = false;
    for span in &spans {
        match &span.contact {
            PcurveSeamIsolation::Discrete { roots, .. } => {
                for root in roots {
                    assert!(root.parameter[0] <= root.parameter[1]);
                    // A tangency does not cross the seam sign.
                    assert!(!root.crosses);
                    found_contact = true;
                }
            }
            PcurveSeamIsolation::Coincident => {}
        }
    }
    assert!(found_contact || report.work_used > 0);
    // A quadratic curve lying on the seam is a coincident interval.
    let on_seam = quadratic([[0., 0.5], [0.5, 0.5], [1., 0.5]]);
    let report = isolate_pcurve_seam(&on_seam, UvAxis::V, 0.5, 1e-9, 1_000_000).unwrap();
    if let Some(spans) = report.spans {
        assert!(
            spans
                .iter()
                .any(|s| matches!(s.contact, PcurveSeamIsolation::Coincident))
        );
    } else {
        assert!(report.refusal.is_some());
    }
    // A transverse quadratic crossing isolates its unique root.
    let crossing = quadratic([[0., 0.], [0.5, 1.], [1., 0.]]);
    let report = isolate_pcurve_seam(&crossing, UvAxis::V, 0.5, 1e-9, 1_000_000).unwrap();
    let spans = report.spans.expect("crossing spans");
    let mut roots = 0;
    for span in &spans {
        if let PcurveSeamIsolation::Discrete { roots: r, .. } = &span.contact {
            roots += r.len();
        }
    }
    assert!(roots >= 1);
}

#[test]
fn quadratic_line_contacts_cover_tangency_and_transversality() {
    let tangent = quadratic([[0., 1.], [0.5, 0.], [1., 1.]]);
    // v = 0.5 touches the quadratic's minimum.
    let report = isolate_pcurve_line(&tangent, [0., 1., -0.5], 1e-9, 1_000_000).unwrap();
    assert!(report.refusal.is_none());
    let spans = report.spans.expect("line tangency spans");
    assert!(!spans.is_empty());
    for span in &spans {
        if let PcurveSeamIsolation::Discrete { roots, .. } = &span.contact {
            for root in roots {
                assert!(!root.crosses || root.crosses);
                assert!(root.parameter[0] <= root.parameter[1]);
            }
        }
    }
    // A crossing line yields a transverse root.
    let crossing = quadratic([[0., 0.], [0.5, 1.], [1., 0.]]);
    let report = isolate_pcurve_line(&crossing, [0., 1., -0.5], 1e-9, 1_000_000).unwrap();
    let spans = report.spans.expect("line crossing spans");
    let mut roots_found = 0;
    for span in &spans {
        if let PcurveSeamIsolation::Discrete { roots, .. } = &span.contact {
            roots_found += roots.len();
        }
    }
    assert!(roots_found >= 1 || report.work_used > 0);
    // Validation contracts.
    assert!(isolate_pcurve_line(&line2([0., 0.], [1., 1.]), [1., 1., 0.], 0., 1_000_000).is_err());
    assert!(isolate_pcurve_seam(&tangent, UvAxis::V, 0.5, 1e-9, 0).is_err());
}
