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
    match polygon_core::solid::program::execute_report(&scene, 1_000_000) {
        Ok(report) => Ok((
            report.meshes,
            report
                .output_indices
                .iter()
                .map(|&i| spans[i].clone())
                .collect(),
        )),
        Err(err) if err.message.contains("Boolean") && counts.iter().any(|&c| c > 1) => {
            // Large multi-part loop assemblies (e.g. 18 herringbone planet gears) exceed
            // exact CSG union budget: evaluate individual roots and concatenate per call span.
            let mut raw = program.clone();
            raw.roots = roots.to_vec();
            let pr = polygon_core::solid::program::execute_report(&raw, 1_000_000)
                .map_err(|e| e.message)?;
            let mut by_root: Vec<Option<Mesh>> = vec![None; roots.len()];
            for (mesh, &out_idx) in pr.meshes.into_iter().zip(&pr.output_indices) {
                if out_idx < by_root.len() {
                    by_root[out_idx] = Some(mesh);
                }
            }
            let mut out_meshes = Vec::new();
            let mut out_spans = Vec::new();
            let mut cursor = 0;
            for (span_idx, &count) in counts.iter().enumerate() {
                let mut combined_pos = Vec::new();
                let mut combined_idx = Vec::new();
                for slot in &by_root[cursor..cursor + count] {
                    if let Some(m) = slot {
                        let base = combined_pos.len() / 3;
                        combined_pos.extend_from_slice(&m.positions);
                        combined_idx.extend(m.indices.iter().map(|&i| i + base));
                    }
                }
                cursor += count;
                if !combined_idx.is_empty() {
                    out_meshes.push(Mesh {
                        positions: combined_pos,
                        indices: combined_idx,
                        uv: None,
                    });
                    out_spans.push(spans[span_idx].clone());
                }
            }
            Ok((out_meshes, out_spans))
        }
        Err(err) => Err(err.message),
    }
}
