//! Roadmap N19: long loops tell how far they have come and stop when asked to.
use nurbs_core::{
    Result,
    curve::Curve,
    curve_tessellation,
    numerics::progress::{Watcher, is_cancelled, watched},
    practical_operations::{SurfaceSample, fit_surface_least_squares_fixed_corners},
    shared_tessellation::{self, Seam, Side},
    surface::Surface,
    surface_tessellation,
    tessellation::{shading::Orientation, watertight},
};
use std::{cell::RefCell, fmt::Debug, rc::Rc};

fn curve() -> Curve {
    Curve {
        degree: 2,
        knots: vec![2., 2., 2., 7., 7., 7.],
        control_points: vec![vec![0., 0.], vec![2., 3.], vec![4., 0.]],
        weights: vec![1., 2., 1.],
        periodic: false,
    }
}

fn panel(degree: usize) -> Surface {
    let side = degree + 1;
    let at = |i: usize, j: usize| vec![i as f64, j as f64, (i * j) as f64 / degree as f64];
    let knots = |low: f64, high: f64| [vec![low; side], vec![high; side]].concat();
    Surface {
        degree_u: degree,
        degree_v: degree,
        knots_u: knots(2., 7.),
        knots_v: knots(-3., 1.),
        control_points: (0..side)
            .map(|i| (0..side).map(|j| at(i, j)).collect())
            .collect(),
        weights: (0..side)
            .map(|i| (0..side).map(|j| (1 + i + 2 * j) as f64).collect())
            .collect(),
        periodic_u: false,
        periodic_v: false,
    }
}

fn patch(x: f64) -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![x, 0., 0.], vec![x, 1., 0.]],
            vec![vec![x + 1., 0., 0.], vec![x + 1., 1., 0.]],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    }
}

const SEAM: Seam = Seam {
    patches: [0, 1],
    sides: [Side::U1, Side::U0],
    reversed: false,
};

/// Runs `work` watched and unwatched with one result, then stops it at several of the questions
/// it asked. Returns the percents it told.
fn assert_watched<T: Debug>(work: impl Fn() -> Result<T>) -> Vec<u32> {
    let told = Rc::new(RefCell::new(Vec::new()));
    let watcher = |answers: usize| -> Watcher {
        let told = told.clone();
        told.borrow_mut().clear();
        Box::new(move |_, percent| {
            told.borrow_mut().push(percent);
            told.borrow().len() < answers
        })
    };
    // Unwatched first: what it leaves in the caches of the thread, every later run finds there.
    let alone = format!("{:?}", work().unwrap());
    let free = watched(watcher(usize::MAX), &work).unwrap();
    assert_eq!(format!("{free:?}"), alone);
    let percents = told.borrow().clone();
    assert!(!percents.is_empty() && percents.is_sorted() && percents.iter().all(|&p| p <= 100));
    // The last question may come from a bound whose refusal only means that there is none: whoever stops an
    // operation throws away what it answers.
    for stop in [1, percents.len().div_ceil(2), percents.len() - 1] {
        let error = watched(watcher(stop), &work).unwrap_err();
        assert!(is_cancelled(&error), "{error:?}");
        assert_eq!(told.borrow().len(), stop, "went on after it was stopped");
    }
    percents
}

#[test]
fn refinement_to_a_tolerance_can_be_stopped() {
    assert_watched(|| curve_tessellation::tessellate(&curve(), 1e-7, 100_000));
    assert_watched(|| surface_tessellation::tessellate(&panel(1), 1e-3, 2000));
}

#[test]
fn shared_and_watertight_tessellation_tell_how_far_they_are() {
    let input = [patch(0.), patch(1.)];
    let percents =
        assert_watched(|| shared_tessellation::tessellate(&input, &[SEAM], 8, 0.3, 10_000, 10_000));
    // Two seam proofs, nine rows of points and eight rows of cells of every patch.
    assert!(percents.len() >= 2 + 2 * (9 + 8));
    assert!(percents.windows(2).all(|p| p[1] - p[0] <= 3));
    let sides = [Orientation::Natural; 2];
    let levels = [0.5, 0.1];
    let level =
        || watertight::tessellate_lods(&input, &[SEAM], &sides, &levels[..1], 100_000, 1_000_000);
    assert_watched(level);
}

#[test]
fn a_fit_with_many_unknowns_can_be_stopped_while_it_is_solved() {
    let samples = (0..20 * 20)
        .map(|i| {
            let uv = [i / 20, i % 20].map(|k| k as f64 / 19.);
            SurfaceSample {
                uv,
                point: [uv[0], uv[1], (3. * uv[0]).sin() * uv[1]],
            }
        })
        .collect::<Vec<_>>();
    assert_watched(|| fit_surface_least_squares_fixed_corners(&samples, [3, 3], [12, 12], 1.));
}

#[test]
fn nets_of_a_high_degree_are_refused_before_they_are_allocated() {
    let error = surface_tessellation::tessellate(&panel(20), 1e-3, 100_000).unwrap_err();
    assert_eq!(error.code, "NURBS_RESOURCE_LIMIT", "{error:?}");
    assert!(surface_tessellation::tessellate(&panel(20), 1., 100).is_ok());
}
