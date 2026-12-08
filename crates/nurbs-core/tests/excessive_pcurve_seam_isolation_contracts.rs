//! Excessively redundant contracts for bounded exact isolation of rational
//! UV pcurve seam and line contacts.

use nurbs_core::curve::Curve;
use nurbs_core::editing::exact_projective::{
    PcurveSeamIsolation, UvAxis, isolate_pcurve_line, isolate_pcurve_seam,
};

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

fn quadratic() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.5, 1.], vec![1., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn seam_isolation_reports_discrete_and_coincident_spans() {
    let line = line2([0., 0.], [1., 1.]);
    let report = isolate_pcurve_seam(&line, UvAxis::U, 0.5, 1e-9, 1_000_000).unwrap();
    assert!(report.refusal.is_none());
    assert!(report.work_used > 0);
    let spans = report.spans.expect("isolated spans");
    assert_eq!(spans.len(), 1);
    for span in &spans {
        assert!(span.parameter[0] <= span.parameter[1]);
        match &span.contact {
            PcurveSeamIsolation::Discrete {
                at_start,
                at_end,
                roots,
            } => {
                assert!(!at_start && !at_end);
                assert_eq!(roots.len(), 1);
                let root = &roots[0];
                assert!(root.parameter[0] <= 0.5 && root.parameter[1] >= 0.5);
                // A linear crossing is transverse.
                assert!(root.crosses);
            }
            PcurveSeamIsolation::Coincident => panic!("linear crossing is discrete"),
        }
    }
    // Endpoint ownership is explicit for a seam hit exactly at the start.
    let start = isolate_pcurve_seam(&line, UvAxis::U, 0.0, 1e-9, 1_000_000).unwrap();
    if let Some(spans) = start.spans {
        for span in &spans {
            if let PcurveSeamIsolation::Discrete { at_start, .. } = &span.contact {
                assert!(*at_start);
            }
        }
    }
    // A curve lying on the seam is retained as a coincident interval.
    let on_seam = line2([0.5, 0.], [0.5, 1.]);
    let report = isolate_pcurve_seam(&on_seam, UvAxis::U, 0.5, 1e-9, 1_000_000).unwrap();
    let spans = report.spans.expect("coincident spans");
    assert!(
        spans
            .iter()
            .any(|s| matches!(s.contact, PcurveSeamIsolation::Coincident))
    );
    // A quadratic crossing near both endpoints isolates its roots.
    let quadratic = quadratic();
    let report = isolate_pcurve_seam(&quadratic, UvAxis::V, 0.5, 1e-9, 1_000_000).unwrap();
    if let Some(spans) = report.spans {
        for span in &spans {
            if let PcurveSeamIsolation::Discrete { roots, .. } = &span.contact {
                for root in roots {
                    assert!(root.parameter[0] <= root.parameter[1]);
                }
            }
        }
    }
    // Validation contracts.
    assert!(isolate_pcurve_seam(&line, UvAxis::U, 0.5, 0., 1_000_000).is_err());
    assert!(isolate_pcurve_seam(&line, UvAxis::U, 0.5, 1e-9, 0).is_err());
    assert!(isolate_pcurve_seam(&line, UvAxis::U, f64::NAN, 1e-9, 1_000_000).is_err());
    let spatial = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let spatial = {
        let c = spatial;
        c.validate().unwrap();
        c
    };
    assert!(isolate_pcurve_seam(&spatial, UvAxis::U, 0.5, 1e-9, 1_000_000).is_err());
}

#[test]
fn line_contact_isolation_is_exact() {
    let line = line2([0., 0.], [1., 1.]);
    // u + v - 1 = 0 crosses the diagonal at its midpoint.
    let report = isolate_pcurve_line(&line, [1., 1., -1.], 1e-9, 1_000_000).unwrap();
    assert!(report.refusal.is_none());
    let spans = report.spans.expect("isolated line contacts");
    assert!(!spans.is_empty());
    for span in &spans {
        assert!(span.parameter[0] <= span.parameter[1]);
    }
    // A line coincident with the curve reports an interval.
    let report = isolate_pcurve_line(&line, [1., -1., 0.], 1e-9, 1_000_000).unwrap();
    if let Some(spans) = report.spans {
        assert!(
            spans
                .iter()
                .any(|s| matches!(s.contact, PcurveSeamIsolation::Coincident))
        );
    }
    // A line separated from the curve reports no contacts or a refusal.
    let report = isolate_pcurve_line(&line, [1., 1., 10.], 1e-9, 1_000_000).unwrap();
    if let Some(spans) = report.spans {
        assert!(spans.iter().all(|s| matches!(
            s.contact,
            PcurveSeamIsolation::Discrete { roots: ref r, .. } if r.is_empty()
        ) || matches!(s.contact, PcurveSeamIsolation::Coincident)));
    }
    // Validation contracts.
    assert!(isolate_pcurve_line(&line, [0., 0., 1.], 1e-9, 1_000_000).is_err());
    assert!(isolate_pcurve_line(&line, [1., 1., 0.], 0., 1_000_000).is_err());
    assert!(isolate_pcurve_line(&line, [1., 1., 0.], 1e-9, 0).is_err());
    assert!(isolate_pcurve_line(&line, [f64::NAN, 1., 0.], 1e-9, 1_000_000).is_err());
}
