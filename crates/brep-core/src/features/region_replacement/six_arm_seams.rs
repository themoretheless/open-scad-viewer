//! Locate the sewn six-arm roof, its support, and both owners of each internal seam.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub struct SixArmSeamLayout {
    pub floor: usize,
    pub roof: Vec<usize>,
    pub seams: BTreeMap<usize, [usize; 2]>,
}

pub fn six_arm_seam_layout(model: &Model) -> Result<SixArmSeamLayout> {
    model.validate_topology()?;
    let bad = || refused("Expected the closed six-arm floor, six walls and sewn roof");
    if model.shells.len() != 1 || !model.shells[0].closed || !model.persistent_naming_complete() {
        return Err(bad());
    }
    let mut owners = BTreeMap::<usize, Vec<usize>>::new();
    let mut floors = Vec::new();
    for (i, face) in model.faces.iter().enumerate() {
        if !face.holes.is_empty() {
            return Err(bad());
        }
        let uses = &model.loops[face.outer].coedges;
        if uses.len() == 6
            && face.surface.degree_u == 1
            && face.surface.degree_v == 1
            && uses.iter().all(|c| model.edges[c.edge].curve.degree == 1)
        {
            floors.push(i);
        }
        for c in uses {
            owners.entry(c.edge).or_default().push(i);
        }
    }
    let &[floor] = floors.as_slice() else {
        return Err(bad());
    };
    if owners.len() != model.edges.len() || owners.values().any(|v| v.len() != 2 || v[0] == v[1]) {
        return Err(bad());
    }
    let walls: BTreeSet<_> = owners
        .values()
        .filter(|v| v.contains(&floor))
        .map(|v| if v[0] == floor { v[1] } else { v[0] })
        .collect();
    let roof: Vec<_> = (0..model.faces.len())
        .filter(|i| *i != floor && !walls.contains(i))
        .collect();
    let seams: BTreeMap<_, _> = owners
        .into_iter()
        .filter(|(_, v)| v.iter().all(|i| *i != floor && !walls.contains(i)))
        .map(|(e, v)| (e, [v[0], v[1]]))
        .collect();
    if walls.len() != 6 || roof.len() != 25 || seams.len() != 45 {
        return Err(bad());
    }
    Ok(SixArmSeamLayout { floor, roof, seams })
}
