//! Closed exact graph columns and their bounded algebraic lens intersection.
use super::*;
#[derive(Clone, Debug)]
pub struct GraphSlab {
    carriers: [Surface; 2],
}
pub(super) fn difference(a: &[Bi; 4], b: &[Bi; 4], w: &mut Work) -> Result<Bi> {
    sum(
        &product(&a[2], &b[3], w)?,
        &scale(&product(&b[2], &a[3], w)?, &-Q::one()),
    )
}
impl GraphSlab {
    /// Material over the upper carrier's closed normalized triangle, between
    /// lower and upper graphs. The vertical column map has a strictly positive
    /// Jacobian; ruled side boundaries are part of this exact source solid.
    pub fn new(lower: Surface, upper: Surface) -> Result<Self> {
        let mut work = Work::default();
        let aligned = align(&upper, &lower, &mut work)?;
        if !polynomial::positive(
            &difference(&aligned.powers[0], &aligned.powers[1], &mut work)?,
            &mut work,
        )? {
            return Err(fail("Graph slab thickness is not proved strictly positive"));
        }
        Ok(Self {
            carriers: [lower, upper],
        })
    }
    pub fn lower(&self) -> &Surface {
        &self.carriers[0]
    }
    pub fn upper(&self) -> &Surface {
        &self.carriers[1]
    }
    /// Evaluate one of the three oriented ruled closure faces at exact
    /// rational coordinates. Side indices traverse (0,0), (1,0), (0,1).
    /// The second parameter runs from the lower to the upper cap.
    pub fn evaluate_side_rational(
        &self,
        side: usize,
        along: &ExactRatio,
        height: &ExactRatio,
    ) -> Result<[ExactRatio; 3]> {
        evaluate_ruled_face(self.upper(), self.lower(), side, along, height)
    }

    pub fn reverify(&self) -> Result<()> {
        Self::new(self.lower().clone(), self.upper().clone()).map(|_| ())
    }
}
// When the first footprint is contained in the second one and no envelope
// switches, every intersection column has endpoints lower B and upper A.
fn ordered_overlap(a: &GraphSlab, b: &GraphSlab, work: &mut Work) -> Result<Bi> {
    a.reverify()?;
    b.reverify()?;
    let al = align(a.upper(), a.lower(), work)?;
    let bl = align(a.upper(), b.lower(), work)?;
    let bu = align(a.upper(), b.upper(), work)?;
    if !contains_triangle(&bu) {
        return Err(fail(
            "Graph slab footprints require an additional exact planar overlay",
        ));
    }
    let lower_gap = difference(&bl.powers[1], &al.powers[1], work)?;
    let upper_gap = difference(&bu.powers[1], &al.powers[0], work)?;
    if !nonnegative(&lower_gap, work)? || !nonnegative(&upper_gap, work)? {
        return Err(fail("Graph slab intersection envelope order is unproved"));
    }
    difference(&bl.powers[0], &bl.powers[1], work)
}

pub(super) fn nonnegative(gap: &Bi, work: &mut Work) -> Result<bool> {
    Ok(gap.is_empty() || polynomial::positive(gap, work)?)
}

pub(super) fn contains_triangle(aligned: &AlignedCarriers) -> bool {
    // Containment in the second triangle, including its diagonal boundary.
    (0..3).all(|corner| {
        let [u, v] = aligned.maps[1].each_ref().map(|row| {
            if corner == 0 {
                row[0].clone()
            } else {
                &row[0] + &row[corner]
            }
        });
        u >= Q::zero() && v >= Q::zero() && u + v <= Q::one()
    })
}

impl GraphSlab {
    /// Sufficient containment proof for a closed algebraic region. It bounds
    /// both original caps on their common triangle, including unselected cells.
    pub(crate) fn contains_region(&self, region: &AlgebraicRegionBrep) -> Result<bool> {
        let [upper, lower] = region.carriers();
        let mut work = Work::default();
        let cap_to_upper = align(upper, self.upper(), &mut work)?;
        if !contains_triangle(&cap_to_upper) {
            return Ok(false);
        }
        let cap_to_lower = align(upper, self.lower(), &mut work)?;
        let region_caps = align(upper, lower, &mut work)?;
        let lower_gap = difference(&region_caps.powers[1], &cap_to_lower.powers[1], &mut work)?;
        let upper_gap = difference(&cap_to_upper.powers[1], &region_caps.powers[0], &mut work)?;
        Ok(nonnegative(&lower_gap, &mut work)? && nonnegative(&upper_gap, &mut work)?)
    }
}

/// A strictly positive overlap across the entire first triangle keeps all
/// three ruled side boundaries of a graph slab.
pub(crate) fn intersect_full_graph_slabs(
    a: &GraphSlab,
    b: &GraphSlab,
) -> Result<Option<GraphSlab>> {
    for (first, second) in [(a, b), (b, a)] {
        let mut work = Work::default();
        let height = match ordered_overlap(first, second, &mut work) {
            Ok(height) => height,
            Err(error) if error.code.ends_with("REFUSED") => continue,
            Err(error) => return Err(error),
        };
        match polynomial::positive(&height, &mut work) {
            Ok(true) => {
                return GraphSlab::new(second.lower().clone(), first.upper().clone()).map(Some);
            }
            Ok(false) => {}
            Err(error) if error.code.ends_with("REFUSED") => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

/// Exact intersection when the upper/lower envelopes are proved to be the
/// first slab's upper and second slab's lower, with every positive component
/// strictly interior to the first footprint. Other envelope orders refuse.
pub fn intersect_graph_slabs(
    a: &GraphSlab,
    b: &GraphSlab,
    multiplier: &DomainPolynomial,
) -> Result<AlgebraicRegionBrep> {
    intersect_ordered(a, b, multiplier, false)
}

fn intersect_ordered(
    a: &GraphSlab,
    b: &GraphSlab,
    multiplier: &DomainPolynomial,
    allow_wall: bool,
) -> Result<AlgebraicRegionBrep> {
    let equation = encode(&ordered_overlap(a, b, &mut Work::default())?);
    // The old region verifier checks ALL positive cells, exact source seams,
    // regularity and closed cap pairs. Empty/boundary-reaching results refuse.
    // Keep the triangle boundary factors separate during projection. The one
    // source factor is the COMPLETE exact height numerator, not a fitted or
    // presumed factorization. The existing checker verifies the full product.
    let region = super::construct(
        a.upper(),
        b.lower(),
        multiplier,
        &[equation],
        None,
        allow_wall,
    )?;
    if region.certificate().faces.is_empty() {
        return Err(fail(
            "No bounded positive algebraic lens in this graph slab order",
        ));
    }
    Ok(region)
}
impl GraphSlab {
    pub(crate) fn intersect_for_model(
        &self,
        other: &Self,
        multiplier: &DomainPolynomial,
    ) -> Result<AlgebraicRegionBrep> {
        intersect_ordered(self, other, multiplier, true)
    }
    pub fn source_ids(&self) -> Result<[String; 2]> {
        Ok([source(self.lower())?, source(self.upper())?])
    }
}

impl GraphSlab {
    /// Intersect horizontal columns in the exact XY chart and sew the
    /// exposed polygon sides using the standard prism author.
    pub(crate) fn horizontal_overlap(
        &self,
        other: &Self,
        tolerance: f64,
    ) -> Result<Option<crate::Model>> {
        use num_traits::ToPrimitive;
        type Point = [Q; 2];
        fn triangle(s: &Surface) -> Result<Vec<Point>> {
            let (_, xy) = input(s, &mut Work::default())?;
            let mut points: Vec<Point> = (0..3)
                .map(|i| {
                    xy.each_ref().map(|row| {
                        if i == 0 {
                            row[0].clone()
                        } else {
                            &row[0] + &row[i]
                        }
                    })
                })
                .collect();
            if side(&points[0], &points[1], &points[2]) < Q::zero() {
                points.swap(1, 2);
            }
            Ok(points)
        }
        fn side(a: &Point, b: &Point, p: &Point) -> Q {
            (&b[0] - &a[0]) * (&p[1] - &a[1]) - (&b[1] - &a[1]) * (&p[0] - &a[0])
        }
        fn level(s: &Surface) -> Option<f64> {
            let z = *s.control_points.first()?.first()?.get(2)?;
            s.control_points
                .iter()
                .flatten()
                .all(|p| p.get(2) == Some(&z))
                .then_some(z)
        }
        let (Some(al), Some(au), Some(bl), Some(bu)) = (
            level(self.lower()),
            level(self.upper()),
            level(other.lower()),
            level(other.upper()),
        ) else {
            return Ok(None);
        };
        let low = al.max(bl);
        let high = au.min(bu);
        let mut polygon = triangle(self.upper())?;
        let clip = triangle(other.upper())?;
        for i in 0..3 {
            let old = std::mem::take(&mut polygon);
            for j in 0..old.len() {
                let (p, q) = (&old[j], &old[(j + 1) % old.len()]);
                let d = side(&clip[i], &clip[(i + 1) % 3], p);
                let e = side(&clip[i], &clip[(i + 1) % 3], q);
                if d >= Q::zero() {
                    polygon.push(p.clone());
                }
                if (&d * &e) < Q::zero() {
                    let t = &d / (&d - &e);
                    polygon.push(std::array::from_fn(|k| &p[k] + &t * (&q[k] - &p[k])));
                }
            }
        }
        if low >= high
            || polygon.len() < 3
            || polygon[2..]
                .iter()
                .all(|p| side(&polygon[0], &polygon[1], p).is_zero())
        {
            return crate::Model::empty(tolerance).map(Some);
        }
        let binary = |q: &Q| {
            q.to_f64()
                .filter(|x| Q::from_float(*x).as_ref() == Some(q))
                .ok_or_else(|| fail("Clipped wall vertex needs an algebraic coordinate payload"))
        };
        let profile = polygon
            .iter()
            .map(|[x, y]| Ok([binary(x)?, binary(y)?]))
            .collect::<Result<Vec<_>>>()?;
        let top = profile.iter().map(|&[x, y]| [x, y, high]).collect();
        let bottom = profile.iter().map(|&[x, y]| [x, y, low]).collect();
        sew_planar_column(top, bottom, tolerance).map(Some)
    }
}

impl GraphSlab {
    /// Close the retained portion of an ordered pair when both active
    /// height functions are affine on the common source triangle.
    pub(crate) fn affine_partial_overlap(
        &self,
        other: &Self,
        tolerance: f64,
    ) -> Result<Option<crate::Model>> {
        use num_traits::ToPrimitive;
        for (a, b) in [(self, other), (other, self)] {
            let mut work = Work::default();
            match ordered_overlap(a, b, &mut work) {
                Ok(_) => (),
                Err(e) if e.code.ends_with("REFUSED") => continue,
                Err(e) => return Err(e),
            }
            let caps = align(a.upper(), b.lower(), &mut work)?;
            let zero = Q::zero();
            let one = Q::one();
            let triangle = [
                [zero.clone(), zero.clone()],
                [one.clone(), zero.clone()],
                [zero.clone(), one.clone()],
            ];
            let mut heights = Vec::new();
            for h in &caps.powers {
                let z = triangle
                    .each_ref()
                    .map(|[u, v]| at(&h[2], u, v) / at(&h[3], u, v));
                let affine = trim(vec![vec![z[0].clone(), &z[1] - &z[0]], vec![&z[2] - &z[0]]]);
                if product(&affine, &h[3], &mut work)? != h[2] {
                    break;
                }
                heights.push(affine);
            }
            if heights.len() != 2 {
                continue;
            }
            let gap = sum(&heights[0], &scale(&heights[1], &-Q::one()))?;
            let mut uv = Vec::new();
            for i in 0..3 {
                let p = &triangle[i];
                let q = &triangle[(i + 1) % 3];
                let d = at(&gap, &p[0], &p[1]);
                let e = at(&gap, &q[0], &q[1]);
                if d >= zero {
                    uv.push(p.clone());
                }
                if &d * &e < zero {
                    let t = &d / (&d - &e);
                    uv.push(std::array::from_fn(|k| &p[k] + &t * (&q[k] - &p[k])));
                }
            }
            if uv.len() < 3 || gap.is_empty() {
                return crate::Model::empty(tolerance).map(Some);
            }
            let binary = |q: Q| {
                q.to_f64()
                    .filter(|f| Q::from_float(*f).as_ref() == Some(&q))
                    .ok_or_else(|| {
                        fail("Affine closure vertex requires an exact rational coordinate")
                    })
            };
            let mut rings = [Vec::new(), Vec::new()];
            for [u, v] in uv {
                let [x, y] = caps.xy.each_ref().map(|r| &r[0] + &r[1] * &u + &r[2] * &v);
                for (ring, height) in rings.iter_mut().zip(&heights) {
                    ring.push([
                        binary(x.clone())?,
                        binary(y.clone())?,
                        binary(at(height, &u, &v))?,
                    ]);
                }
            }
            let [mut top, mut bottom] = rings;
            if &caps.xy[0][1] * &caps.xy[1][2] < &caps.xy[0][2] * &caps.xy[1][1] {
                top.reverse();
                bottom.reverse();
            }
            return sew_planar_column(top, bottom, tolerance).map(Some);
        }
        Ok(None)
    }
}

// The polygon author can weld nearby vertices. Replay every boundary cycle
// against its exact binary64 input before admitting the closed result.
fn sew_planar_column(
    top: Vec<[f64; 3]>,
    bottom: Vec<[f64; 3]>,
    tolerance: f64,
) -> Result<crate::Model> {
    let mut faces = vec![top.clone(), bottom.iter().copied().rev().collect()];
    for i in 0..top.len() {
        let j = (i + 1) % top.len();
        let mut wall = vec![bottom[i], bottom[j], top[j], top[i]];
        wall.dedup();
        if wall.first() == wall.last() {
            wall.pop();
        }
        if wall.len() >= 3 {
            faces.push(wall);
        }
    }
    let model = crate::operations::model_from_polygons(faces.clone(), tolerance)?;
    if model.faces.len() != faces.len()
        || model.bodies.len() != 1
        || model.shells.len() != 1
        || !model.shells[0].closed
    {
        return Err(fail(
            "Clipped column shell incidence changed during authoring",
        ));
    }
    for (face, expected) in model.faces.iter().zip(&faces) {
        let ids = crate::operations::loop_vertices(&model, face.outer)?;
        let points: Vec<_> = ids.iter().map(|id| model.vertices[*id].point).collect();
        let n = expected.len();
        if !face.holes.is_empty()
            || points.len() != n
            || !(0..n).any(|k| {
                (0..n).all(|i| points[(k + i) % n] == expected[i])
                    || (0..n).all(|i| points[(k + n - i) % n] == expected[i])
            })
        {
            return Err(fail(
                "Clipped column vertices or edges changed during authoring",
            ));
        }
    }
    Ok(model)
}

/// A connected open interval of positive column height along an oriented
/// footprint side. Interior endpoints are selected by their isolating intervals
/// in the exact restricted height polynomial.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphWallInterval {
    pub side: usize,
    pub polynomial: Vec<ExactRatio>,
    pub endpoints: [[ExactRatio; 2]; 2],
}

impl GraphSlab {
    /// Compute exposed wall intervals for the ordered intersection whose
    /// active caps are self.upper and other.lower.
    pub fn intersection_wall_intervals(&self, other: &Self) -> Result<Vec<GraphWallInterval>> {
        let mut work = Work::default();
        let gap = ordered_overlap(self, other, &mut work)?;
        let z = Q::zero();
        let o = Q::one();
        let sides = [
            [
                [z.clone(), o.clone(), z.clone()],
                [z.clone(), z.clone(), z.clone()],
            ],
            [
                [o.clone(), -o.clone(), z.clone()],
                [z.clone(), o.clone(), z.clone()],
            ],
            [
                [z.clone(), z.clone(), z.clone()],
                [o.clone(), -o.clone(), z.clone()],
            ],
        ];
        let mut walls = Vec::new();
        for (side, map) in sides.iter().enumerate() {
            let restricted = polynomial::compose(&gap, map, &mut work)?;
            let Some(p) = restricted.first() else {
                continue;
            };
            let mut cuts = roots::roots(p)?;
            cuts.extend([[z.clone(), z.clone()], [o.clone(), o.clone()]]);
            cuts.sort();
            cuts.dedup();
            for pair in cuts.windows(2) {
                if pair[0][1] >= pair[1][0] {
                    return Err(fail("Wall endpoint isolators require further separation"));
                }
                let midpoint = (&pair[0][1] + &pair[1][0]) / Q::from_integer(2.into());
                let value = p.iter().rev().fold(z.clone(), |v, c| v * &midpoint + c);
                if value > z {
                    walls.push(GraphWallInterval {
                        side,
                        polynomial: p.iter().map(roots::ratio).collect(),
                        endpoints: [
                            pair[0].each_ref().map(roots::ratio),
                            pair[1].each_ref().map(roots::ratio),
                        ],
                    });
                }
            }
        }
        Ok(walls)
    }
}

pub(super) fn evaluate_ruled_face(
    upper: &Surface,
    lower: &Surface,
    side: usize,
    along: &ExactRatio,
    height: &ExactRatio,
) -> Result<[ExactRatio; 3]> {
    let along = roots::decode(along)?;
    let height = roots::decode(height)?;
    for parameter in [&along, &height] {
        if parameter < &Q::zero()
            || parameter > &Q::one()
            || parameter.numer().bits() > 512
            || parameter.denom().bits() > 512
        {
            return Err(fail(
                "Ruled side parameter is outside its domain or bit budget",
            ));
        }
    }

    let (u, v) = match side {
        0 => (along, Q::zero()),
        1 => (Q::one() - &along, along),
        2 => (Q::zero(), Q::one() - along),
        _ => return Err(fail("Graph slab has only three ruled sides")),
    };
    let aligned = align(upper, lower, &mut Work::default())?;
    let [upper, lower] = &aligned.powers;
    let weights = [at(&upper[3], &u, &v), at(&lower[3], &u, &v)];
    if weights.iter().any(|weight| weight <= &Q::zero()) {
        return Err(fail("Ruled side has an unproved cap denominator"));
    }
    let point = std::array::from_fn::<_, 3, _>(|axis| {
        let top = at(&upper[axis], &u, &v) / &weights[0];
        let bottom = at(&lower[axis], &u, &v) / &weights[1];
        &bottom + &height * (top - &bottom)
    });
    guard(&point)?;
    Ok(point.each_ref().map(roots::ratio))
}

impl GraphSlab {
    /// Evaluate a retained wall, including its lower and upper trim curves.
    /// Reconstruct its selector from the two source solids before use.
    pub fn evaluate_intersection_wall(
        &self,
        other: &Self,
        wall: &GraphWallInterval,
        along: &ExactRatio,
        height: &ExactRatio,
    ) -> Result<[ExactRatio; 3]> {
        if !self.intersection_wall_intervals(other)?.contains(wall) {
            return Err(fail("Wall selector is absent from the source intersection"));
        }
        let t = roots::decode(along)?;
        let p = wall
            .polynomial
            .iter()
            .map(roots::decode)
            .collect::<Result<Vec<_>>>()?;
        for (i, range) in wall.endpoints.iter().enumerate() {
            let lo = roots::decode(&range[0])?;
            let hi = roots::decode(&range[1])?;
            let sign = if t < lo {
                1
            } else if t > hi {
                -1
            } else if lo == hi {
                0
            } else {
                roots::sign(&[-t.clone(), Q::one()], &p, &[lo, hi])?
            };
            if (i == 0 && sign > 0) || (i == 1 && sign < 0) {
                return Err(fail("Parameter is outside the retained wall"));
            }
        }
        evaluate_ruled_face(self.upper(), other.lower(), wall.side, along, height)
    }
}

impl GraphSlab {
    /// Clip the complete positive region from either end of its vertical columns.
    pub(crate) fn cut_wall_region(
        &self,
        region: &AlgebraicRegionBrep,
        multiplier: &DomainPolynomial,
    ) -> Result<AlgebraicRegionBrep> {
        let cert = region.certificate();
        if cert.selected.len()
            != cert
                .partition
                .faces
                .iter()
                .filter(|f| f.signs[0] == 1)
                .count()
        {
            return Err(fail(
                "Clipping a partial cell selection requires a common refinement",
            ));
        }
        let [top, bottom] = region.carriers();
        let mut work = Work::default();
        let ceiling = align(top, self.upper(), &mut work)?;
        let floor = align(top, self.lower(), &mut work)?;
        let (_, floor_xy) = input(self.lower(), &mut work)?;
        if region.certificate().wall_edge.is_none() || !contains_triangle(&ceiling) {
            return Err(fail("Wall cutter requires a covered source footprint"));
        }
        let above = difference(&ceiling.powers[1], &ceiling.powers[0], &mut work)?;
        let below = difference(&floor.powers[0], &floor.powers[1], &mut work)?;
        if floor.xy == floor_xy
            && nonnegative(&above, &mut work)?
            && nonnegative(&below, &mut work)?
        {
            return AlgebraicRegionBrep::from_wall_sources(self.lower(), bottom, multiplier, None);
        }
        // With the cutter entering from below, the retained upper carrier
        // fixes the original footprint. Its new lower cap is the tool ceiling.
        let source = align(top, bottom, &mut work)?;
        let lower_gap = difference(&source.powers[1], &floor.powers[1], &mut work)?;
        let upper_gap = difference(&ceiling.powers[1], &source.powers[1], &mut work)?;
        if nonnegative(&lower_gap, &mut work)? && nonnegative(&upper_gap, &mut work)? {
            return AlgebraicRegionBrep::from_wall_sources(top, self.upper(), multiplier, None);
        }
        Err(fail("Wall cutter envelope order is unproved"))
    }
}

impl GraphSlab {
    /// Prove the inverse height map affine on each entire original cap, then
    /// classify all cells cut by both footprints and all four cap planes.
    pub(crate) fn crossing_difference(
        &self,
        stock: [&Surface; 2],
        tolerance: f64,
    ) -> Result<crate::Model> {
        let mut work = Work::default();
        let a = align(stock[0], stock[1], &mut work)?;
        let b = align(self.upper(), self.lower(), &mut work)?;
        let x = &a.xy[0];
        let axis = if x[1].is_zero() { 1 } else { 0 };
        let height = |t: Q| {
            let (u, v) = if axis == 0 {
                (t, Q::zero())
            } else {
                (Q::zero(), t)
            };
            let h = &a.powers[0];
            at(&h[2], &u, &v) / at(&h[3], &u, &v)
        };
        let half = Q::new(1.into(), 2.into());
        let k = (height(Q::zero()) + height(Q::one()) - integer(2) * height(half)) * integer(2)
            / (&x[axis + 1] * &x[axis + 1]);
        let mut reference = |aligned: &AlignedCarriers| -> Result<[[P; 3]; 2]> {
            let xy = &aligned.xy;
            let x = trim(vec![
                vec![xy[0][0].clone(), xy[0][1].clone()],
                vec![xy[0][2].clone()],
            ]);
            let bend = scale(&product(&x, &x, &mut work)?, &k);
            let mut rings = Vec::new();
            for h in &aligned.powers {
                let ring = std::array::from_fn::<_, 3, _>(|i| {
                    let u = integer((i == 1) as i64);
                    let v = integer((i == 2) as i64);
                    let [x, y] = xy.each_ref().map(|p| &p[0] + &p[1] * &u + &p[2] * &v);
                    [
                        x,
                        y,
                        at(&h[2], &u, &v) / at(&h[3], &u, &v) - at(&bend, &u, &v),
                    ]
                });
                let z = trim(vec![
                    vec![ring[0][2].clone(), &ring[1][2] - &ring[0][2]],
                    vec![&ring[2][2] - &ring[0][2]],
                ]);
                if product(&sum(&bend, &z)?, &h[3], &mut work)? != h[2] {
                    return Err(fail(
                        "Crossing cap has no certified affine inverse under the common quadratic height map",
                    ));
                }
                rings.push(ring);
            }
            rings.try_into().map_err(|_| fail("Missing reference cap"))
        };
        let stock = reference(&a)?;
        let tool = reference(&b)?;
        crate::minkowski3d::curved::difference::subtract_reference_columns(
            stock, tool, &k, tolerance,
        )
    }
}
