//! Excessively redundant contracts for ZA worm-wheel envelope contact roots:
//! principal-period simple roots, exclusion/unresolved statuses, replay from
//! the original nominal data and independent bracket verification.

use nurbs_core::construct::surfaces::worm_wheel::{
    Flank, Spec, Status, contacts, verify_contact_brackets,
};

#[test]
fn contacts_publish_replayable_certified_branches() {
    let spec = Spec::default();
    let mut certified = 0;
    for u in [0., 0.5, 1.] {
        for theta in [0., 1., 2.] {
            let report = contacts(spec, Flank::Descending, u, theta, 1e-6).unwrap();
            assert!(matches!(
                report.status(),
                Status::TwoSimpleRoots | Status::Excluded | Status::Unresolved
            ));
            report.reverify().unwrap();
            if report.status() == Status::Excluded || report.status() == Status::Unresolved {
                assert!(report.contacts().is_empty());
                assert!(report.reason().is_some());
                continue;
            }
            certified += 1;
            assert_eq!(report.contacts().len(), 2);
            let brackets: Vec<[f64; 2]> = report
                .contacts()
                .iter()
                .map(|contact| contact.contact_angle())
                .collect();
            assert!(brackets[0][1] < brackets[1][0]);
            for bracket in &brackets {
                assert!(bracket[0] < bracket[1]);
                assert!(bracket[0].is_finite() && bracket[1].is_finite());
            }
            // Independent interval sign/monotonicity proof of the same brackets.
            let verified =
                verify_contact_brackets(spec, Flank::Descending, u, theta, &brackets).unwrap();
            assert_eq!(verified.status(), Status::TwoSimpleRoots);
            assert_eq!(verified.contacts().len(), 2);
            verified.reverify().unwrap();
            for contact in verified.contacts() {
                assert!(contact.worm_rotation()[0] <= contact.worm_rotation()[1]);
                for axis in contact.wheel_point() {
                    assert!(axis[0] <= axis[1]);
                }
                assert!(contact.derivative()[0] <= contact.derivative()[1]);
            }
        }
    }
    assert!(
        certified > 0,
        "at least one nominal point must admit two roots"
    );
}

#[test]
fn invalid_requests_and_brackets_are_refused() {
    let spec = Spec::default();
    // Angular tolerance must lie in (0, 0.1].
    assert!(contacts(spec, Flank::Descending, 0., 0., 0.).is_err());
    assert!(contacts(spec, Flank::Descending, 0., 0., 0.2).is_err());
    // Overlapping brackets violate the independent proof contract.
    assert!(
        verify_contact_brackets(spec, Flank::Descending, 0., 0., &[[0., 0.4], [0.3, 0.6]]).is_err()
    );
    // Non-finite bracket endpoints are refused.
    assert!(
        verify_contact_brackets(
            spec,
            Flank::Descending,
            0.,
            0.,
            &[[0., 0.1], [0.2, f64::NAN]]
        )
        .is_err()
    );
}
