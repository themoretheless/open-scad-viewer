//! Exact regular/singular decomposition of a source-equivalent equation system.
//! All maximal Jacobian minors are included; no sampled rank selects branches.
//! Singularity here means failure of a rank-three parameter-root chart. It is
//! not a claim about intrinsic real dimension or physical world valence.
use super::*;
#[derive(Clone, Copy, Debug)]
pub struct SsRankStrataLimits {
    pub elimination: ExactSsGroebnerLimits,
    pub max_minors: usize,
}
impl Default for SsRankStrataLimits {
    fn default() -> Self {
        Self {
            elimination: Default::default(),
            max_minors: 4096,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExactSsRankLocation {
    OffSource,
    Regular,
    Singular,
}
#[derive(Clone, Debug)]
pub struct QualifiedSsRankStrata {
    source: QualifiedSsDeflatedSystem,
    minors: Vec<ExactSsPolynomial>,
    singular: Vec<ExactSsPolynomial>,
    limits: SsRankStrataLimits,
    work: usize,
    pairs: usize,
    considered: usize,
}
/// Endpoint incidence of proved rational SS arcs on one original span
/// product. Other branches and interior contacts require independent coverage.
#[derive(Debug, Clone)]
pub struct RationalSsArcGraph {
    pub vertices: Vec<[Q; 4]>,
    pub edges: Vec<([usize; 2], Vec<[Q; 5]>)>,
}

impl RationalSsArcGraph {
    /// Materialize native pcurves for consumers using binary NURBS controls.
    /// Each weight and Euclidean pole must survive conversion exactly.
    pub fn native_pcurves(&self, ideal: &QualifiedOriginalSsIdeal, support: usize) -> Result<Vec<crate::curve::Curve>> {
        check(support < 2, "Invalid rational arc support")?;
        let surface = [ideal.source().first(), ideal.source().second()][support];
        let spans = ideal.spans();
        let knots = [&surface.knots_u, &surface.knots_v];
        let frames: [[Q; 2]; 2] = std::array::from_fn(|k| {
            let i = spans[2*support+k];
            let lo = Q::from_float(knots[k][i]).unwrap();
            [lo.clone(), Q::from_float(knots[k][i+1]).unwrap() - lo]
        });
        self.pcurves_in_frame(support, frames)
    }

    /// Work in two exact world coordinates when their affine projection of
    /// the original span is invertible. This can represent arrangement poles
    /// whose native UV coordinates are non-dyadic.
    pub fn projected_pcurves(&self, ideal: &QualifiedOriginalSsIdeal, support: usize, axes: [usize; 2]) -> Result<Vec<crate::curve::Curve>> {
        check(support < 2 && axes[0] < 3 && axes[1] < 3 && axes[0] != axes[1],
            "Invalid rational arc projection")?;
        let surface = [ideal.source().first(), ideal.source().second()][support];
        let [x,y,dx,dy] = crate::surface_injectivity::exact_affine_xy::frame_on(surface, axes)?;
        self.pcurves_in_frame(support, [[x,dx],[y,dy]])
    }

    /// Lift the projected arc controls to exact world curves on an
    /// axis-aligned plane. Validate incidence against both original supports.
    pub fn planar_world_curves(
        &self, ideal: &QualifiedOriginalSsIdeal, support: usize, axes: [usize; 2],
        limits: ExactSsAlgebraLimits,
    ) -> Result<Vec<crate::curve::Curve>> {
        let mut curves = self.projected_pcurves(ideal, support, axes)?;
        let surface = [ideal.source().first(), ideal.source().second()][support];
        let normal = 3 - axes[0] - axes[1];
        let first = &surface.control_points[0][0];
        check(first.len() == 3 && surface.control_points.iter().flatten()
            .all(|p| p.len() == 3 && p[normal] == first[normal]),
            "World arc lift requires a constant plane coordinate")?;
        for (curve, (_, controls)) in curves.iter_mut().zip(&self.edges) {
            check(ideal.contains_rational_bezier(controls, limits)?,
                "World arc is not incident on both original supports")?;
            for point in &mut curve.control_points {
                let mut xyz = vec![0.; 3];
                xyz[normal] = first[normal];
                xyz[axes[0]] = point[0];
                xyz[axes[1]] = point[1];
                *point = xyz;
            }
        }
        Ok(curves)
    }

    fn pcurves_in_frame(&self, support: usize, frames: [[Q; 2]; 2]) -> Result<Vec<crate::curve::Curve>> {
        use num_traits::ToPrimitive;
        let binary = |value: &Q| value.to_f64().filter(|&v| Q::from_float(v).as_ref() == Some(value))
            .ok_or_else(|| crate::input("Original pcurve pole or weight lacks exact binary representation"));
        self.edges.iter().map(|(_, controls)| {
            check(controls.len() >= 2, "Rational edge needs two controls")?;
            let mut weights = Vec::new();
            let mut poles = Vec::new();
            for row in controls {
                check(row[4] > Q::zero(), "Nonpositive rational edge weight")?;
                weights.push(binary(&row[4])?);
                let mut uv = Vec::with_capacity(2);
                for k in 0..2 {
                    uv.push(binary(&(&frames[k][0] + &frames[k][1] * &row[2*support+k] / &row[4]))?);
                }
                poles.push(uv);
            }
            let mut knots = vec![0.; controls.len()];
            knots.resize(2*controls.len(), 1.);
            let curve = crate::curve::Curve { degree: controls.len()-1, knots, control_points: poles, weights, periodic: false };
            curve.validate()?;
            Ok(curve)
        }).collect()
    }
}

impl QualifiedSsRankStrata {
    pub fn source(&self) -> &QualifiedSsDeflatedSystem {
        &self.source
    }
    /// Find affine four-parameter branches between consecutive singular
    /// points of this span. World geometry remains defined by the original
    /// surfaces. Curved parameter branches require a separate construction.
    pub fn affine_node_links(&self, limits: ExactSsAlgebraLimits) -> Result<Option<Vec<[[Q; 4]; 2]>>> {
        self.affine_links(limits, false)
    }

    /// Include the two outer intervals of each proved line, clipped against
    /// all four normalized span coordinates. A span boundary may still lie
    /// outside the retained trim of a face.
    pub fn affine_links_to_span_boundary(&self, limits: ExactSsAlgebraLimits) -> Result<Option<Vec<[[Q; 4]; 2]>>> {
        self.affine_links(limits, true)
    }

    fn affine_links(&self, limits: ExactSsAlgebraLimits, include_boundary: bool) -> Result<Option<Vec<[[Q; 4]; 2]>>> {
        validate_limits(limits)?;
        let mut work = Work { used: 0, limits };
        let Some(points) = rational_points(&self.singular, &mut work)? else { return Ok(None); };
        let original = self.source.original().original();
        let mut links = Vec::new();
        for (i, a) in points.iter().enumerate() {
            for b in &points[i+1..] {
                work.charge()?;
                let delta: [Q; 4] = std::array::from_fn(|k| &b[k] - &a[k]);
                let Some(axis) = delta.iter().position(|x| !x.is_zero()) else { continue; };
                let mut interior_node = false;
                let mut outer = [true; 2];
                for c in &points {
                    work.charge()?;
                    let t = (&c[axis] - &a[axis]) / &delta[axis];
                    if (0..4).all(|k| &a[k] + &t * &delta[k] == c[k]) {
                        if Q::zero() < t && t < Q::one() {
                            interior_node = true;
                            break;
                        }
                        if t < Q::zero() { outer[0] = false; }
                        if t > Q::one() { outer[1] = false; }
                    }
                }
                if interior_node { continue; }
                let mut map = std::array::from_fn(|k| division::constant(a[k].clone()));
                for (p, slope) in map.iter_mut().zip(&delta) {
                    p.insert([1,0,0,0], slope.clone(), &mut work)?;
                }
                let mut identity = true;
                for equation in original.equations() {
                    if !localization::substitute(equation, &map, &mut work)?.is_zero() {
                        identity = false;
                        break;
                    }
                }
                if !identity { continue; }
                let boundary_point = |end: usize| {
                    let t = (0..4).filter(|&k| !delta[k].is_zero()).map(|k| {
                        let upper = (delta[k] > Q::zero()) == (end == 1);
                        let bound = if upper { Q::one() } else { Q::zero() };
                        (bound - &a[k]) / &delta[k]
                    }).reduce(|x,y| if end == 0 { x.max(y) } else { x.min(y) }).unwrap();
                    std::array::from_fn(|k| &a[k] + &t * &delta[k])
                };
                if include_boundary && outer[0] {
                    let start = boundary_point(0);
                    if start != *a { links.push([start, a.clone()]); }
                }
                links.push([a.clone(), b.clone()]);
                if include_boundary && outer[1] {
                    let end = boundary_point(1);
                    if end != *b { links.push([b.clone(), end]); }
                }
            }
        }
        Ok(Some(links))
    }
    /// Assemble discovered affine links and certified projected circles.
    /// Vertex identity is exact in both original span parameter pairs.
    pub fn rational_arc_graph(&self, limits: ExactSsAlgebraLimits) -> Result<Option<RationalSsArcGraph>> {
        use std::collections::BTreeMap;
        let Some(lines) = self.affine_links_to_span_boundary(limits)? else { return Ok(None); };
        let Some(nodes) = self.rational_singular_points(limits)? else { return Ok(None); };
        let mut curves: Vec<Vec<[Q; 5]>> = lines.into_iter().map(|line| line.into_iter().map(|p| {
            let [u,v,s,t] = p;
            [u,v,s,t,Q::one()]
        }).collect()).collect();
        let ideal = self.source.original().original();
        for (i, a) in nodes.iter().enumerate() {
            for b in &nodes[i+1..] {
                if let Some(quarters) = ideal.projected_circle_quarters([a,b], limits)? {
                    curves.extend(quarters.map(Vec::from));
                }
            }
        }
        let mut indices = BTreeMap::new();
        let mut graph = RationalSsArcGraph { vertices: Vec::new(), edges: Vec::new() };
        for controls in curves {
            let ends = [&controls[0], &controls[controls.len()-1]].map(|h| {
                let point = std::array::from_fn(|k| &h[k] / &h[4]);
                *indices.entry(point.clone()).or_insert_with(|| {
                    let id = graph.vertices.len();
                    graph.vertices.push(point);
                    id
                })
            });
            graph.edges.push((ends, controls));
        }
        Ok(Some(graph))
    }
    pub fn nonzero_minors(&self) -> &[ExactSsPolynomial] {
        &self.minors
    }
    pub fn singular_equations(&self) -> &[ExactSsPolynomial] {
        &self.singular
    }
    pub fn work(&self) -> usize {
        self.work
    }
    pub fn considered_minors(&self) -> usize {
        self.considered
    }
    pub fn proves_no_singular_roots(&self) -> bool {
        self.singular
            .iter()
            .any(|p| p.terms.len() == 1 && p.terms.contains_key(&[0; 4]))
    }
    /// Enumerate the singular points on the unit span when the elimination
    /// equations admit successive linear or rational-quadratic solves.
    /// None denotes an unresolved system, including irrational quadratic roots.
    pub fn rational_singular_points(&self, limits: ExactSsAlgebraLimits) -> Result<Option<Vec<[Q; 4]>>> {
        validate_limits(limits)?;
        let mut w = Work { used: 0, limits };
        rational_points(&self.singular, &mut w)
    }
    pub fn classify_exact(
        &self,
        point: [Q; 4],
        limits: ExactSsAlgebraLimits,
    ) -> Result<ExactSsRankLocation> {
        validate_limits(limits)?;
        let mut w = Work { used: 0, limits };
        for v in &point {
            w.coefficient(v)?;
        }
        check(
            point.iter().all(|v| Q::zero() <= *v && *v <= Q::one()),
            "Rank query leaves original source spans",
        )?;
        for f in self.source.equations() {
            if !localization::evaluate(f, &point, &mut w)?.is_zero() {
                return Ok(ExactSsRankLocation::OffSource);
            }
        }
        for f in &self.minors {
            if !localization::evaluate(f, &point, &mut w)?.is_zero() {
                return Ok(ExactSsRankLocation::Regular);
            }
        }
        Ok(ExactSsRankLocation::Singular)
    }
    pub fn reverify(&self) -> Result<()> {
        self.source.reverify()?;
        let f = qualify_ss_rank_strata(&self.source, self.limits)?;
        check(
            self.minors == f.minors
                && self.singular == f.singular
                && self.work == f.work
                && self.pairs == f.pairs
                && self.considered == f.considered,
            "Original SS maximal minor stratification changed",
        )
    }
}
fn derivative(p: &ExactSsPolynomial, axis: usize, w: &mut Work) -> Result<ExactSsPolynomial> {
    let mut out = ExactSsPolynomial::default();
    for (e, c) in &p.terms {
        if e[axis] > 0 {
            w.charge()?;
            let v = c * Q::from_integer(e[axis].into());
            w.coefficient(&v)?;
            let mut d = *e;
            d[axis] -= 1;
            out.insert(d, v, w)?;
        }
    }
    Ok(out)
}
fn determinant(
    rows: &[[ExactSsPolynomial; 4]],
    ids: [usize; 3],
    axes: [usize; 3],
    w: &mut Work,
) -> Result<ExactSsPolynomial> {
    let mut out = ExactSsPolynomial::default();
    for (p, sign) in [
        ([0, 1, 2], 1),
        ([1, 2, 0], 1),
        ([2, 0, 1], 1),
        ([2, 1, 0], -1),
        ([1, 0, 2], -1),
        ([0, 2, 1], -1),
    ] {
        let term = rows[ids[0]][axes[p[0]]]
            .product(&rows[ids[1]][axes[p[1]]], w)?
            .product(&rows[ids[2]][axes[p[2]]], w)?;
        for (e, c) in term.terms {
            out.insert(e, c * Q::from_integer(sign.into()), w)?;
        }
    }
    Ok(out)
}
/// V(I) is the disjoint union of V(I, all rank-three minors) and its regular
/// complement. At every regular point at least one original coordinate chart
/// exists by the implicit function theorem. All minors participate in this
/// identity, even when multiple generator triples are necessary.
pub fn qualify_ss_rank_strata(
    source: &QualifiedSsDeflatedSystem,
    limits: SsRankStrataLimits,
) -> Result<QualifiedSsRankStrata> {
    validate_limits(limits.elimination.algebra)?;
    let mut order = limits.elimination.variable_order;
    order.sort();
    check(
        (1..=65536).contains(&limits.max_minors)
            && order == [0, 1, 2, 3]
            && (1..=65536).contains(&limits.elimination.max_pairs)
            && (1..=256).contains(&limits.elimination.max_basis),
        "Invalid original rank-stratum work",
    )?;
    let mut w = Work {
        used: 0,
        limits: limits.elimination.algebra,
    };
    let mut jacobian = Vec::new();
    for f in source.equations() {
        let mut row = std::array::from_fn(|_| ExactSsPolynomial::default());
        for k in 0..4 {
            row[k] = derivative(f, k, &mut w)?;
        }
        jacobian.push(row);
    }
    let mut minors = Vec::new();
    let mut considered = 0;
    for a in 0..jacobian.len() {
        for b in 0..a {
            for c in 0..b {
                for omitted in 0..4 {
                    check(
                        considered < limits.max_minors,
                        "Original SS maximal minor allowance exhausted",
                    )?;
                    considered += 1;
                    let axes = (0..4)
                        .filter(|&k| k != omitted)
                        .collect::<Vec<_>>()
                        .try_into()
                        .unwrap();
                    let d = determinant(&jacobian, [c, b, a], axes, &mut w)?;
                    if !d.is_zero() && !minors.contains(&d) {
                        minors.push(d);
                    }
                }
            }
        }
    }
    let mut input = source.equations().to_vec();
    input.extend(minors.iter().cloned());
    let (singular, pairs) = groebner::basis_for(
        &input,
        limits.elimination.variable_order,
        limits.elimination.max_pairs,
        limits.elimination.max_basis,
        &mut w,
    )?;
    Ok(QualifiedSsRankStrata {
        source: source.clone(),
        minors,
        singular,
        limits,
        work: w.used,
        pairs,
        considered,
    })
}

pub(super) fn rational_points(equations: &[ExactSsPolynomial], w: &mut Work) -> Result<Option<Vec<[Q; 4]>>> {
    let mut pending = vec![([false; 4], std::array::from_fn(|_| Q::zero()))];
    let mut points = Vec::new();
    while let Some((known, point)) = pending.pop() {
        let mut split = None;
        let mut excluded = false;
        for f in equations {
            let mut active = [false; 4];
            let mut degrees = [0; 4];
            for exponents in f.terms.keys() {
                w.charge()?;
                for k in 0..4 {
                    active[k] |= !known[k] && exponents[k] != 0;
                    degrees[k] = degrees[k].max(exponents[k]);
                }
            }
            let mut axes = (0..4).filter(|&k| active[k]);
            let Some(axis) = axes.next() else {
                if !localization::evaluate(f, &point, w)?.is_zero() {
                    excluded = true;
                    break;
                }
                continue;
            };
            if axes.next().is_some() || degrees[axis] > 2 { continue; }
            let mut at = point.clone();
            let c = localization::evaluate(f, &at, w)?;
            at[axis] = Q::one();
            let plus = localization::evaluate(f, &at, w)?;
            at[axis] = -Q::one();
            let minus = localization::evaluate(f, &at, w)?;
            let two = Q::from_integer(2.into());
            let b = (&plus - &minus) / &two;
            let a = (plus + minus) / &two - &c;
            let roots = if a.is_zero() {
                if b.is_zero() {
                    if c.is_zero() { continue; }
                    Vec::new()
                } else { vec![-c / b] }
            } else {
                let disc = &b * &b - Q::from_integer(4.into()) * &a * c;
                w.coefficient(&disc)?;
                if disc < Q::zero() { Vec::new() } else {
                    let root = Q::new(disc.numer().sqrt(), disc.denom().sqrt());
                    if &root * &root != disc { continue; }
                    let denom = two * a;
                    if root.is_zero() { vec![-b / denom] }
                    else { vec![(-&b - &root) / &denom, (-b + root) / denom] }
                }
            };
            split = Some((axis, roots));
            break;
        }
        if excluded { continue; }
        if let Some((axis, roots)) = split {
            let mut next = known;
            next[axis] = true;
            for root in roots {
                w.coefficient(&root)?;
                if root >= Q::zero() && root <= Q::one() {
                    let mut p = point.clone();
                    p[axis] = root;
                    pending.push((next, p));
                }
            }
        } else if known.into_iter().all(|v| v) {
            points.push(point);
        } else {
            return Ok(None);
        }
    }
    points.sort();
    Ok(Some(points))
}
