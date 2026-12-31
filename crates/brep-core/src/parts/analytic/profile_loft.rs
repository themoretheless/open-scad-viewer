//! Ruled lofts between sections of general rational curves. Tilted planes are
//! reduced to parallel ones in `planes`.
//!
//! The boundaries of all stations are cut into the same number of pieces and
//! joined by straight rulings. At every height between two stations the
//! section is the blend of the two boundaries at the ends of the rulings. It is
//! proved simple in one of two ways. Seen from the blend of two inner points it
//! only ever turns one way, once around. Or every two neighbouring parts of it
//! run along one direction and all other parts are kept apart by subdivision.
//! Holes are proved clear of every other boundary by the same subdivision.
use super::*;

mod branching;
mod matching;
mod planes;
use crate::profile::blend_proofs::{
    P2, Piece, difference, refused, side, standard, stay_apart, stays_simple, turns_one_way,
};
pub use branching::branching_loft;
use matching::Matching;
use planes::{Images, face_along, layers_apart};
pub use planes::{LoftPlane, LoftSection};

/// Boundaries of one station in the coordinates of its plane. All planes face
/// along the loft, and their axes follow each other without a twist.
pub struct LoftStation {
    pub loops: Vec<Vec<Curve>>,
    pub plane: LoftPlane,
}

const MAX_FACES: usize = 256;
const MAX_PROOF_CELLS: usize = 200_000;
/// Joints of different stations closer than this part of a turn are one ruling.
const SAME_JOINT: f64 = 1e-6;

/// Counterclockwise boundary of a station with what the matching needs.
struct Ring {
    spans: Vec<Curve>,
    centre: P2,
    /// Position of every span start along the boundary, over the period.
    joints: Vec<f64>,
    by_angle: bool,
}

fn point(curve: &Curve, t: f64) -> Result<P2> {
    let p = curve.evaluate(t)?.point;
    Ok([p[0], p[1]])
}

impl Ring {
    fn new(spans: Vec<Curve>) -> Result<Self> {
        const STEPS: usize = 32;
        let mut outline = Vec::with_capacity(spans.len() * STEPS);
        for span in &spans {
            for i in 0..STEPS {
                outline.push(point(span, i as f64 / STEPS as f64)?);
            }
        }
        // Relative to a boundary point, which keeps far sections accurate.
        let o = outline[0];
        let (mut area, mut centre) = (0., [0.; 2]);
        for (i, p) in outline.iter().enumerate() {
            let (p, q) = (
                difference(*p, o),
                difference(outline[(i + 1) % outline.len()], o),
            );
            let part = side(p, q);
            area += part;
            for k in 0..2 {
                centre[k] += part * (p[k] + q[k]) / 3.;
            }
        }
        if area.is_nan() || area <= 0. {
            return Err(refused("A loft section has no area"));
        }
        Ok(Self {
            spans,
            centre: [o[0] + centre[0] / area, o[1] + centre[1] / area],
            joints: Vec::new(),
            by_angle: false,
        })
    }

    /// Spans that start at a corner of the boundary.
    fn corners(&self) -> Result<Vec<usize>> {
        let count = self.spans.len();
        let mut corners = Vec::new();
        for i in 0..count {
            let slope = |span: &Curve, t| -> Result<P2> {
                let d = span.evaluate(t)?.d1;
                let d = d.ok_or_else(|| refused("A loft section has a singular joint"))?;
                Ok([d[0], d[1]])
            };
            let a = slope(&self.spans[(i + count - 1) % count], 1.)?;
            let b = slope(&self.spans[i], 0.)?;
            let size = a[0].hypot(a[1]) * b[0].hypot(b[1]);
            if side(a, b).abs() > 1e-6 * size || a[0] * b[0] + a[1] * b[1] < 0. {
                corners.push(i);
            }
        }
        Ok(corners)
    }

    /// Start the boundary at another span.
    fn start_at(&mut self, span: usize) {
        self.spans.rotate_left(span);
    }

    /// Positions by the way travelled between corners: the whole part counts
    /// the corners passed.
    fn place_by_corners(&mut self, corners: &[usize]) -> Result<()> {
        let mut lengths = Vec::with_capacity(self.spans.len());
        for span in &self.spans {
            lengths.push(travel(span)?.last().copied().unwrap_or(0.));
        }
        self.joints = vec![0.; self.spans.len()];
        for (index, &from) in corners.iter().enumerate() {
            let to = corners.get(index + 1).copied().unwrap_or(self.spans.len());
            let whole: f64 = lengths[from..to].iter().sum();
            let mut passed = 0.;
            for i in from..to {
                self.joints[i] = index as f64 + passed / whole;
                passed += lengths[i];
            }
        }
        self.by_angle = false;
        Ok(())
    }

    /// Positions by the direction from the centre, over one turn.
    fn place_by_angle(&mut self) -> Result<()> {
        self.joints = self
            .spans
            .iter()
            .map(|span| {
                let p = difference(point(span, 0.)?, self.centre);
                Ok((p[1].atan2(p[0]) / std::f64::consts::TAU).rem_euclid(1.))
            })
            .collect::<Result<_>>()?;
        self.by_angle = true;
        Ok(())
    }

    /// Parameter of `span` that lies `part` of the period behind its start.
    fn locate(&self, span: usize, part: f64, width: f64) -> Result<f64> {
        let curve = &self.spans[span];
        if self.by_angle {
            let start = difference(point(curve, 0.)?, self.centre);
            let (mut low, mut high) = (0., 1.);
            for _ in 0..60 {
                let middle = (low + high) / 2.;
                let p = difference(point(curve, middle)?, self.centre);
                let dot = start[0] * p[0] + start[1] * p[1];
                let turned = (side(start, p).atan2(dot) / std::f64::consts::TAU).rem_euclid(1.);
                // Rounding can put a point at the start just short of it.
                if turned > part && !(middle < 0.5 && turned > 1. - 1e-9) {
                    high = middle;
                } else {
                    low = middle;
                }
            }
            return Ok((low + high) / 2.);
        }
        let table = travel(curve)?;
        let goal = part / width * table[table.len() - 1];
        let i = table
            .partition_point(|l| *l <= goal)
            .clamp(1, table.len() - 1);
        let local = (goal - table[i - 1]) / (table[i] - table[i - 1]);
        Ok((i as f64 - 1. + local) / (table.len() - 1) as f64)
    }

    /// The boundary cut at the given positions, which hold all of its joints.
    fn cut(&self, cuts: &[f64], period: f64) -> Result<Vec<Piece>> {
        let ahead = |from: f64, to: f64| (to - from).rem_euclid(period);
        let near = |a: f64, b: f64| {
            let d = ahead(a, b);
            d.min(period - d) <= SAME_JOINT
        };
        let count = self.spans.len();
        let mut pieces: Vec<Option<Piece>> = vec![None; cuts.len()];
        for (i, span) in self.spans.iter().enumerate() {
            let start = self.joints[i];
            let end = self.joints[(i + 1) % count];
            let width = match ahead(start, end) {
                0. if count == 1 => period,
                width => width,
            };
            let first = cuts
                .iter()
                .position(|c| near(*c, start))
                .ok_or_else(|| refused("Loft joints are too close to match"))?;
            let mut parameters = vec![0.];
            for step in 1..=cuts.len() {
                let cut = cuts[(first + step) % cuts.len()];
                if near(cut, end) {
                    break;
                }
                let part = ahead(start, cut);
                if part >= width {
                    return Err(refused("A loft section does not turn one way"));
                }
                parameters.push(self.locate(i, part, width)?);
            }
            parameters.push(1.);
            if parameters.windows(2).any(|p| p[1] - p[0] < 1e-9) {
                return Err(refused("Loft joints are too close to match"));
            }
            for (step, p) in parameters.windows(2).enumerate() {
                let piece = if p == [0., 1.] {
                    span.clone()
                } else {
                    span.trim(p[0], p[1])?
                };
                pieces[(first + step) % cuts.len()] = Some(standard(&piece));
            }
        }
        pieces
            .into_iter()
            .map(|p| p.ok_or_else(|| refused("Loft joints are too close to match")))
            .collect()
    }
}

/// Way travelled along a span at even steps of its parameter.
fn travel(span: &Curve) -> Result<Vec<f64>> {
    const STEPS: usize = 64;
    let mut table = vec![0.; STEPS + 1];
    let mut from = point(span, 0.)?;
    for i in 1..=STEPS {
        let to = point(span, i as f64 / STEPS as f64)?;
        table[i] = table[i - 1] + (to[0] - from[0]).hypot(to[1] - from[1]);
        from = to;
    }
    Ok(table)
}

fn elevate(mut piece: Piece, degree: usize) -> Piece {
    while piece.len() <= degree {
        let n = piece.len() as f64;
        let mut next = vec![piece[0]];
        for i in 1..piece.len() {
            let part = i as f64 / n;
            next.push(std::array::from_fn(|k| {
                part * piece[i - 1][k] + (1. - part) * piece[i][k]
            }));
        }
        next.push(piece[piece.len() - 1]);
        piece = next;
    }
    piece
}

/// Oriented outer boundary and holes of a station, all counterclockwise.
fn station_rings(loops: &[Vec<Curve>], tolerance: f64) -> Result<Vec<Ring>> {
    let mut regions = station_regions(loops, tolerance)?;
    match (regions.pop(), regions.is_empty()) {
        (Some(only), true) => Ok(only),
        _ => Err(refused("Every loft section must be one region")),
    }
}

/// The same for every region of a station.
fn station_regions(loops: &[Vec<Curve>], tolerance: f64) -> Result<Vec<Vec<Ring>>> {
    use crate::bezier_profile;
    let mut spans = Vec::with_capacity(loops.len());
    for wire in loops {
        let mut own = single_spans(wire, 0)?;
        bezier_profile::close_ends(&mut own, tolerance);
        spans.push(own);
    }
    let general = spans
        .iter()
        .flatten()
        .any(|curve| bezier_profile::requires_general(curve, tolerance));
    let components = if general {
        let proved = bezier_profile::one_way_spans(&spans, tolerance)?;
        let (components, depths) = bezier_profile::classify_components(&proved, tolerance)?;
        for ((wire, proved), depth) in spans.iter_mut().zip(&proved).zip(depths) {
            let area = bezier_profile::validate_single_wire(proved, tolerance)?;
            if (area > 0.) != (depth % 2 == 0) {
                *wire = wire
                    .iter()
                    .rev()
                    .map(Curve::reverse)
                    .collect::<Result<_>>()?;
            }
        }
        components
    } else {
        spans = planar_trim::orient_even_odd(&spans, tolerance)?;
        planar_trim::components(&spans, tolerance)?
    };
    let region = |(outer, holes): &(usize, Vec<usize>)| {
        std::iter::once(outer)
            .chain(holes)
            .enumerate()
            .map(|(i, &index)| {
                let wire = &spans[index];
                Ring::new(if i == 0 {
                    wire.clone()
                } else {
                    wire.iter()
                        .rev()
                        .map(Curve::reverse)
                        .collect::<Result<_>>()?
                })
            })
            .collect()
    };
    components.iter().map(region).collect()
}

/// Boundary and holes of the one region of a profile, with the material on their left and
/// at least three spans each.
pub(super) fn material_wires(loops: &[Vec<Curve>], tolerance: f64) -> Result<Vec<Vec<Curve>>> {
    let rings = station_rings(loops, tolerance)
        .map_err(|e| Error::new(e.code, e.message.replace("loft section", "profile")))?;
    let wire = |(i, ring): (usize, Ring)| {
        let mut spans = single_spans(&ring.spans, 3)?;
        if i > 0 {
            spans.reverse();
            spans = spans.iter().map(Curve::reverse).collect::<Result<_>>()?;
        }
        Ok(spans)
    };
    rings.into_iter().enumerate().map(wire).collect()
}

/// Pair every hole with the nearest one of the previous station, as seen from
/// the centres of the outer boundaries.
fn match_holes(previous: &[Ring], rings: Vec<Ring>) -> Vec<Ring> {
    let mut rest = rings;
    let outer = rest.remove(0);
    let (from, to) = (previous[0].centre, outer.centre);
    let mut matched = vec![outer];
    for ring in &previous[1..] {
        let place = difference(ring.centre, from);
        let distance = |other: &Ring| {
            let p = difference(difference(other.centre, to), place);
            p[0].hypot(p[1])
        };
        if let Some(best) =
            (0..rest.len()).min_by(|&a, &b| distance(&rest[a]).total_cmp(&distance(&rest[b])))
        {
            matched.push(rest.remove(best));
        }
    }
    matched
}

/// Cut one boundary of all stations into matching pieces of one degree and
/// prove the sections between them simple.
fn match_pieces(
    rings: &mut [Ring],
    planes: &[&LoftPlane],
    matching: Matching,
    cells: &mut usize,
) -> Result<Vec<Vec<Piece>>> {
    let period = matching::place(rings, matching)?;
    let mut cuts: Vec<f64> = Vec::new();
    for joint in rings.iter().flat_map(|ring| &ring.joints) {
        if !cuts.iter().any(|c| {
            let d = (joint - c).rem_euclid(period);
            d.min(period - d) <= SAME_JOINT
        }) {
            cuts.push(*joint);
        }
    }
    cuts.sort_by(f64::total_cmp);
    // Two pieces between the same vertices would be one edge.
    while cuts.len() < 3 {
        let count = cuts.len();
        cuts = (0..count)
            .flat_map(|i| {
                let gap = (cuts[(i + 1) % count] - cuts[i]).rem_euclid(period);
                let gap = if count == 1 { period } else { gap };
                [cuts[i], (cuts[i] + gap / 2.).rem_euclid(period)]
            })
            .collect();
        cuts.sort_by(f64::total_cmp);
    }
    let mut stations = rings
        .iter()
        .map(|ring| ring.cut(&cuts, period))
        .collect::<Result<Vec<_>>>()?;
    for i in 0..cuts.len() {
        let degree = stations.iter().map(|s| s[i].len() - 1).max().unwrap_or(1);
        for station in &mut stations {
            station[i] = elevate(std::mem::take(&mut station[i]), degree);
        }
    }
    for ((pair, rings), planes) in stations
        .windows(2)
        .zip(rings.windows(2))
        .zip(planes.windows(2))
    {
        let images = Images::new([planes[0], planes[1]], [&pair[0], &pair[1]])?;
        let [a, b] = [0, 1].map(|side| {
            let pieces = pair[side].iter().map(|p| images.piece(side, p));
            pieces.collect::<Vec<_>>()
        });
        let [ca, cb] = [0, 1].map(|side| images.centre(side, &rings[side]));
        let turned = a
            .iter()
            .zip(&b)
            .try_for_each(|(a, b)| turns_one_way(a, ca, b, cb, cells));
        if turned.is_err() {
            stays_simple(&a, &b, cells)?;
        }
    }
    Ok(stations)
}

fn curve(piece: &Piece, place: impl Fn(P2) -> Vec<f64>) -> Curve {
    let n = piece.len();
    Curve {
        degree: n - 1,
        knots: [vec![0.; n], vec![1.; n]].concat(),
        control_points: piece
            .iter()
            .map(|p| place([p[0] / p[2], p[1] / p[2]]))
            .collect(),
        weights: piece.iter().map(|p| p[2]).collect(),
        periodic: false,
    }
}

/// Planes that face along the loft, and the outline of every section in space,
/// counterclockwise in its plane.
pub(super) fn outer_outlines(
    sections: &[LoftSection],
    tolerance: f64,
) -> Result<(Vec<LoftPlane>, Vec<Vec<Curve>>)> {
    let mut outlines = Vec::with_capacity(sections.len());
    let stations = face_along(sections, tolerance)?;
    for station in &stations {
        let mut rings = station_rings(&station.loops, tolerance)?;
        if rings.len() > 1 {
            return Err(refused("A smooth loft takes sections without holes"));
        }
        let mut spans = rings.swap_remove(0).spans;
        for p in spans.iter_mut().flat_map(|c| &mut c.control_points) {
            *p = station.plane.place([p[0], p[1]]).to_vec();
        }
        outlines.push(spans);
    }
    Ok((stations.into_iter().map(|s| s.plane).collect(), outlines))
}

/// Solid through sections in planes of any directions, in the order given.
pub fn profile_loft_in_planes(sections: &[LoftSection], tolerance: f64) -> Result<Model> {
    if !(2..=64).contains(&sections.len()) {
        return Err(refused("Loft requires 2..64 sections"));
    }
    profile_loft(&face_along(sections, tolerance)?, tolerance)
}

/// Solid between two or more sections, joined by straight rulings. Boundaries
/// with equally many corners are joined corner to corner, others along equal
/// directions from their centres or, failing that, at their nearest corners.
/// Every section must lie ahead of the one before it, and that one behind it.
pub fn profile_loft(stations: &[LoftStation], tolerance: f64) -> Result<Model> {
    if !(2..=64).contains(&stations.len()) {
        return Err(refused("Loft requires 2..64 sections"));
    }
    let planes: Vec<_> = stations.iter().map(|s| &s.plane).collect();
    if !planes.iter().all(|p| p.is_valid()) {
        return Err(refused("Loft planes need orthonormal axes"));
    }
    let mut rings: Vec<Vec<Ring>> = Vec::with_capacity(stations.len());
    for station in stations {
        let next = station_rings(&station.loops, tolerance)?;
        let next = match rings.last() {
            Some(previous) if previous.len() != next.len() => {
                return Err(refused("Loft sections must have equally many holes"));
            }
            Some(previous) => match_holes(previous, next),
            None => next,
        };
        rings.push(next);
    }
    let mut cells = MAX_PROOF_CELLS;
    // pieces[boundary][station][piece]
    let mut pieces = Vec::with_capacity(rings[0].len());
    for _ in 0..rings[0].len() {
        let mut one: Vec<Ring> = rings.iter_mut().map(|r| r.remove(0)).collect();
        let mut attempt = |matching| {
            // What a failed attempt spent does not count against the next.
            let mut left = cells;
            let matched = match_pieces(&mut one, &planes, matching, &mut left);
            matched.map(|matched| (matched, left))
        };
        let (matched, left) = attempt(Matching::Corners)
            .or_else(|_| attempt(Matching::Directions))
            .or_else(|_| attempt(Matching::Nearest))?;
        cells = left;
        pieces.push(matched);
    }
    let faces: usize = pieces.iter().map(|b| b[0].len()).sum();
    if faces * (stations.len() - 1) + 2 > MAX_FACES {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Ruled loft exceeds 256 faces",
        ));
    }
    for layer in 0..stations.len() - 1 {
        let whole = |station: usize| -> Vec<Piece> {
            let all = pieces.iter().flat_map(|b| &b[station]);
            all.cloned().collect()
        };
        let sections = [whole(layer), whole(layer + 1)];
        let images = Images::new(
            [planes[layer], planes[layer + 1]],
            [&sections[0], &sections[1]],
        )?;
        let walls: Vec<Vec<[Piece; 2]>> = pieces
            .iter()
            .map(|b| {
                let ends = b[layer].iter().zip(&b[layer + 1]);
                ends.map(|(p, q)| [images.piece(0, p), images.piece(1, q)])
                    .collect()
            })
            .collect();
        for (i, a) in walls.iter().enumerate() {
            for a in a {
                for b in walls[i + 1..].iter().flatten() {
                    stay_apart([&a[0], &a[1]], [&b[0], &b[1]], &mut cells)?;
                }
            }
        }
    }
    let points: Vec<Vec<[f64; 3]>> = (0..stations.len())
        .map(|station| {
            let controls = pieces.iter().flat_map(|b| b[station].iter().flatten());
            controls
                .map(|p| planes[station].place([p[0] / p[2], p[1] / p[2]]))
                .collect()
        })
        .collect();
    layers_apart(&planes, &points)?;
    // Holes run the other way, with the material on their left.
    for boundary in &mut pieces[1..] {
        for station in boundary {
            station.reverse();
            for piece in station {
                piece.reverse();
            }
        }
    }
    build(&pieces, stations, tolerance)
}

fn build(pieces: &[Vec<Vec<Piece>>], stations: &[LoftStation], tolerance: f64) -> Result<Model> {
    let mut build = Builder::new();
    build.model.tolerance_mm = tolerance;
    let mut caps = [Vec::new(), Vec::new()];
    for boundary in pieces {
        let spatial = |station: usize, i: usize| {
            let plane = &stations[station].plane;
            curve(&boundary[station][i], |p| plane.place(p).to_vec())
        };
        let count = boundary[0].len();
        let ids: Vec<Vec<usize>> = (0..stations.len())
            .map(|station| {
                (0..count)
                    .map(|i| {
                        let p = spatial(station, i).control_points[0].clone();
                        let id = build.model.vertices.len();
                        build.model.vertices.push(Vertex {
                            point: [p[0], p[1], p[2]],
                        });
                        id
                    })
                    .collect()
            })
            .collect();
        for layer in 0..stations.len() - 1 {
            for i in 0..count {
                let j = (i + 1) % count;
                let (a, b) = (spatial(layer, i), spatial(layer + 1, i));
                let corners = [
                    ids[layer][i],
                    ids[layer][j],
                    ids[layer + 1][j],
                    ids[layer + 1][i],
                ];
                let place = corners.map(|id| build.model.vertices[id].point.to_vec());
                let surface = Surface {
                    degree_u: a.degree,
                    degree_v: 1,
                    knots_u: a.knots.clone(),
                    knots_v: vec![0., 0., 1., 1.],
                    control_points: a
                        .control_points
                        .iter()
                        .zip(&b.control_points)
                        .map(|(a, b)| vec![a.clone(), b.clone()])
                        .collect(),
                    weights: a
                        .weights
                        .iter()
                        .zip(&b.weights)
                        .map(|(a, b)| vec![*a, *b])
                        .collect(),
                    periodic_u: false,
                    periodic_v: false,
                };
                let [p, q, r, s] = place;
                build.rectangular_patch(
                    surface,
                    corners,
                    [a, line(q, r.clone()), reversed(b), line(s, p)],
                );
            }
        }
        caps[0].push(ids[0].clone());
        caps[1].push(ids[stations.len() - 1].clone());
    }
    for (caps, station) in caps.iter().zip([0, stations.len() - 1]) {
        let place = |x: f64, y: f64| stations[station].plane.place([x, y]).to_vec();
        let outer: Vec<Curve> = pieces[0][station]
            .iter()
            .map(|p| curve(p, |p| p.to_vec()))
            .collect();
        let (min, max) = profile_control_bounds(&outer);
        let mut wires = Vec::with_capacity(pieces.len());
        for (boundary, ids) in pieces.iter().zip(caps) {
            let coedges = boundary[station]
                .iter()
                .enumerate()
                .map(|(i, piece)| {
                    build.coedge(
                        ids[i],
                        ids[(i + 1) % ids.len()],
                        curve(piece, |p| place(p[0], p[1])),
                        curve(piece, |p| {
                            (0..2)
                                .map(|k| (p[k] - min[k]) / (max[k] - min[k]))
                                .collect()
                        }),
                    )
                })
                .collect();
            wires.push(build.wire(coedges));
        }
        let holes = wires.split_off(1);
        build.face(
            Surface {
                degree_u: 1,
                degree_v: 1,
                knots_u: vec![0., 0., 1., 1.],
                knots_v: vec![0., 0., 1., 1.],
                control_points: vec![
                    vec![place(min[0], min[1]), place(min[0], max[1])],
                    vec![place(max[0], min[1]), place(max[0], max[1])],
                ],
                weights: vec![vec![1., 1.], vec![1., 1.]],
                periodic_u: false,
                periodic_v: false,
            },
            wires[0],
            holes,
            station == 0,
        );
    }
    build.finish()
}

#[cfg(test)]
#[path = "../../tests/profile_loft_tests.rs"]
mod tests;
