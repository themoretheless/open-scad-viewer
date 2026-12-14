//! Side tests on the authored poles. For an axis-aligned plane the sign
//! is an ordering of two finite binary64 inputs, with no subtraction or
//! determinant. Orientation is arbitrary but common to all side poles.
use cad_predicates::{
    AuthoredScalar, Limits, Outcome, PredicateContext, Sign, SourceArena, ToleranceContext,
};
use nurbs_core::{Error, Result};

pub(super) fn inspect(
    a: &[&Vec<f64>],
    b: &[&Vec<f64>],
    cells: &mut usize,
    work: &mut u64,
    max: usize,
    max_work: u64,
) -> Result<Option<Vec<Sign>>> {
    if max - *cells < a.len() + b.len() {
        return Ok(None);
    }
    *cells += a.len();
    for axis in 0..3 {
        let value = a[0][axis];
        if !a.iter().all(|p| p[axis] == value) {
            continue;
        }
        let i = (axis + 1) % 3;
        let j = (axis + 2) % 3;
        // A nonzero axis-parallel segment and a third point off that
        // line witness affine dimension two without rounding.
        if a.iter().any(|p| p[j] == a[0][j] && p[i] != a[0][i]) && a.iter().any(|p| p[j] != a[0][j])
            || a.iter().any(|p| p[i] == a[0][i] && p[j] != a[0][j])
                && a.iter().any(|p| p[i] != a[0][i])
        {
            *cells += b.len();
            return Ok(Some(
                b.iter()
                    .map(|p| {
                        if p[axis] < value {
                            Sign::Negative
                        } else if p[axis] > value {
                            Sign::Positive
                        } else {
                            Sign::Zero
                        }
                    })
                    .collect(),
            ));
        }
    }
    if max_work == *work {
        return Ok(None);
    }
    let values = a
        .iter()
        .chain(b)
        .flat_map(|p| p.iter())
        .map(|v| AuthoredScalar::Binary64Bits(v.to_bits()))
        .collect();
    let arena = SourceArena::authored("original-plane-boundary-tube", 1, values).map_err(|_| {
        Error::new(
            "BREP_BOUNDARY_TUBE_INPUT",
            "Invalid original coefficient arena",
        )
    })?;
    let tolerance = ToleranceContext::default_valid();
    let mut ctx = PredicateContext::new(
        &arena,
        &tolerance,
        Limits {
            max_work: max_work - *work,
            ..Limits::default()
        },
        None,
    );
    let point = |i: usize| {
        [
            arena.leaf(3 * i).unwrap(),
            arena.leaf(3 * i + 1).unwrap(),
            arena.leaf(3 * i + 2).unwrap(),
        ]
    };
    let signs = (|| -> Option<Vec<Sign>> {
        let p1 = (1..a.len()).find(|&i| a[i] != a[0])?;
        let mut p2 = None;
        'search: for i in 1..a.len() {
            for axes in [[0, 1], [0, 2], [1, 2]] {
                if *cells == max {
                    return None;
                }
                *cells += 1;
                let p = |j: usize| axes.map(|k| arena.leaf(3 * j + k).unwrap());
                if matches!(
                    cad_predicates::orient2d(&mut ctx, p(0), p(p1), p(i))
                        .ok()?
                        .outcome,
                    Outcome::Sign(Sign::Positive | Sign::Negative)
                ) {
                    p2 = Some(i);
                    break 'search;
                }
            }
        }
        let p2 = p2?;
        for i in 0..a.len() {
            if *cells == max {
                return None;
            }
            *cells += 1;
            if cad_predicates::orient3d(&mut ctx, point(0), point(p1), point(p2), point(i))
                .ok()?
                .outcome
                != Outcome::Sign(Sign::Zero)
            {
                return None;
            }
        }
        let mut signs = Vec::new();
        for i in 0..b.len() {
            if *cells == max {
                return None;
            }
            *cells += 1;
            let Outcome::Sign(sign) = cad_predicates::orient3d(
                &mut ctx,
                point(0),
                point(p1),
                point(p2),
                point(a.len() + i),
            )
            .ok()?
            .outcome
            else {
                return None;
            };
            signs.push(sign);
        }
        Some(signs)
    })();
    *work += ctx.work_used();
    Ok(signs)
}
