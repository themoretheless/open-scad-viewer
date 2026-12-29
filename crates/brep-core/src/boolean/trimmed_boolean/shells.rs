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

impl Probe {
    /// A point inside a face.
    fn of(site: &Site) -> Result<Self> {
        let within = |uv: Uv| {
            (0..2).all(|k| {
                let ([a, b], slack) = (site.native[k], 1e-3);
                a + slack * (b - a) < uv[k] && uv[k] < b - slack * (b - a)
            })
        };
        for parts in [3, 6, 14] {
            for patch in &site.patches {
                for uv in patch.grid([parts; 2]).filter(|uv| within(*uv)) {
                    if site.holds(uv)? == Some(true) {
                        return Ok(Self {
                            point: site.carrier.point(uv)?,
                            outward: site.outward(uv)?,
                        });
                    }
                }
            }
        }
        Err(unsupported("A face has no point inside"))
    }
}

/// Whether the normal of a shell points into the room that it closes.
fn hollow(shell: &Caster, probe: Probe, near: f64) -> Result<bool> {
    // The nearest step that a ray decides; one side of the face is enough.
    for step in [10., 1e2, 1e3, 1e4].map(|k| k * near) {
        let at = |by: f64| decided(shell, add(probe.point, scale(probe.outward, by)));
        match (at(step), at(-step)) {
            (Ok(front), Ok(back)) if front == back => {}
            (Ok(front), _) => return Ok(front),
            (_, Ok(back)) => return Ok(!back),
            _ => {}
        }
    }
    Err(unsupported("The side of a shell is not decided"))
}

/// Join cavities that an operation has left as bodies of their own; whether there was
/// anything to look at. Shells side by side need no look.
pub(crate) fn regroup(model: &mut Model, sources: &[&Model]) -> Result<bool> {
    // A shell inside another one has all its corners there, and that one lies among the
    // poles of its surfaces.
    let boxes: Vec<[[V3; 2]; 2]> = (model.shells.iter())
        .map(|shell| {
            let faces = || shell.faces.iter().map(|u| &model.faces[u.face]);
            let corners: Vec<V3> = faces()
                .flat_map(|f| std::iter::once(&f.outer).chain(&f.holes))
                .flat_map(|w| &model.loops[*w].coedges)
                .map(|c| model.vertices[model.edges[c.edge].vertices[0]].point)
                .collect();
            let poles: Vec<V3> = faces()
                .flat_map(|f| f.surface.control_points.iter().flatten())
                .map(|p| [p[0], p[1], p[2]])
                .collect();
            [super::nodes::around(&corners), super::nodes::around(&poles)]
        })
        .collect();
    let slack = model.tolerance_mm;
    let within = |[low, high]: &[V3; 2], [from, to]: &[V3; 2]| {
        (0..3).all(|k| from[k] - slack <= low[k] && high[k] <= to[k] + slack)
    };
    let nested = (boxes.iter().enumerate())
        .any(|(i, a)| (boxes.iter().enumerate()).any(|(j, b)| i != j && within(&a[0], &b[1])));
    if !nested {
        return Ok(false);
    }
    let mut probes = vec![
        Probe {
            point: [0.; 3],
            outward: [0.; 3],
        };
        model.faces.len()
    ];
    for shell in &model.shells {
        let look = |u: &FaceUse| Probe::of(&Site::new(model, u.face).ok()?).ok();
        // A shell of slivers only has no side to tell.
        let Some(probe) = shell.faces.iter().find_map(look) else {
            return Ok(false);
        };
        probes[shell.faces[0].face] = probe;
    }
    group(model, &probes, model.tolerance_mm, sources)?;
    Ok(true)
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
    let alone: Vec<Caster> = alone.iter().map(Caster::new).collect();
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
            if decided(&alone[o], probe(s).point)? {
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
