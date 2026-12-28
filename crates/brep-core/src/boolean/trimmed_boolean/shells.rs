//! The shells of a result as bodies: a shell whose material lies outside is a
//! cavity of the smallest shell around it.
use super::*;
use crate::solid_audit::isolated_outward_shell;
use crate::{Body, FaceUse};

/// A point inside a face with the direction out of the material.
#[derive(Clone, Copy)]
pub(super) struct Probe {
    pub(super) point: V3,
    pub(super) outward: V3,
}

fn inside(shell: &Model, point: V3) -> Result<bool> {
    let mut last = unsupported("No ray decides whether a point lies inside a shell");
    for ray in RAYS {
        match classify_point(shell, point, &[ray], 1e-7, 1_000_000, 8_000_000) {
            Ok(found) => {
                if let Some(parity) = found.parity {
                    return Ok(parity);
                }
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Whether the normal of a shell points into the room that it closes.
fn hollow(shell: &Model, probe: Probe, near: f64) -> Result<bool> {
    // The nearest step that a ray decides; one side of the face is enough.
    for step in [10., 1e2, 1e3, 1e4].map(|k| k * near) {
        let at = |by: f64| inside(shell, add(probe.point, scale(probe.outward, by)));
        match (at(step), at(-step)) {
            (Ok(front), Ok(back)) if front == back => {}
            (Ok(front), _) => return Ok(front),
            (_, Ok(back)) => return Ok(!back),
            _ => {}
        }
    }
    Err(unsupported("The side of a shell is not decided"))
}

/// Join every cavity with its body. `probes` holds one point for each face.
pub(super) fn group(
    model: &mut Model,
    probes: &[Probe],
    near: f64,
    sources: &[&Model],
) -> Result<()> {
    if model.shells.len() < 2 {
        return Ok(());
    }
    let alone: Vec<Model> = (0..model.shells.len())
        .map(|s| isolated_outward_shell(model, s, false))
        .collect::<Result<_>>()?;
    let probe = |s: usize| -> Probe {
        let FaceUse { face, .. } = model.shells[s].faces[0];
        probes[face]
    };
    let mut bodies: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut cavities = Vec::new();
    for (s, shell) in alone.iter().enumerate() {
        if hollow(shell, probe(s), near)? {
            cavities.push(s);
        } else {
            bodies.insert(s, Vec::new());
        }
    }
    let outer: Vec<usize> = bodies.keys().copied().collect();
    let around = |s: usize| -> Result<Vec<usize>> {
        let mut out = Vec::new();
        for &o in outer.iter().filter(|&&o| o != s) {
            if inside(&alone[o], probe(s).point)? {
                out.push(o);
            }
        }
        Ok(out)
    };
    for s in cavities {
        let mut nearest = None;
        for o in around(s)? {
            let depth = around(o)?.len();
            if nearest.is_none_or(|(d, _)| depth > d) {
                nearest = Some((depth, o));
            }
        }
        let (_, owner) = nearest.ok_or_else(|| unsupported("A cavity lies outside every body"))?;
        bodies.entry(owner).or_default().push(s);
    }
    model.bodies = (bodies.into_iter())
        .map(|(outer_shell, inner_shells)| Body {
            outer_shell,
            inner_shells,
        })
        .collect();
    model.inherit_topology_ids(sources);
    Ok(())
}
