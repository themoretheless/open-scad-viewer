//! A part read from STEP is cut again and again, also across its older cuts.
//! M1 is the plate [0, 80] x [0, 50] x [0, 12] with a bore of radius 4 at (20, 25).
use brep_core::{Model, analysis::mass_properties, analytic, boolean, transform};
use cad_step::{export_step_v9, import_step_geometry, import_step_v9};

type Disc = [f64; 3];
const BORE: Disc = [20., 25., 4.];

fn plate() -> Model {
    import_step_geometry(include_str!("fixtures/offset-bore-ap214.step"))
        .unwrap()
        .model
}
fn tool([x, y, r]: Disc, low: f64, high: f64) -> Model {
    let rows = [
        [1., 0., 0., x],
        [0., 1., 0., y],
        [0., 0., 1., low],
        [0., 0., 0., 1.],
    ];
    transform::affine(&analytic::cylinder(r, high - low).unwrap(), rows).unwrap()
}
fn volume(m: &Model) -> f64 {
    m.validate_continuous(1_000_000).unwrap();
    assert!(m.shells.iter().all(|s| s.closed));
    mass_properties(m, 1e-8, 1_000_000)
        .unwrap()
        .signed_volume_mm3
}
/// Area covered by discs, summed over thin strips.
fn covered(discs: &[Disc]) -> f64 {
    let low = discs
        .iter()
        .map(|d| d[0] - d[2])
        .fold(f64::INFINITY, f64::min);
    let high = discs
        .iter()
        .map(|d| d[0] + d[2])
        .fold(f64::NEG_INFINITY, f64::max);
    let count = 400_000;
    let step = (high - low) / count as f64;
    let strip = |i: usize| {
        let x = low + (i as f64 + 0.5) * step;
        let mut spans: Vec<[f64; 2]> = (discs.iter())
            .filter(|d| (x - d[0]).abs() < d[2])
            .map(|d| {
                let half = (d[2] * d[2] - (x - d[0]).powi(2)).sqrt();
                [d[1] - half, d[1] + half]
            })
            .collect();
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut reached = f64::NEG_INFINITY;
        let mut sum = 0.;
        for [a, b] in spans {
            sum += (b - a.max(reached)).max(0.);
            reached = reached.max(b);
        }
        sum * step
    };
    (0..count).map(strip).sum()
}
fn returned(m: &Model) -> Model {
    let text = export_step_v9(m).unwrap().0;
    import_step_v9(&text).unwrap().0
}
fn near(got: f64, expected: f64, what: &str) {
    assert!(
        (got - expected).abs() < 2e-4,
        "{what}: {got} instead of {expected}"
    );
}

/// The later cuts cross the older bore and each other; three outlines cross on
/// both caps. Any order of the tools gives the same part, also through a file.
#[test]
fn three_crossing_cuts_in_any_order() {
    let discs: [Disc; 2] = [[25., 25., 3.5], [22., 29., 3.]];
    let through = 12. * covered(&[BORE, discs[0], discs[1]]);
    for order in [[0, 1], [1, 0]] {
        for file in [false, true] {
            let mut part = plate();
            for (step, i) in order.into_iter().enumerate() {
                let before = part.clone();
                let next = boolean(&part, &tool(discs[i], -5., 20.), "difference").unwrap();
                assert_eq!(part, before);
                part = if file { returned(&next) } else { next };
                let done: Vec<Disc> = [BORE]
                    .into_iter()
                    .chain(order[..=step].iter().map(|i| discs[*i]))
                    .collect();
                near(volume(&part), 48_000. - 12. * covered(&done), "after a cut");
            }
            near(volume(&part), 48_000. - through, "whole part");
            assert_eq!((part.bodies.len(), part.shells.len()), (1, 1));
            // Six walls and caps, and one wall for each arc that is left.
            assert!(part.faces.len() >= 9, "{} faces", part.faces.len());
        }
    }
}

/// Blind cuts end inside the plate, so their floors are cut by the bores.
#[test]
fn blind_cuts_across_a_bore() {
    let (first, second): (Disc, Disc) = ([24., 25., 4.], [21., 21., 4.]);
    let step = boolean(&plate(), &tool(first, 7., 20.), "difference").unwrap();
    let whole = 48_000. - 7. * covered(&[BORE]);
    near(
        volume(&step),
        whole - 5. * covered(&[BORE, first]),
        "one floor",
    );
    let both = boolean(&returned(&step), &tool(second, 4., 20.), "difference").unwrap();
    let left = 48_000.
        - 4. * covered(&[BORE])
        - 3. * covered(&[BORE, second])
        - 5. * covered(&[BORE, first, second]);
    near(volume(&both), left, "two floors");
}

/// What is common to two parts and what they fill together do not depend on
/// which one is named first.
#[test]
fn operands_change_places() {
    let part = plate();
    let rod = tool([23., 25., 5.], -3., 15.);
    let common = 12. * (covered(&[BORE, [23., 25., 5.]]) - covered(&[BORE]));
    let own = volume(&rod);
    for (a, b) in [(&part, &rod), (&rod, &part)] {
        near(
            volume(&boolean(a, b, "intersection").unwrap()),
            common,
            "common",
        );
        let union = volume(&part) + own - common;
        near(volume(&boolean(a, b, "union").unwrap()), union, "union");
    }
    near(
        volume(&boolean(&rod, &part, "difference").unwrap()),
        own - common,
        "rod without the plate",
    );
}

/// A bore that only touches the older one leaves two walls with a common line.
/// The answer is that part or a refusal, never a wrong one.
#[test]
fn a_cut_beside_the_bore_only_touches_it() {
    let part = plate();
    let before = part.clone();
    for (x, r) in [(26., 2.), (22., 2.), (27., 3.)] {
        let area = covered(&[BORE, [x, 25., r]]);
        match boolean(&part, &tool([x, 25., r], -5., 20.), "difference") {
            Ok(cut) => near(volume(&cut), 48_000. - 12. * area, "touching"),
            Err(refusal) => assert!(!refusal.message.is_empty()),
        }
        assert_eq!(part, before);
    }
}
