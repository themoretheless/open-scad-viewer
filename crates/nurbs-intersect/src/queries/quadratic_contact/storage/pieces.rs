//! Concatenate matched Bezier spans. A full-degree interior knot preserves
//! every local curve and its continuous error enclosure in the common clock.
use super::*;
pub(in crate::queries::quadratic_contact) struct Piece {
    pub poles: Vec<[Q; 3]>,
    pub error: Q,
}
pub(in crate::queries::quadratic_contact) fn publish(
    pieces: &[Piece],
    storage: &Storage,
    out: &mut QuadraticSection,
) -> Option<()> {
    let n = pieces.len();
    let first = pieces.first()?;
    let degree = first.poles.len() - 1;
    let mut poles = first.poles.clone();
    let mut error = first.error.clone();
    for p in &pieces[1..] {
        poles.extend_from_slice(&p.poles[1..]);
        error = error.max(p.error.clone());
    }
    // Normalization is common to all poles (including both sides of
    // internal knots). It is checked again on the combined hull.
    let Some(mut group) = storage.materialize(poles, error, out.axis, 1) else {
        if n == 1 {
            return None;
        }
        let (l, r) = pieces.split_at(n / 2);
        publish(l, storage, out)?;
        return publish(r, storage, out);
    };
    let knots = || {
        let mut k = vec![0.];
        for i in 0..=n {
            k.extend(std::iter::repeat_n(i as f64 / n as f64, degree));
        }
        k.push(1.);
        k
    };
    for c in std::iter::once(&mut group.first).chain(&mut group.second) {
        c.degree = degree;
        c.knots = knots();
        c.validate().ok()?;
        for i in 0..n {
            if c.control_points[i * degree] == c.control_points[(i + 1) * degree] {
                return None;
            }
        }
    }
    let x = 1 - out.axis;
    if (0..n).any(|i| {
        group.first.control_points[i * degree][x] >= group.first.control_points[(i + 1) * degree][x]
    }) || out
        .branches
        .iter()
        .any(|arc| arc.first == group.first || (arc.second.is_some() && arc.second == group.second))
    {
        return None;
    }
    out.branches.push(group);
    Some(())
}
