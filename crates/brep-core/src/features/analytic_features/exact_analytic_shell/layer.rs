//! The material between a body and the same body with moved walls. Both have the
//! same faces and edges, so the layer is put together from them without cutting.
use super::super::*;
use crate::direct_edit::{dist, dot};
use crate::{Body, Coedge, Edge, FaceUse, Loop, Shell};
use nurbs_core::curve::Curve;
use std::collections::BTreeSet;

type P3 = [f64; 3];

/// Affine map between the parameters of two flat patches in one plane.
struct Flat {
    origin: P3,
    /// Dual to the sides: the parameters are the products with these.
    across: [P3; 2],
    from: [f64; 2],
    size: [f64; 2],
}

impl Flat {
    fn of(face: &crate::Face) -> Option<Self> {
        let s = &face.surface;
        let net = &s.control_points;
        if [s.degree_u, s.degree_v] != [1, 1] || [net.len(), net[0].len()] != [2, 2] {
            return None;
        }
        let corner = |i: usize, j: usize| [net[i][j][0], net[i][j][1], net[i][j][2]];
        let origin = corner(0, 0);
        let [u, v] = [corner(1, 0), corner(0, 1)].map(|p| sub3(p, origin));
        let far = sub3(corner(1, 1), origin);
        let twist: P3 = std::array::from_fn(|k| far[k] - u[k] - v[k]);
        let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
        let det = uu * vv - uv * uv;
        if dot(twist, twist) > 1e-24 * (uu + vv) || det <= 1e-12 * uu * vv {
            return None;
        }
        let mix = |a: f64, b: f64| std::array::from_fn(|k| (a * u[k] + b * v[k]) / det);
        let range = |knots: &[f64]| [knots[1], knots[2]];
        let ([a, b], [c, d]) = (range(&s.knots_u), range(&s.knots_v));
        Some(Self {
            origin,
            across: [mix(vv, -uv), mix(-uv, uu)],
            from: [a, c],
            size: [b - a, d - c],
        })
    }

    fn pcurve(&self, curve: &Curve) -> Curve {
        let mut out = curve.clone();
        for p in &mut out.control_points {
            let d = sub3([p[0], p[1], p[2]], self.origin);
            *p = (0..2)
                .map(|k| self.from[k] + self.size[k] * dot(d, self.across[k]))
                .collect();
        }
        out
    }
}

fn wires(face: &crate::Face) -> impl Iterator<Item = usize> + '_ {
    std::iter::once(face.outer).chain(face.holes.iter().copied())
}

/// What is left of `big` outside of `small`. The faces `open` lie in one plane in
/// both and have no wall. None when their rims would touch each other.
pub(super) fn between(
    source: &Model,
    big: &Model,
    small: &Model,
    open: &[usize],
) -> Result<Option<Model>> {
    let alike = |a: &Model, b: &Model| {
        a.vertices.len() == b.vertices.len()
            && a.edges.len() == b.edges.len()
            && a.loops.len() == b.loops.len()
            && a.faces.len() == b.faces.len()
            && a.shells.len() == b.shells.len()
    };
    if !alike(big, small) || big.bodies.len() != 1 {
        return Ok(None);
    }
    let mut seen = BTreeSet::new();
    for &f in open {
        let ends: BTreeSet<usize> = wires(&big.faces[f])
            .flat_map(|w| &big.loops[w].coedges)
            .flat_map(|c| big.edges[c.edge].vertices)
            .collect();
        for v in ends {
            let apart = dist(big.vertices[v].point, small.vertices[v].point);
            if !seen.insert(v) || apart <= source.tolerance_mm * 8. {
                return Ok(None);
            }
        }
    }
    let (v, e, l, f) = (
        big.vertices.len(),
        big.edges.len(),
        big.loops.len(),
        big.faces.len(),
    );
    let mut out = big.clone();
    out.tolerance_mm = source.tolerance_mm;
    out.vertices.extend(small.vertices.iter().cloned());
    let moved = small.edges.iter().cloned().map(|edge| Edge {
        vertices: edge.vertices.map(|i| i + v),
        ..edge
    });
    out.edges.extend(moved);
    let moved = small.loops.iter().cloned().map(|mut wire| {
        wire.coedges.iter_mut().for_each(|c| c.edge += e);
        wire
    });
    out.loops.extend(moved);
    let moved = small.faces.iter().cloned().map(|mut face| {
        face.outer += l;
        face.holes.iter_mut().for_each(|id| *id += l);
        face
    });
    out.faces.extend(moved);
    let mut shells = Vec::with_capacity(2 * big.shells.len());
    let mut bodies = Vec::with_capacity(big.shells.len());
    let back = |use_: &FaceUse| FaceUse {
        face: use_.face + f,
        reversed: !use_.reversed,
    };
    let shell = |faces: Vec<FaceUse>| Shell {
        faces,
        closed: true,
    };
    for (k, (own, inner)) in big.shells.iter().zip(&small.shells).enumerate() {
        let is_open = |use_: &&FaceUse| open.contains(&(use_.face % f));
        let first = shells.len();
        if !own.faces.iter().any(|use_| is_open(&use_)) {
            shells.push(shell(own.faces.clone()));
            shells.push(shell(inner.faces.iter().map(back).collect()));
            // Around a cavity the moved wall is the outer one.
            let outer = usize::from(k != big.bodies[0].outer_shell);
            bodies.push(Body {
                outer_shell: first + outer,
                inner_shells: vec![first + 1 - outer],
            });
            continue;
        }
        let mut uses: Vec<FaceUse> = own.faces.iter().filter(|u| !is_open(u)).cloned().collect();
        uses.extend(inner.faces.iter().filter(|u| !is_open(u)).map(back));
        for use_ in own.faces.iter().filter(is_open) {
            let face = &big.faces[use_.face];
            let Some(flat) = Flat::of(face) else {
                return Ok(None);
            };
            let mut all = wires(&small.faces[use_.face]).flat_map(|w| &small.loops[w].coedges);
            if all.any(|c| c.trim().is_some()) {
                return Ok(None);
            }
            // Outlines of the moved face, running the other way round.
            let turned: Vec<usize> = (wires(&small.faces[use_.face]))
                .map(|w| {
                    let coedges = (small.loops[w].coedges.iter().rev())
                        .map(|c| {
                            let curve = &small.edges[c.edge].curve;
                            let along = if c.reversed {
                                curve.clone()
                            } else {
                                curve.reverse()?
                            };
                            Ok(Coedge::new(c.edge + e, !c.reversed, flat.pcurve(&along)))
                        })
                        .collect::<Result<Vec<_>>>()?;
                    out.loops.push(Loop { coedges });
                    Ok(out.loops.len() - 1)
                })
                .collect::<Result<_>>()?;
            let holes = face.holes.iter().map(|w| vec![*w]);
            let holes = std::iter::once(vec![turned[0]]).chain(holes);
            let outers = std::iter::once(face.outer).chain(turned[1..].iter().copied());
            for (i, (outer, holes)) in outers.zip(holes).enumerate() {
                let rim = crate::Face {
                    surface: face.surface.clone(),
                    outer,
                    holes,
                };
                let at = if i == 0 { use_.face } else { out.faces.len() };
                if i == 0 {
                    out.faces[at] = rim;
                } else {
                    out.faces.push(rim);
                }
                uses.push(FaceUse {
                    face: at,
                    reversed: use_.reversed,
                });
            }
        }
        shells.push(shell(uses));
        bodies.push(Body {
            outer_shell: first,
            inner_shells: vec![],
        });
    }
    out.shells = shells;
    out.bodies = bodies;
    Ok(Some(compacted(out, open.iter().map(|x| x + f).collect())))
}

/// Without the given faces and what only they use.
fn compacted(mut out: Model, gone: BTreeSet<usize>) -> Model {
    let kept = |count: usize, used: &BTreeSet<usize>| -> Vec<usize> {
        let mut next = 0;
        (0..count)
            .map(|i| {
                let own = next;
                next += usize::from(used.contains(&i));
                own
            })
            .collect()
    };
    let faces: BTreeSet<usize> = (0..out.faces.len()).filter(|i| !gone.contains(i)).collect();
    let loops: BTreeSet<usize> = faces.iter().flat_map(|i| wires(&out.faces[*i])).collect();
    let names = [kept(out.faces.len(), &faces), kept(out.loops.len(), &loops)];
    let mut index = 0;
    out.faces.retain(|_| {
        index += 1;
        faces.contains(&(index - 1))
    });
    index = 0;
    out.loops.retain(|_| {
        index += 1;
        loops.contains(&(index - 1))
    });
    for face in &mut out.faces {
        face.outer = names[1][face.outer];
        face.holes.iter_mut().for_each(|w| *w = names[1][*w]);
    }
    for use_ in out.shells.iter_mut().flat_map(|s| &mut s.faces) {
        use_.face = names[0][use_.face];
    }
    out.rebuild_topology_ids();
    out
}
