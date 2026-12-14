//! Recover the relative display winding of a single closed patch shell.
//! Open, disconnected, nonorientable and nonmanifold sets are untouched.
//! No control points or pcurves are reversed and no B-rep is inferred.
use super::*;
use polygon_core::Report;
use std::collections::BTreeMap;

fn assignment(indices: &[usize], ends: &[usize]) -> Option<Vec<bool>> {
    let mut open = BTreeMap::<(usize, usize), (usize, bool)>::new();
    let mut adjacency = vec![Vec::new(); ends.len()];
    let mut start = 0;
    for (i, &end) in ends.iter().enumerate() {
        for &[a, b, c] in indices[start..end].as_chunks::<3>().0 {
            for (x, y) in [(a, b), (b, c), (c, a)] {
                let key = (x.min(y), x.max(y));
                if let Some((other, sense)) = open.remove(&key) {
                    let reverse = sense == (x < y);
                    if other == i {
                        if reverse {
                            return None;
                        }
                    } else {
                        adjacency[i].push((other, reverse));
                        adjacency[other].push((i, reverse));
                    }
                } else {
                    open.insert(key, (i, x < y));
                }
            }
        }
        start = end;
    }
    if !open.is_empty() {
        return None;
    }
    let mut reverse = vec![None; ends.len()];
    let mut todo = vec![0];
    reverse[0] = Some(false);
    while let Some(i) = todo.pop() {
        for &(j, opposite) in &adjacency[i] {
            let expected = reverse[i]? ^ opposite;
            match reverse[j] {
                None => {
                    reverse[j] = Some(expected);
                    todo.push(j);
                }
                Some(actual) if actual != expected => return None,
                _ => (),
            }
        }
    }
    reverse.into_iter().collect()
}

fn flip<T>(values: &mut [T]) {
    for t in values.as_chunks_mut::<3>().0 {
        t.swap(1, 2);
    }
}

pub(super) fn orient_shell(
    mesh: &mut Mesh,
    report: &mut Report,
    ends: &[usize],
    charts: Option<&mut Vec<Value>>,
) -> Result<()> {
    if report.boundary_edges != 0
        || report.non_manifold_edges != 0
        || report.degenerate_triangles != 0
        || (report.closed && report.signed_volume_mm3 >= 0.)
    {
        return Ok(());
    }
    let Some(mut switches) = assignment(&mesh.indices, ends) else {
        return Ok(());
    };
    let mut start = 0;
    for (&end, &switch) in ends.iter().zip(&switches) {
        if switch {
            flip(&mut mesh.indices[start..end]);
        }
        start = end;
    }
    *report = mesh.inspect()?;
    if report.closed && report.signed_volume_mm3 < 0. {
        flip(&mut mesh.indices);
        switches.iter_mut().for_each(|b| *b = !*b);
        *report = mesh.inspect()?;
    }
    if let Some(charts) = charts {
        for (chart, switch) in charts.iter_mut().zip(switches) {
            if switch {
                flip(
                    chart["indices"]
                        .as_array_mut()
                        .ok_or_else(|| input("Missing chart triangles"))?,
                );
                chart["flippedForClosure"] = Value::Bool(true);
            }
        }
    }
    Ok(())
}
