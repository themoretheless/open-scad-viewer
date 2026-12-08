//! Excessively redundant contracts for the exact SS algebraic pipeline:
//! Groebner basis, deflation, rank strata and pole saturation.

use nurbs_core::intersection::ss_intersection::{
    ExactSsAlgebraLimits, ExactSsGroebnerLimits, FiberSources, SsRankStrataLimits,
    discover_ss_pole_strata, qualify_original_ss_ideal, qualify_ss_deflated_system,
    qualify_ss_groebner_basis, qualify_ss_pole_saturation, qualify_ss_pole_stratum,
    qualify_ss_rank_strata,
};
use nurbs_core::surface::Surface;

fn graph(slope: f64) -> Surface {
    let x = [-1., 0., 1.];
    let control_points = (0..3)
        .map(|i| (0..3).map(|j| vec![x[i], x[j], slope * x[i]]).collect())
        .collect();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn exact_algebraic_chain_runs_through_rank_strata() {
    let first = graph(0.);
    let second = graph(1.);
    let sources = FiberSources::new(&first, &second).unwrap();
    let ideal =
        qualify_original_ss_ideal(&sources, [2, 2, 2, 2], ExactSsAlgebraLimits::default()).unwrap();
    // Groebner basis of the original span ideal.
    let groebner = qualify_ss_groebner_basis(&ideal, ExactSsGroebnerLimits::default()).unwrap();
    groebner.reverify().unwrap();
    assert!(groebner.work() > 0);
    assert!(!groebner.polynomials().is_empty());
    assert!(groebner.pairs() >= 1);
    let _ = groebner.complex_dimension();
    let _ = groebner.proves_disjoint_on_span();
    // Deflated system from the qualified basis.
    let deflated = qualify_ss_deflated_system(&groebner, ExactSsAlgebraLimits::default()).unwrap();
    deflated.reverify().unwrap();
    assert!(deflated.work() > 0);
    assert!(!deflated.equations().is_empty());
    let _ = deflated.proofs();
    // Joint rank strata over the deflated system.
    let strata = qualify_ss_rank_strata(&deflated, SsRankStrataLimits::default()).unwrap();
    assert!(strata.work() > 0);
    let _ = strata.nonzero_minors();
    let _ = strata.singular_equations();
    let _ = strata.considered_minors();
    let _ = strata.proves_no_singular_roots();
    // Pole strata discovery and saturation.
    let poles = discover_ss_pole_strata(&ideal, ExactSsAlgebraLimits::default()).unwrap();
    for pole in &poles {
        let _ = (pole.support(), pole.axis(), pole.shore());
        if let Ok(saturation) =
            qualify_ss_pole_saturation(&deflated, pole, ExactSsGroebnerLimits::default())
        {
            assert!(saturation.work() > 0 || saturation.equations().is_empty());
            let _ = saturation.pairs();
            let _ = saturation.proves_no_off_pole_roots();
        }
    }
    // Explicit single-stratum qualification remains typed.
    let _ = qualify_ss_pole_stratum(&ideal, 0, 0, 0, ExactSsAlgebraLimits::default());
    // Validation contracts.
    assert!(
        qualify_ss_groebner_basis(
            &ideal,
            ExactSsGroebnerLimits {
                algebra: ExactSsAlgebraLimits {
                    max_work: 0,
                    ..ExactSsAlgebraLimits::default()
                },
                ..ExactSsGroebnerLimits::default()
            },
        )
        .is_err()
    );
}
