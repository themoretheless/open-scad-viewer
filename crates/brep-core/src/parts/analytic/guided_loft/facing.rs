//! Which places of the guides belong to one section. By their share of length
//! the inner and the outer guide of a bend would run apart; here the places lie
//! in one plane, across the guides where these run side by side.
use super::ease::{Ease, step};
use super::path::{Joint, Path};
use super::{V3, dot, minus};
use nurbs_core::Result;

/// Heights at which the guides are tried before they are followed this way.
const TRIED: usize = 96;
const TURNS: usize = 60;

/// Nodes nearer than this part of the height are one.
const ONE: f64 = 1e-4;

pub(super) struct Facing<'a> {
    paths: Vec<&'a Path>,
    /// Progress of the guides by their share of length.
    along: Vec<&'a Ease>,
    /// By guide and section: how far a guide goes through a section from the
    /// plane.
    off: Vec<Vec<f64>>,
}

/// A height and the lengths along the guides that belong to it.
pub(super) type Node = (f64, Vec<f64>);

fn mean(points: &[V3]) -> V3 {
    std::array::from_fn(|k| points.iter().map(|p| p[k]).sum::<f64>() / points.len() as f64)
}
fn unit(a: V3) -> V3 {
    a.map(|c| c / dot(a, a).sqrt().max(f64::MIN_POSITIVE))
}

/// Distances of the places from their plane, and the directions of the guides
/// against its normal. `normal` is that of the section between its neighbours.
fn plane(paths: &[&Path], at: &[f64], normal: V3) -> Result<Vec<[f64; 2]>> {
    let mut points = Vec::with_capacity(at.len());
    let mut ways = Vec::with_capacity(at.len());
    for (path, s) in paths.iter().zip(at) {
        let place = path.locate(*s)?;
        points.push(path.place(place)?);
        ways.push(unit(path.tangent(place)?));
    }
    let along = mean(&ways);
    let alike = dot(along, along).sqrt();
    let share = step((alike - 0.97) / 0.03);
    let along = unit(along);
    let normal = unit(std::array::from_fn(|k| {
        share * along[k] + (1. - share) * normal[k]
    }));
    let middle = mean(&points);
    Ok((points.iter().zip(&ways))
        .map(|(p, way)| [dot(minus(*p, middle), normal), dot(*way, normal)])
        .collect())
}

impl<'a> Facing<'a> {
    pub(super) fn new(
        paths: Vec<&'a Path>,
        along: Vec<&'a Ease>,
        stations: &[&[f64]],
        normals: &[V3],
    ) -> Result<Self> {
        let mut off = vec![Vec::with_capacity(normals.len()); paths.len()];
        for (s, normal) in normals.iter().enumerate() {
            let at: Vec<f64> = stations.iter().map(|own| own[s]).collect();
            for (own, [far, _]) in off.iter_mut().zip(plane(&paths, &at, *normal)?) {
                own.push(far);
            }
        }
        Ok(Self { paths, along, off })
    }

    /// Lengths along the guides at a height whose places face each other. None
    /// when they are not found inside the guides.
    fn settled(&self, v: f64, (normal, weights): (V3, Vec<f64>)) -> Result<Option<Vec<f64>>> {
        let mut at: Vec<f64> = self.along.iter().map(|ease| ease.at(v)).collect();
        let goals: Vec<f64> = (self.off.iter())
            .map(|own| own.iter().zip(&weights).map(|(a, w)| a * w).sum())
            .collect();
        let size = self.paths.iter().map(|p| p.length()).fold(0., f64::max);
        for _ in 0..TURNS {
            let mut worst: f64 = 0.;
            let found = plane(&self.paths, &at, normal)?;
            for (((s, path), goal), [far, along]) in
                (at.iter_mut().zip(&self.paths)).zip(&goals).zip(found)
            {
                if along < 0.2 {
                    return Ok(None);
                }
                let by = (far - goal) / along;
                worst = worst.max(by.abs());
                *s -= by;
                if *s < -1e-9 * size || *s > path.length() + 1e-9 * size {
                    return Ok(None);
                }
            }
            if worst <= 1e-12 * size {
                return Ok(Some(at));
            }
        }
        Ok(None)
    }

    /// Heights at the sections, where the guides bend otherwise, and beside
    /// them. None when the guides cannot be followed this way without turning
    /// back.
    pub(super) fn nodes(
        &self,
        heights: &[f64],
        stations: &[&[f64]],
        beside: f64,
        level: impl Fn(f64) -> (V3, Vec<f64>),
    ) -> Result<Option<Vec<Node>>> {
        let settled = |v: f64| self.settled(v, level(v));
        let mut tried: Vec<Node> = Vec::with_capacity(TRIED + 1);
        for i in 0..=TRIED {
            let v = i as f64 / TRIED as f64;
            let Some(at) = settled(v)? else {
                return Ok(None);
            };
            if (tried.last()).is_some_and(|last| last.1.iter().zip(&at).any(|(a, b)| a >= b)) {
                return Ok(None);
            }
            tried.push((v, at));
        }
        let mut nodes: Vec<Node> = (heights.iter().enumerate())
            .map(|(s, v)| (*v, stations.iter().map(|own| own[s]).collect()))
            .collect();
        for (g, path) in self.paths.iter().enumerate() {
            for (i, joint) in path.joints(false)?.into_iter().enumerate() {
                let length = path.end_of(i);
                let after = tried.partition_point(|(_, at)| at[g] < length);
                if joint == Joint::Smooth || after == 0 || after == tried.len() {
                    continue;
                }
                let (mut a, mut b) = (tried[after - 1].0, tried[after].0);
                for _ in 0..40 {
                    let v = a.midpoint(b);
                    let Some(at) = settled(v)? else {
                        return Ok(None);
                    };
                    if at[g] < length {
                        a = v;
                    } else {
                        b = v;
                    }
                }
                let v = a.midpoint(b);
                if let Some(node) = nodes.iter_mut().find(|n| (n.0 - v).abs() < ONE) {
                    // Sections keep their places.
                    if !heights.contains(&node.0) {
                        node.1[g] = length;
                    }
                    continue;
                }
                let Some(mut at) = settled(v)? else {
                    return Ok(None);
                };
                at[g] = length;
                nodes.push((v, at));
            }
        }
        nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let between: Vec<f64> = (nodes.windows(2))
            .flat_map(|n| [beside, 1. - beside].map(|t| n[0].0 + t * (n[1].0 - n[0].0)))
            .collect();
        for v in between {
            let Some(at) = settled(v)? else {
                return Ok(None);
            };
            nodes.push((v, at));
        }
        nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
        let rises = |n: &[Node]| n[0].1.iter().zip(&n[1].1).all(|(a, b)| a < b);
        Ok(nodes.windows(2).all(rises).then_some(nodes))
    }
}
