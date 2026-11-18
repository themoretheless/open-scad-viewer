//! Uniform material of the entire original NURBS image of a closed UV box.
use super::material_seed::SurfaceMaterialLimits;
use super::*;
use nurbs_core::interval_eval::{self, Interval};
#[derive(Clone, Copy, Debug)]
pub struct SurfaceMaterialBoxLimits {
    pub source: SurfaceMaterialLimits,
    pub distance_domain_cells: usize,
}
impl Default for SurfaceMaterialBoxLimits {
    fn default() -> Self {
        Self {
            source: Default::default(),
            distance_domain_cells: 1000000,
        }
    }
}
#[derive(Clone)]
pub struct QualifiedSurfaceMaterialBox {
    solid: QualifiedClosedSolid,
    surface: crate::Surface,
    rectangle: [[f64; 2]; 2],
    enclosure: [[f64; 2]; 3],
    inside: bool,
    witness: [f64; 3],
    distance_cells: usize,
    domain_cells: usize,
    parity: [usize; 2],
    directions: Vec<[f64; 3]>,
    limits: SurfaceMaterialBoxLimits,
}
impl QualifiedSurfaceMaterialBox {
    pub fn inside(&self) -> bool {
        self.inside
    }
    pub fn rectangle(&self) -> [[f64; 2]; 2] {
        self.rectangle
    }
    pub fn surface(&self) -> &crate::Surface {
        &self.surface
    }
    pub fn solid(&self) -> &QualifiedClosedSolid {
        &self.solid
    }
    pub fn image_enclosure(&self) -> [[f64; 2]; 3] {
        self.enclosure
    }
    pub fn witness(&self) -> [f64; 3] {
        self.witness
    }
    pub fn separation_work(&self) -> [usize; 2] {
        [self.distance_cells, self.domain_cells]
    }
    pub fn parity_work(&self) -> [usize; 2] {
        self.parity
    }
    pub fn reverify(&self) -> Result<()> {
        self.solid.reverify()?;
        let f = qualify_surface_material_box(
            &self.solid,
            &self.surface,
            self.rectangle,
            &self.directions,
            self.limits,
        )?;
        if f.inside != self.inside || f.enclosure != self.enclosure || f.witness != self.witness {
            return Err(unproved("Original NURBS material box changed"));
        }
        Ok(())
    }
}
fn unproved(s: &str) -> Error {
    Error::new("BREP_MATERIAL_BOX_UNPROVED", s)
}
pub fn qualify_surface_material_box(
    solid: &QualifiedClosedSolid,
    surface: &crate::Surface,
    rectangle: [[f64; 2]; 2],
    directions: &[[f64; 3]],
    limits: SurfaceMaterialBoxLimits,
) -> Result<QualifiedSurfaceMaterialBox> {
    surface.validate()?;
    let l = limits.source;
    if !(1..=100000).contains(&l.source_spans)
        || !(1..=1000000).contains(&l.distance_cells)
        || !(1..=1000000).contains(&l.parity_cells)
        || !(1..=8000000).contains(&l.parity_domain_cells)
        || !(1..=8000000).contains(&limits.distance_domain_cells)
        || surface
            .control_points
            .iter()
            .flatten()
            .any(|p| p.len() != 3)
    {
        return Err(unproved(
            "Invalid original surface material box work or spatial source",
        ));
    }
    let knots = [&surface.knots_u, &surface.knots_v];
    let degrees = [surface.degree_u, surface.degree_v];
    let counts = [
        surface.control_points.len(),
        surface.control_points[0].len(),
    ];
    let periodic = [surface.periodic_u, surface.periodic_v];
    let mut spans = [0usize; 2];
    for k in 0..2 {
        let d = rectangle[k];
        let low = knots[k][degrees[k]];
        let high = knots[k][counts[k]];
        if !d.iter().all(|x| x.is_finite()) || d[0] > d[1] || d[0] < low || high < d[1] {
            return Err(unproved("Material box leaves its original natural support"));
        }
        if periodic[k]
            && nurbs_core::periodic_trim::verify_surface_seam_identity(surface, k)?.is_none()
        {
            return Err(unproved(
                "Original periodic material box lacks native seam identity",
            ));
        }
        spans[k] = (degrees[k]..counts[k])
            .filter(|&i| {
                knots[k][i] < knots[k][i + 1] && knots[k][i] <= d[1] && d[0] <= knots[k][i + 1]
            })
            .count();
    }
    if spans[0]
        .checked_mul(spans[1])
        .is_none_or(|n| n == 0 || l.source_spans < n)
    {
        return Err(unproved("Original material box span allowance exhausted"));
    }
    let affine = !periodic[0] && !periodic[1] && crate::face_domain::affine_support(surface);
    let mut affine_hull = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for corner in 0..4 {
        let p: [f64; 2] = std::array::from_fn(|k| {
            let x = rectangle[k][(corner >> k) & 1];
            if periodic[k] && x == knots[k][counts[k]] {
                knots[k][degrees[k]]
            } else {
                x
            }
        });
        surface.evaluate(p[0], p[1])?;
        if affine {
            let point = interval_eval::evaluate_surface_interval(
                surface,
                Interval::point(p[0]),
                Interval::point(p[1]),
            )?;
            for axis in 0..3 {
                affine_hull[axis][0] = affine_hull[axis][0].min(point[axis].lo);
                affine_hull[axis][1] = affine_hull[axis][1].max(point[axis].hi);
            }
        }
    }
    // A proved affine chart maps the entire rectangle into its corner hull.
    let enclosure = if affine {
        affine_hull
    } else {
        let bounds = interval_eval::evaluate_surface_interval(
            surface,
            Interval::new(rectangle[0][0], rectangle[0][1])?,
            Interval::new(rectangle[1][0], rectangle[1][1])?,
        )?;
        std::array::from_fn(|k| [bounds[k].lo, bounds[k].hi])
    };
    let material = super::separation::qualify(
        solid,
        enclosure,
        directions,
        l,
        limits.distance_domain_cells,
    )?;
    Ok(QualifiedSurfaceMaterialBox {
        solid: solid.clone(),
        surface: surface.clone(),
        rectangle,
        enclosure,
        inside: material.inside,
        witness: material.witness,
        distance_cells: material.distance_cells,
        domain_cells: material.domain_cells,
        parity: [material.parity_cells, material.parity_domain_cells],
        directions: directions.to_vec(),
        limits,
    })
}

/// Classify a NURBS rectangle's open interior up to its perimeter against
/// a qualified closed body. The closed-box API remains strict.
pub(crate) fn open_boundary_material(
    solid: &QualifiedClosedSolid,
    surface: &crate::Surface,
    rectangle: [[f64; 2]; 2],
    directions: &[[f64; 3]],
    limits: SurfaceMaterialBoxLimits,
) -> Option<bool> {
    match open_boundary_decision(solid.model(), surface, rectangle)? {
        OpenMaterialDecision::Classified(inside) => Some(inside),
        OpenMaterialDecision::BoundarySeparated => {
            // The continuous image of the open rectangle avoids every
            // finite boundary face, so one interior station fixes its label.
            let midpoint = rectangle.map(|[lo, hi]| lo * 0.5 + hi * 0.5);
            if (0..2).any(|axis| {
                midpoint[axis] <= rectangle[axis][0] || midpoint[axis] >= rectangle[axis][1]
            }) {
                return None;
            }
            qualify_surface_material_box(
                solid,
                surface,
                midpoint.map(|t| [t; 2]),
                directions,
                limits,
            )
            .ok()
            .map(|proof| proof.inside())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenMaterialDecision {
    Classified(bool),
    BoundarySeparated,
}

fn open_boundary_decision(
    solid: &Model,
    surface: &crate::Surface,
    rectangle: [[f64; 2]; 2],
) -> Option<OpenMaterialDecision> {
    if surface.validate().is_err() || surface.periodic_u || surface.periodic_v {
        return None;
    }
    let degrees = [surface.degree_u, surface.degree_v];
    if degrees.iter().any(|degree| !(1..=12).contains(degree))
        || surface.weights.iter().flatten().any(|&w| w <= 0.)
    {
        return None;
    }
    let domains = crate::boolean_robustness::surface_uv_domains(surface);
    if (0..2).any(|i| {
        let [lo, hi] = rectangle[i];
        !domains[i].iter().all(|end| end.is_finite())
            || !lo.is_finite()
            || !hi.is_finite()
            || lo >= hi
            || lo < domains[i][0]
            || hi > domains[i][1]
    }) {
        return None;
    }
    let (faces, convex) = exact_boundary_faces(solid)?;
    let q = |x| Q::from_float(x).expect("validated finite material coordinate");
    let knots = [&surface.knots_u, &surface.knots_v]
        .map(|knots| knots.iter().copied().map(q).collect::<Vec<_>>());
    let counts = [
        surface.control_points.len(),
        surface.control_points[0].len(),
    ];
    let spans = std::array::from_fn::<_, 2, _>(|axis| {
        let original = if axis == 0 {
            &surface.knots_u
        } else {
            &surface.knots_v
        };
        (degrees[axis]..counts[axis])
            .filter_map(|span| {
                let lo = original[span].max(rectangle[axis][0]);
                let hi = original[span + 1].min(rectangle[axis][1]);
                if lo >= hi {
                    return None;
                }
                // At an interior knot the evaluator selects the right-hand span.
                // Check both one-sided closures to avoid ignoring knot contacts.
                Some(MaterialSpan {
                    index: span,
                    interval: [q(lo), q(hi)],
                    include_boundary: [lo > rectangle[axis][0], hi < rectangle[axis][1]],
                })
            })
            .collect::<Vec<_>>()
    });
    if spans[0]
        .len()
        .checked_mul(spans[1].len())
        .filter(|count| (1..=64).contains(count))
        .is_none()
    {
        return None;
    }
    use std::cmp::Ordering::{Greater, Less};
    let mut result = None;
    if !convex
        && knots.iter().enumerate().any(|(axis, line)| {
            let lo = q(rectangle[axis][0]);
            let hi = q(rectangle[axis][1]);
            line.chunk_by(|a, b| a == b)
                .any(|group| lo < group[0] && group[0] < hi && group.len() > degrees[axis])
        })
    {
        return None;
    }
    for u in &spans[0] {
        for v in &spans[1] {
            let sign = |plane: &SupportingPlane| {
                let coefficients = tensor_bernstein(&knots, [u, v], degrees, |i, j| {
                    let point = std::array::from_fn(|axis| q(surface.control_points[i][j][axis]));
                    q(surface.weights[i][j]) * plane.value(&point)
                });
                strict_bernstein_sign(&coefficients, [v.include_boundary, u.include_boundary])
            };
            let mut within = true;
            let mut outside = false;
            for face in &faces {
                let side = face.plane.as_ref().and_then(&sign);
                if !convex {
                    if side.is_none() && !face.separated_by_hull(&sign) {
                        return None;
                    }
                    continue;
                }
                outside |= side == Some(Greater);
                within &= side == Some(Less);
                if outside {
                    break;
                }
            }
            if !convex {
                continue;
            }
            let inside = if outside {
                false
            } else if within {
                true
            } else {
                return None;
            };
            if result.is_some_and(|previous| previous != inside) {
                return None;
            }
            result = Some(inside);
        }
    }
    if convex {
        result.map(OpenMaterialDecision::Classified)
    } else {
        Some(OpenMaterialDecision::BoundarySeparated)
    }
}

use num_rational::BigRational as Q;
struct SupportingPlane {
    normal: [Q; 3],
    origin: [Q; 3],
}
impl SupportingPlane {
    fn value(&self, point: &[Q; 3]) -> Q {
        (0..3)
            .map(|axis| &self.normal[axis] * (&point[axis] - &self.origin[axis]))
            .sum()
    }
}

struct BoundaryFace<'a> {
    plane: Option<SupportingPlane>,
    hull_slabs: Vec<[SupportingPlane; 2]>,
    span_slabs: Vec<Vec<[SupportingPlane; 2]>>,
    curved_surface: Option<&'a crate::Surface>,
}
impl BoundaryFace<'_> {
    fn separated_by_hull(
        &self,
        sign: impl Fn(&SupportingPlane) -> Option<std::cmp::Ordering>,
    ) -> bool {
        use std::cmp::Ordering::{Greater, Less};
        let separated = |slabs: &[[SupportingPlane; 2]]| {
            slabs
                .iter()
                .any(|[low, high]| sign(low) == Some(Less) || sign(high) == Some(Greater))
        };
        separated(&self.hull_slabs)
            || (!self.span_slabs.is_empty() && self.span_slabs.iter().all(|slabs| separated(slabs)))
            || self
                .curved_surface
                .is_some_and(|surface| prove_refined_separation(surface, separated))
    }
}

// Candidate directions only. Each support bound is recomputed exactly
// over all poles, including when the control hull is curved or tilted.
const HULL_DIRECTIONS: [[i32; 3]; 9] = [
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
    [1, 1, 0],
    [1, -1, 0],
    [1, 0, 1],
    [1, 0, -1],
    [0, 1, 1],
    [0, 1, -1],
];

fn hull_slabs(points: &[[Q; 3]]) -> Vec<[SupportingPlane; 2]> {
    HULL_DIRECTIONS
        .into_iter()
        .map(|direction| {
            let normal = direction.map(|value| Q::from_integer(value.into()));
            let project =
                |point: &[Q; 3]| -> Q { (0..3).map(|axis| &normal[axis] * &point[axis]).sum() };
            let mut lower = (&points[0], project(&points[0]));
            let mut upper = lower.clone();
            for point in &points[1..] {
                let projection = project(point);
                if projection > upper.1 {
                    upper = (point, projection.clone());
                }
                if projection < lower.1 {
                    lower = (point, projection);
                }
            }
            [lower.0, upper.0].map(|point| SupportingPlane {
                normal: normal.clone(),
                origin: point.clone(),
            })
        })
        .collect()
}

/// Positive weights enclose every boundary face in its control hull. For
/// a single shell with one supporting plane per face, the intersection of
/// interior half-spaces also gives the body's open material.
fn exact_boundary_faces(solid: &Model) -> Option<(Vec<BoundaryFace<'_>>, bool)> {
    use num_traits::{Signed, Zero};
    if !(1..=64).contains(&solid.faces.len()) {
        return None;
    }
    let mut convex = matches!((solid.bodies.as_slice(), solid.shells.as_slice()),
        ([body], [_]) if body.inner_shells.is_empty());
    let mut faces = Vec::with_capacity(solid.faces.len());
    let mut total = 0;
    for face in &solid.faces {
        let surface = &face.surface;
        if surface.weights.iter().flatten().any(|&weight| weight <= 0.) {
            return None;
        }
        let mut points = Vec::new();
        for pole in surface.control_points.iter().flatten() {
            total += 1;
            if total > 1024 {
                return None;
            }
            points.push([
                Q::from_float(pole[0])?,
                Q::from_float(pole[1])?,
                Q::from_float(pole[2])?,
            ]);
        }
        faces.push(points);
    }
    let delta = |a: &[Q; 3], b: &[Q; 3]| std::array::from_fn::<_, 3, _>(|k| &a[k] - &b[k]);
    let mut planes = Vec::with_capacity(faces.len());
    for (face, points) in solid.faces.iter().zip(&faces) {
        let plane = (|| {
            let origin = points.first()?;
            let first = points.iter().find(|&point| point != origin)?;
            let edge = delta(first, origin);
            let normal = points.iter().find_map(|point| {
                let other = delta(point, origin);
                let cross = std::array::from_fn::<_, 3, _>(|axis| {
                    let i = (axis + 1) % 3;
                    let j = (axis + 2) % 3;
                    &edge[i] * &other[j] - &edge[j] * &other[i]
                });
                cross.iter().any(|x| !x.is_zero()).then_some(cross)
            })?;
            let plane = SupportingPlane {
                normal,
                origin: origin.clone(),
            };
            points
                .iter()
                .all(|point| plane.value(point).is_zero())
                .then_some(plane)
        })();
        convex &= plane.is_some();
        let mut plane = plane;
        if let Some(plane) = plane.as_mut().filter(|_| convex) {
            let mut positive = false;
            let mut negative = false;
            for point in faces.iter().flatten() {
                let value = plane.value(point);
                positive |= value.is_positive();
                negative |= value.is_negative();
                if positive && negative {
                    break;
                }
            }
            convex = positive != negative;
            if positive && convex {
                plane.normal = std::array::from_fn(|axis| -&plane.normal[axis]);
            }
        }
        planes.push(BoundaryFace {
            curved_surface: plane.is_none().then_some(&face.surface),
            span_slabs: if plane.is_none() {
                local_hull_slabs(&face.surface, points)
            } else {
                Vec::new()
            },
            plane,
            hull_slabs: hull_slabs(points),
        });
    }
    Some((planes, convex))
}

fn local_hull_slabs(surface: &crate::Surface, points: &[[Q; 3]]) -> Vec<Vec<[SupportingPlane; 2]>> {
    let nv = surface.control_points[0].len();
    let active = |knots: &[f64], degree: usize, count: usize| {
        (degree..count)
            .filter(|&span| knots[span] < knots[span + 1])
            .collect::<Vec<_>>()
    };
    let u = active(
        &surface.knots_u,
        surface.degree_u,
        surface.control_points.len(),
    );
    let v = active(&surface.knots_v, surface.degree_v, nv);
    let count = u.len() * v.len();
    let controls_per_span = (surface.degree_u + 1) * (surface.degree_v + 1);
    if !(2..=64).contains(&count) || count * controls_per_span > 4096 {
        return Vec::new();
    }
    let mut slabs = Vec::with_capacity(count);
    for i in u {
        for &j in &v {
            // Each span lies in the positive rational hull of its active
            // control window. Both one-sided limits are covered, and a
            // periodic endpoint only wraps to another covered window.
            let mut window = Vec::with_capacity(controls_per_span);
            for row in i - surface.degree_u..=i {
                let start = row * nv + j - surface.degree_v;
                window.extend_from_slice(&points[start..=row * nv + j]);
            }
            slabs.push(hull_slabs(&window));
        }
    }
    slabs
}

fn prove_refined_separation(
    surface: &crate::Surface,
    separated: impl Fn(&[[SupportingPlane; 2]]) -> bool,
) -> bool {
    let degrees = [surface.degree_u, surface.degree_v];
    let knots = [&surface.knots_u, &surface.knots_v].map(|line| {
        line.iter()
            .map(|&value| Q::from_float(value).unwrap())
            .collect::<Vec<_>>()
    });
    let counts = [
        surface.control_points.len(),
        surface.control_points[0].len(),
    ];
    let active = std::array::from_fn::<_, 2, _>(|axis| {
        (degrees[axis]..counts[axis])
            .filter_map(|index| {
                let interval = [knots[axis][index].clone(), knots[axis][index + 1].clone()];
                (interval[0] < interval[1]).then_some(MaterialSpan {
                    index,
                    interval,
                    include_boundary: [true; 2],
                })
            })
            .collect::<Vec<_>>()
    });
    let cost =
        (degrees[0] + 1) * (degrees[1] + 1) * ((degrees[0] + 1).pow(2) + (degrees[1] + 1).pow(2));
    let mut remaining = 32768 / cost;
    let count = active[0].len() * active[1].len();
    if count == 0 || count > remaining {
        return false;
    }
    let mut pending = Vec::with_capacity(count);
    for u in &active[0] {
        for v in &active[1] {
            pending.push(([u.clone(), v.clone()], 0));
        }
    }
    while let Some(([u, v], depth)) = pending.pop() {
        if remaining == 0 {
            return false;
        }
        remaining -= 1;
        let coefficients: [Vec<Vec<Q>>; 4] = std::array::from_fn(|axis| {
            tensor_bernstein(&knots, [&u, &v], degrees, |i, j| {
                let weight = Q::from_float(surface.weights[i][j]).unwrap();
                if axis == 3 {
                    weight
                } else {
                    weight * Q::from_float(surface.control_points[i][j][axis]).unwrap()
                }
            })
        });
        let mut poles = Vec::new();
        for row in 0..=degrees[1] {
            for col in 0..=degrees[0] {
                let weight = &coefficients[3][row][col];
                if weight <= &Q::default() {
                    return false;
                }
                poles.push(std::array::from_fn(|axis| {
                    &coefficients[axis][row][col] / weight
                }));
            }
        }
        if separated(&hull_slabs(&poles)) {
            continue;
        }
        if depth == 4 {
            return false;
        }
        // Keep both closed halves. Shared split edges stay covered by both
        // children, and separation must hold throughout both parameter axes.
        for u in u.bisect() {
            for v in v.bisect() {
                pending.push(([u.clone(), v], depth + 1));
            }
        }
    }
    true
}

fn tensor_bernstein(
    knots: &[Vec<Q>; 2],
    [u, v]: [&MaterialSpan; 2],
    degrees: [usize; 2],
    coefficient: impl Fn(usize, usize) -> Q,
) -> Vec<Vec<Q>> {
    let mut rows = (u.index - degrees[0]..=u.index)
        .map(|i| {
            let values = (v.index - degrees[1]..=v.index)
                .map(|j| coefficient(i, j))
                .collect::<Vec<_>>();
            span_bernstein(&values, &knots[1], v)
        })
        .collect::<Vec<_>>();
    (0..=degrees[1])
        .map(|column| {
            let values = rows
                .iter_mut()
                .map(|row| std::mem::take(&mut row[column]))
                .collect::<Vec<_>>();
            span_bernstein(&values, &knots[0], u)
        })
        .collect()
}

#[derive(Clone)]
struct MaterialSpan {
    index: usize,
    interval: [Q; 2],
    include_boundary: [bool; 2],
}

impl MaterialSpan {
    fn bisect(&self) -> [Self; 2] {
        let [lo, hi] = &self.interval;
        let mid = (lo + hi) / Q::from_integer(2.into());
        [[lo.clone(), mid.clone()], [mid, hi.clone()]].map(|interval| Self {
            interval,
            ..self.clone()
        })
    }
}

/// Exact de Boor blossom evaluated at endpoint multisets gives the
/// Bernstein control polygon on the restricted interval of this knot span.
fn span_bernstein(values: &[Q], knots: &[Q], span: &MaterialSpan) -> Vec<Q> {
    let degree = values.len() - 1;
    (0..=degree)
        .map(|right| {
            let mut net = values.to_vec();
            for level in 1..=degree {
                let t = &span.interval[usize::from(level > degree - right)];
                for j in (level..=degree).rev() {
                    let index = span.index - degree + j;
                    let lo = &knots[index];
                    let hi = &knots[index + degree - level + 1];
                    // The active nonempty span lies in each de Boor denominator.
                    let alpha = (t - lo) / (hi - lo);
                    net[j] = &net[j - 1] + alpha * (&net[j] - &net[j - 1]);
                }
            }
            net.pop().unwrap()
        })
        .collect()
}

fn strict_bernstein_sign(
    coefficients: &[Vec<Q>],
    boundaries: [[bool; 2]; 2],
) -> Option<std::cmp::Ordering> {
    use num_traits::{Signed, Zero};
    use std::cmp::Ordering::{Greater, Less};
    let values = coefficients.iter().flatten();
    let sign = if values.clone().all(|x| !x.is_negative()) {
        Greater
    } else if values.clone().all(|x| !x.is_positive()) {
        Less
    } else {
        return None;
    };
    let strata = |count: usize, [lo, hi]: [bool; 2]| {
        std::iter::once(0..count)
            .chain(lo.then_some(0..1))
            .chain(hi.then_some(count - 1..count))
    };
    // In an open tensor cell every Bernstein basis is positive. On an
    // included edge or corner only the corresponding endpoint bases survive.
    for rows in strata(coefficients.len(), boundaries[0]) {
        for columns in strata(coefficients[0].len(), boundaries[1]) {
            if !rows
                .clone()
                .any(|i| columns.clone().any(|j| !coefficients[i][j].is_zero()))
            {
                return None;
            }
        }
    }
    Some(sign)
}

#[cfg(test)]
mod bezier_open_tests {
    use super::*;

    fn open_convex_material(
        model: &Model,
        surface: &crate::Surface,
        uv: [[f64; 2]; 2],
    ) -> Option<bool> {
        match open_boundary_decision(model, surface, uv)? {
            OpenMaterialDecision::Classified(inside) => Some(inside),
            OpenMaterialDecision::BoundarySeparated => None,
        }
    }

    fn test_policy() -> AdmissionPolicy {
        AdmissionPolicy {
            tolerance_uv: 1e-8,
            max_linear_cells: 100_000,
            geometry: volume_validity::Limits {
                boundary: crate::boundary_embedding::Limits {
                    exact_work: 1_000_000,
                    trim_pairs: 1_000,
                    trim_cells: 10_000,
                    trim_domain_cells: 100_000,
                    spans: 100,
                    contacts: crate::face_contacts::Limits {
                        pairs: 1_000,
                        cells: 10_000,
                        domain_cells: 100_000,
                        cells_per_pair: 16,
                        domain_cells_per_pair: 1_000,
                    },
                },
                nesting_pairs: 100,
                nesting_cells: 10_000,
                nesting_domain_cells: 100_000,
                orientation_cells: 10_000,
                orientation_domain_cells: 100_000,
                orientation_spans: 100,
            },
        }
    }

    #[test]
    fn classifies_up_to_but_excludes_a_shared_rectangle_perimeter() {
        let cutter = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let carrier = crate::cuboid([-1., 0.25, 0.5], [1., 0.75, 0.75]).unwrap();
        let surface = &carrier.faces[0].surface;
        let classify = |range| open_convex_material(&cutter, surface, [[0., 1.], range]);
        assert_eq!(classify([0., 0.5]), Some(false));
        assert_eq!(classify([0.5, 1.]), Some(true));
        assert_eq!(classify([0.25, 0.75]), None);
        let coincident = &carrier.faces[3].surface;
        assert_eq!(
            open_convex_material(&cutter, coincident, [[0., 1.]; 2]),
            None
        );
    }
    #[test]
    fn restricts_weighted_curved_support_at_its_exact_contact() {
        let cutter = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let surface = crate::Surface {
            degree_u: 1,
            degree_v: 2,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 0., 1., 1., 1.],
            control_points: [0.25, 0.75]
                .map(|y| vec![vec![-0.25, y, 0.5], vec![0., y, 0.75], vec![0.25, y, 0.5]])
                .to_vec(),
            weights: vec![vec![1., 2., 1.]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let classify = |v| open_convex_material(&cutter, &surface, [[0., 1.], v]);
        assert_eq!(classify([0., 0.5]), Some(false));
        assert_eq!(classify([0.5, 1.]), Some(true));
        assert_eq!(classify([0.25, 0.75]), None);
    }
    #[test]
    fn internal_knot_contacts_refuse_while_outer_contacts_classify() {
        let cutter = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let mut surface = crate::Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 0.375, 1., 1.],
            control_points: [0.25, 0.75]
                .map(|y| vec![vec![0.25, y, 0.5], vec![0., y, 0.75], vec![0.375, y, 0.5]])
                .to_vec(),
            weights: vec![vec![1., 2., 1.]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let classify =
            |surface: &crate::Surface, v| open_convex_material(&cutter, surface, [[0., 1.], v]);
        assert_eq!(classify(&surface, [0., 0.375]), Some(true));
        assert_eq!(classify(&surface, [0.375, 1.]), Some(true));
        assert_eq!(classify(&surface, [0., 1.]), None);
        for row in &mut surface.control_points {
            row[1][0] = 0.125;
        }
        assert_eq!(classify(&surface, [0.125, 0.875]), Some(true));
    }
    #[test]
    fn classifies_against_tilted_exact_support_planes() {
        let shear = [
            [1., 1., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ];
        let cutter =
            crate::transform::affine(&crate::cuboid([0.; 3], [1.; 3]).unwrap(), shear).unwrap();
        let carrier = crate::transform::affine(
            &crate::cuboid([-1., 0.25, 0.5], [1., 0.75, 0.75]).unwrap(),
            shear,
        )
        .unwrap();
        let classify = |v| open_convex_material(&cutter, &carrier.faces[0].surface, [[0., 1.], v]);
        assert_eq!(classify([0., 0.5]), Some(false));
        assert_eq!(classify([0.5, 1.]), Some(true));
        assert_eq!(classify([0.25, 0.75]), None);
    }
    #[test]
    fn classifies_arrangement_cells_of_a_concave_prism_at_the_reentrant_face() {
        let profile = [[0., 0.], [2., 0.], [2., 1.], [1., 1.], [1., 2.], [0., 2.]];
        let cutter = crate::extrude_polygon(&profile, 0., 1.).unwrap();
        let solid = qualify(cutter, test_policy())
            .unwrap()
            .into_solid()
            .unwrap();
        let carrier = crate::cuboid([0.5, 1.25, 0.5], [1.5, 1.75, 0.75]).unwrap();
        let surface = &carrier.faces[0].surface;
        let classify = |v| {
            open_boundary_material(
                &solid,
                surface,
                [[0., 1.], v],
                &[[0., 0., 1.]],
                Default::default(),
            )
        };
        assert_eq!(classify([0., 0.5]), Some(true));
        assert_eq!(classify([0.5, 1.]), Some(false));
        assert_eq!(classify([0.25, 0.75]), None);
        // This rectangle crosses x=1 on the extension of the reentrant
        // wall, with the full finite wall beyond y=1.
        let extension_carrier = crate::cuboid([0.5, 0.25, 0.5], [1.5, 0.75, 0.75]).unwrap();
        assert_eq!(
            open_boundary_material(
                &solid,
                &extension_carrier.faces[0].surface,
                [[0., 1.]; 2],
                &[[0., 0., 1.]],
                Default::default()
            ),
            Some(true),
        );
    }
    #[test]
    fn curved_cylinder_faces_are_excluded_up_to_a_cap_contact() {
        let cutter = crate::cylinder(1., 2.).unwrap();
        let admission = qualify(cutter, test_policy()).unwrap();
        let solid = admission
            .into_solid()
            .expect("cylinder admits closed material");
        let carrier = crate::cuboid([0.125, 0.125, 1.5], [0.25, 0.25, 2.5]).unwrap();
        let surface = &carrier.faces[3].surface;
        let classify = |v| {
            open_boundary_material(
                &solid,
                surface,
                [[0., 1.], v],
                &[[0., 0., 1.]],
                Default::default(),
            )
        };
        assert_eq!(classify([0., 0.5]), Some(true));
        assert_eq!(classify([0.5, 1.]), Some(false));
        assert_eq!(classify([0.25, 0.75]), None);
    }
    mod periodic_cylinder {
        use crate as brep_core;
        include!("../../../tests/common/full_periodic_cylinder.rs");
    }

    #[test]
    fn span_control_hulls_separate_the_inside_of_a_single_periodic_wall() {
        let body = qualify(periodic_cylinder::source(), test_policy())
            .unwrap()
            .into_solid()
            .expect("periodic cylinder admits closed material");
        assert_eq!(body.model().faces.len(), 3);
        let carrier = crate::cuboid([0.125, 0.125, 1.5], [0.25, 0.25, 2.5]).unwrap();
        let classify = |v| {
            open_boundary_material(
                &body,
                &carrier.faces[3].surface,
                [[0., 1.], v],
                &[[0., 0., 1.]],
                Default::default(),
            )
        };
        assert_eq!(classify([0., 0.5]), Some(true));
        assert_eq!(classify([0.5, 1.]), Some(false));
        assert_eq!(classify([0.25, 0.75]), None);
        let near_wall = crate::cuboid([0.5625, 0.5625, 1.5], [0.625, 0.625, 2.]).unwrap();
        assert_eq!(
            open_boundary_material(
                &body,
                &near_wall.faces[3].surface,
                [[0., 1.]; 2],
                &[[0., 0., 1.]],
                Default::default(),
            ),
            Some(true)
        );
        let closer = crate::cuboid([0.625, 0.734375, 1.5], [0.640625, 0.75, 2.]).unwrap();
        assert_eq!(
            open_boundary_material(
                &body,
                &closer.faces[3].surface,
                [[0., 1.]; 2],
                &[[0., 0., 1.]],
                Default::default(),
            ),
            Some(true)
        );
    }
}

/// Prove uniform material over a complete UV rectangle with a bounded cover.
pub fn qualify_surface_material_cover(
    solid: &QualifiedClosedSolid,
    surface: &crate::Surface,
    rectangle: [[f64; 2]; 2],
    directions: &[[f64; 3]],
    limits: SurfaceMaterialBoxLimits,
    max_depth: usize,
) -> Result<(bool, Vec<QualifiedSurfaceMaterialBox>)> {
    if max_depth > 8 {
        return Err(unproved("Invalid material cover subdivision depth"));
    }
    let mut pending = vec![(rectangle, 0)];
    let mut cover = Vec::new();
    let mut inside = None;
    while let Some((rectangle, depth)) = pending.pop() {
        match qualify_surface_material_box(solid, surface, rectangle, directions, limits) {
            Ok(proof) => {
                if inside.is_some_and(|value| value != proof.inside()) {
                    return Err(unproved("Surface material cover has conflicting decisions"));
                }
                inside = Some(proof.inside());
                cover.push(proof);
            }
            Err(error) => {
                if depth == max_depth || !matches!(error.code, "BREP_MATERIAL_BOX_UNPROVED" | "BREP_MATERIAL_ENCLOSURE_UNPROVED") {
                    return Err(error);
                }
                let widths = rectangle.map(|[a, b]| b - a);
                let axis = usize::from(widths[1] > widths[0]);
                let [lo, hi] = rectangle[axis];
                let mid = lo * 0.5 + hi * 0.5;
                if !(lo < mid && mid < hi) {
                    return Err(error);
                }
                let mut left = rectangle;
                let mut right = rectangle;
                left[axis][1] = mid;
                right[axis][0] = mid;
                pending.extend([(right, depth + 1), (left, depth + 1)]);
            }
        }
    }
    let inside = inside.ok_or_else(|| unproved("Surface material cover is empty"))?;
    Ok((inside, cover))
}
