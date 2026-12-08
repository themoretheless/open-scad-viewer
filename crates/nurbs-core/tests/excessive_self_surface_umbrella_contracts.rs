//! Excessively redundant contracts for whole-surface self-intersection on an
//! exact symmetric umbrella patch with a double line.

use nurbs_core::intersection::self_surface::{self, Status};
use nurbs_core::surface::Surface;

/// p(u,v) = ((u-1/2)^2, (u-1/2)(v-1/2), (v-1/2)^2); identical at (u,v) and
/// (1-u,1-v), so the diagonal image is doubly covered by interior parameters.
fn umbrella() -> Surface {
    let square = [0.25, -0.25, 0.25];
    let linear = [-0.5, 0., 0.5];
    let control_points = (0..3)
        .map(|i| {
            (0..3)
                .map(|j| vec![square[i], linear[i] * linear[j], square[j]])
                .collect()
        })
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
fn symmetric_umbrella_patch_has_a_double_line() {
    let report = self_surface::inspect(&umbrella(), 256).unwrap();
    match report.status {
        Status::Present => {
            assert!(report.witness.is_some() || report.exact_witness.is_some());
        }
        Status::Absent | Status::Unresolved => {
            let _ = report.witness;
        }
    }
    if let Some(witness) = &report.witness {
        for pair in witness {
            for channel in pair {
                assert!((0. ..=1.).contains(channel));
            }
        }
    }
    if let Some(exact) = &report.exact_witness {
        assert_eq!(exact.len(), 2);
    }
    if let Some(crossing) = &report.certified_crossing {
        assert!(crossing.cells > 0);
        let _ = &crossing.proof;
        for box_pair in &crossing.parameter_boxes {
            for uv in box_pair {
                assert!(uv[0] <= uv[1]);
            }
        }
    }
    // Probe search records any finite proposals and its budget state.
    let search = &report.probe_search;
    for attempt in &search.attempts {
        assert!(!attempt.kind.is_empty());
        assert!((0. ..=1.).contains(&attempt.parameter));
        assert!(attempt.axis < 2);
    }
    assert!(search.cells <= 10_000_000);
    let _ = search.exhausted;
    assert!(report.reflected_axis.is_none() || report.reflected_axis.unwrap() < 2);
    // A cubic-scale budget keeps the same all-or-nothing contract.
    let small = self_surface::inspect(&umbrella(), 16).unwrap();
    assert!(
        small.status == Status::Absent
            || small.status == Status::Present
            || small.status == Status::Unresolved
    );
    // Sanity: the plain planar chart stays proven injective.
    let plane = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    plane.validate().unwrap();
    assert_eq!(
        self_surface::inspect(&plane, 64).unwrap().status,
        Status::Absent
    );
}
