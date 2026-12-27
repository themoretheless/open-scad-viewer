//! Pieces of source faces and edges, found by the points they share.
//!
//! An operation keeps pieces of its sources. Equal keys find what was kept
//! whole. The rest is found here: a small group of points strictly inside a
//! piece lies on the source's own support and inside its bounds, so the two
//! overlap. Only rounding is allowed. Being close is no evidence, and neither
//! is a tangent contact: there the group leaves the other support.
use super::{edge_strand::Strand, face_patch::Patch};
use crate::{Model, TopoId};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

pub(super) type Point = [f64; 3];
/// Lowest and highest corner.
pub(super) type Bounds = [Point; 2];

/// Rounding allowed between two descriptions of one place, per unit of size.
pub(super) const ROUNDING: f64 = 1e-9;

/// The entities of one model, prepared when they are first asked for.
pub(super) struct Pieces<'m> {
    model: &'m Model,
    /// Curve interval of every edge; an edge may use a part of its curve.
    spans: Vec<Option<[f64; 2]>>,
    faces: Vec<OnceCell<Option<Patch<'m>>>>,
    edges: Vec<OnceCell<Option<Strand<'m>>>>,
    face_bounds: Vec<Bounds>,
    edge_bounds: Vec<Bounds>,
}

impl<'m> Pieces<'m> {
    pub(super) fn new(model: &'m Model) -> Self {
        let mut spans = vec![None; model.edges.len()];
        for coedge in model.loops.iter().flat_map(|wire| &wire.coedges) {
            if let (Some(trim), Some(span)) = (coedge.trim(), spans.get_mut(coedge.edge)) {
                let [a, b] = trim.curve_parameter;
                *span = Some([a.min(b), a.max(b)]);
            }
        }
        Self {
            model,
            spans,
            faces: model.faces.iter().map(|_| OnceCell::new()).collect(),
            edges: model.edges.iter().map(|_| OnceCell::new()).collect(),
            face_bounds: model
                .faces
                .iter()
                .map(|face| bounds(face.surface.control_points.iter().flatten()))
                .collect(),
            edge_bounds: model
                .edges
                .iter()
                .map(|edge| bounds(edge.curve.control_points.iter()))
                .collect(),
        }
    }

    fn face(&self, index: usize) -> Option<&Patch<'m>> {
        self.faces[index]
            .get_or_init(|| Patch::new(self.model, index))
            .as_ref()
    }

    fn edge(&self, index: usize) -> Option<&Strand<'m>> {
        self.edges[index]
            .get_or_init(|| Strand::new(&self.model.edges[index], self.spans[index]))
            .as_ref()
    }

    /// Pairs of a face here and one of the listed source faces that share an
    /// open part of one surface.
    pub(super) fn shared_faces(&self, source: &Pieces, listed: &[usize]) -> Vec<[usize; 2]> {
        close_pairs(&self.face_bounds, &source.face_bounds, listed)
            .into_iter()
            .filter(|&[mine, other]| {
                self.face(mine)
                    .zip(source.face(other))
                    .is_some_and(|(mine, other)| mine.overlaps(other))
            })
            .collect()
    }

    /// Pairs of a straight edge here and one of the source on exactly one line
    /// that overlap, however little.
    pub(super) fn collinear_edges(&self, source: &Pieces) -> Vec<[usize; 2]> {
        let all: Vec<_> = (0..source.edge_bounds.len()).collect();
        close_pairs(&self.edge_bounds, &source.edge_bounds, &all)
            .into_iter()
            .filter(|&[mine, other]| {
                self.model.edge_overlap(
                    &self.model.edges[mine],
                    source.model,
                    &source.model.edges[other],
                )
            })
            .collect()
    }

    /// Pairs of an edge here and one of the listed source edges that share a
    /// stretch of one curve.
    pub(super) fn shared_edges(&self, source: &Pieces, listed: &[usize]) -> Vec<[usize; 2]> {
        close_pairs(&self.edge_bounds, &source.edge_bounds, listed)
            .into_iter()
            .filter(|&[mine, other]| {
                self.edge(mine)
                    .zip(source.edge(other))
                    .is_some_and(|(mine, other)| mine.overlaps(other))
            })
            .collect()
    }
}

impl Model {
    /// Whether every face is one of the sources' faces or made of them.
    fn follows(&self, sources: &[&Model]) -> bool {
        let mut children = HashMap::<TopoId, Vec<TopoId>>::new();
        for change in &self.1.change_set.changes {
            for parent in &change.parents {
                children.entry(*parent).or_default().extend(&change.children);
            }
        }
        let mut open: Vec<TopoId> = sources
            .iter()
            .flat_map(|source| source.1.faces.iter().copied())
            .collect();
        let mut known: HashSet<TopoId> = open.iter().copied().collect();
        while let Some(id) = open.pop() {
            for &child in children.get(&id).into_iter().flatten() {
                if known.insert(child) {
                    open.push(child);
                }
            }
        }
        self.1.faces.iter().all(|face| known.contains(face))
    }

    /// Finds the sources of the entities when the route that built the model
    /// left a face without any.
    pub(crate) fn with_sources(self, sources: &[&Model]) -> Self {
        if self.follows(sources) {
            return self;
        }
        let mut traced = self.clone();
        traced.inherit_topology_ids(sources);
        // The identities change, what is known about the entities does not.
        let renamed: HashMap<TopoId, TopoId> = self
            .identity_groups()
            .into_iter()
            .zip(traced.identity_groups())
            .flat_map(|((_, old), (_, new))| old.iter().copied().zip(new.iter().copied()))
            .collect();
        let name = |id: &TopoId| renamed.get(id).copied().unwrap_or(*id);
        traced.1.local_tolerances_mm = self
            .1
            .local_tolerances_mm
            .iter()
            .map(|(id, tolerance)| (name(id), *tolerance))
            .collect();
        traced.1.sewed_edges = self.1.sewed_edges.iter().map(name).collect();
        if traced.validate().is_ok() {
            traced
        } else {
            self
        }
    }
}

pub(super) fn bounds<'a>(points: impl Iterator<Item = &'a Vec<f64>>) -> Bounds {
    let mut out = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for point in points {
        for axis in 0..3.min(point.len()) {
            out[0][axis] = out[0][axis].min(point[axis]);
            out[1][axis] = out[1][axis].max(point[axis]);
        }
    }
    out
}

/// Largest distance of a coordinate from the origin: the scale of its rounding.
pub(super) fn size(bounds: &Bounds) -> f64 {
    bounds
        .iter()
        .flatten()
        .map(|value| value.abs())
        .fold(0., f64::max)
}

/// Pairs whose boxes meet, by a sweep along the first axis.
fn close_pairs(mine: &[Bounds], others: &[Bounds], listed: &[usize]) -> Vec<[usize; 2]> {
    let mut order: Vec<usize> = (0..mine.len()).collect();
    order.sort_by(|&a, &b| mine[a][0][0].total_cmp(&mine[b][0][0]));
    let mut pairs = Vec::new();
    for &other in listed {
        let slack = ROUNDING * size(&others[other]);
        let [low, high] = others[other];
        for &index in &order {
            let [from, to] = mine[index];
            if from[0] > high[0] + slack {
                break;
            }
            if (0..3).all(|axis| from[axis] <= high[axis] + slack && low[axis] <= to[axis] + slack)
            {
                pairs.push([index, other]);
            }
        }
    }
    pairs
}

pub(super) fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|axis| a[axis] - b[axis])
}
pub(super) fn dot(a: Point, b: Point) -> f64 {
    (0..3).map(|axis| a[axis] * b[axis]).sum()
}
pub(super) fn distance(a: Point, b: Point) -> f64 {
    let between = sub(a, b);
    dot(between, between).sqrt()
}
