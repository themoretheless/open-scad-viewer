//! Resolve selectable bodies before the source program's implicit top-level union.
use geometry_ops::solid_program::{Boolean, Node, Program};
use polygon_core::Mesh;
use std::ops::Range;

pub fn evaluate(
    program: &Program,
    roots: &[usize],
    counts: &[usize],
    spans: &[Range<usize>],
    merged: &[Mesh],
) -> Result<(Vec<Mesh>, Vec<Range<usize>>), String> {
    if spans.is_empty() {
        return Ok((merged.to_vec(), vec![]));
    }
    if spans.len() != counts.len() || counts.iter().sum::<usize>() != roots.len() {
        return Err("Incomplete scene source mapping".into());
    }
    if roots == program.roots && counts.iter().all(|&n| n == 1) && merged.len() == roots.len() {
        return Ok((merged.to_vec(), spans.to_vec()));
    }
    let mut scene = program.clone();
    scene.roots.clear();
    let mut start = 0;
    for &count in counts {
        let part = &roots[start..start + count];
        let root = match part {
            [] => return Err("Empty scene source mapping".into()),
            [root] => *root,
            _ => {
                let node = scene.nodes.len();
                scene.nodes.push(Node::Boolean {
                    operation: Boolean::Union,
                    inputs: part.to_vec(),
                });
                node
            }
        };
        scene.roots.push(root);
        start += count;
    }
    let report =
        polygon_core::solid::program::execute_report(&scene, 200_000).map_err(|e| e.message)?;
    Ok((
        report.meshes,
        report
            .output_indices
            .iter()
            .map(|&i| spans[i].clone())
            .collect(),
    ))
}
