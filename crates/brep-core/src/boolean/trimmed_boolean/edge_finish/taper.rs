//! A round whose radius changes along a straight edge or an arc.
//!
//! Every section across the edge is the same up to its size. Along a straight edge the new
//! face is a cone with its tip on the line of the edge. Around an arc the size is even in
//! the parameter of its quarters, which keeps the face rational. Both walls are straight in
//! the section, so the face touches them like a round of one radius.
use super::*;
use crate::parts::analytic::revolve_sized::Growth;

/// Share of the largest radius below which a section counts as a point.
const TIP: f64 = 1e-3;

impl Run {
    /// Size of the section at a place along the run; the largest radius is one.
    pub(super) fn size_at(&self, s: f64) -> f64 {
        if let Some(law) = self.growth() {
            return law.size(s).max(0.);
        }
        self.sizes
            .map_or(1., |[a, b]| (a + (b - a) * s / self.extent).max(0.))
    }

    /// The change of the section of an arc.
    pub(super) fn growth(&self) -> Option<Growth> {
        self.sizes
            .filter(|_| self.frame.turned)
            .map(|sizes| Growth {
                at: self.corner.at,
                extent: self.extent,
                sizes,
            })
    }

    /// Refuse a tool between two places where its section would vanish.
    pub(super) fn grown(&self, ends: [f64; 2]) -> Result<()> {
        if ends.iter().any(|s| self.size_at(*s) < TIP) {
            return Err(refused(
                "The radius runs out at the end of the edge; choose a smaller difference",
            ));
        }
        Ok(())
    }

    /// A point of the section at another size.
    pub(super) fn sized(&self, p: Uv, size: f64) -> Uv {
        if self.sizes.is_none() {
            return p;
        }
        let at = self.corner.at;
        [0, 1].map(|k| at[k] + size * (p[k] - at[k]))
    }

    /// The prism over the largest section with every section at its own size.
    pub(super) fn tapered(&self, mut prism: Model) -> Result<Model> {
        if self.sizes.is_none() {
            return Ok(prism);
        }
        let points = || prism.vertices.iter().map(|v| v.point[2]);
        let ends = [
            points().fold(f64::INFINITY, f64::min),
            points().fold(f64::NEG_INFINITY, f64::max),
        ];
        self.grown(ends)?;
        let put = |p: &mut [f64]| {
            let [x, y] = self.sized([p[0], p[1]], self.size_at(p[2]));
            (p[0], p[1]) = (x, y);
        };
        prism.vertices.iter_mut().for_each(|v| put(&mut v.point));
        for edge in &mut prism.edges {
            edge.curve.control_points.iter_mut().for_each(|p| put(p));
        }
        let body = &mut *prism;
        for face in &mut body.faces {
            let net = &mut face.surface.control_points;
            let (from, to) = (net[0][0].clone(), net[net.len() - 1][0].clone());
            let (low, high) = (net[0][0][2], net[0][net[0].len() - 1][2]);
            let stays = |p: &[f64]| (0..2).all(|k| (p[k] - self.corner.at[k]).abs() <= 1e-12);
            if net.len() > 2 || low == high || !(stays(&from) || stays(&to)) {
                net.iter_mut().flatten().for_each(|p| put(p));
                continue;
            }
            // A side in a wall gets an even plane; its boundary gets the slope.
            let at = self.corner.at;
            let widest = ends.map(|s| self.size_at(s)).into_iter().fold(0., f64::max);
            for p in net.iter_mut().flatten() {
                let [x, y] = self.sized([p[0], p[1]], widest);
                (p[0], p[1]) = (x, y);
            }
            let first =
                (from[0] - at[0]).hypot(from[1] - at[1]) < (to[0] - at[0]).hypot(to[1] - at[1]);
            for c in &mut body.loops[face.outer].coedges {
                for q in &mut c.pcurve.control_points {
                    let size = self.size_at(low + (high - low) * q[1]) / widest;
                    q[0] = if first {
                        size * q[0]
                    } else {
                        1. - size * (1. - q[0])
                    };
                }
            }
        }
        prism.validate()?;
        Ok(prism)
    }
}

/// The one edge whose radius changes.
pub(super) fn chosen(wanted: &BTreeMap<usize, usize>) -> Result<usize> {
    let mut edges = wanted.keys();
    match (edges.next(), edges.next()) {
        (Some(edge), None) => Ok(*edge),
        _ => Err(refused("A radius that changes takes one edge at a time")),
    }
}

/// Give the run of the chosen edge its radii. The runs that go on smoothly from its ends
/// keep the radius that it has there.
pub(super) fn shape(
    tool: &Tool,
    runs: &mut [Run],
    links: &BTreeSet<usize>,
    (edge, radii): (usize, [f64; 2]),
) -> Result<()> {
    let at = (runs.iter().position(|r| r.edges.contains(&edge)))
        .ok_or_else(|| refused("Choose an edge of the body"))?;
    let run = &mut runs[at];
    let named = |text: &str| crate::refusal::at_edges(refused(text), [edge]);
    if run.closed {
        return Err(named("A radius that changes needs an edge with two ends"));
    }
    if !run.corner.straight() {
        return Err(named(
            "A radius that changes needs flat faces beside a straight edge, and a flat face, a cylinder or a cone beside an arc",
        ));
    }
    let mut radii = radii;
    if dot(span(tool.model, edge)?.axis, run.frame.axis) < 0. {
        radii.reverse();
    }
    run.sizes = Some(radii.map(|r| r / radii[0].max(radii[1])));
    let mut open = vec![(run.tips[0], radii[0]), (run.tips[1], radii[1])];
    while let Some((vertex, radius)) = open.pop() {
        if !links.contains(&vertex) {
            continue;
        }
        for (i, run) in runs.iter_mut().enumerate() {
            if i == at || !run.tips.contains(&vertex) {
                continue;
            }
            match run.even {
                Some(known) if (known - radius).abs() > 1e-12 * radius => {
                    return Err(named(
                        "The edges go around smoothly from one end of the chosen edge to the other; they need one radius",
                    ));
                }
                Some(_) => {}
                None => {
                    run.even = Some(radius);
                    open.extend(run.tips.map(|v| (v, radius)));
                }
            }
        }
    }
    Ok(())
}
