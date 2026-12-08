//! Restriction query: preserves the original arithmetic and proof budgets.
use super::*;

/// Enclose the original rational image of a rectangle inside a knot cell.
pub(super) fn restricted_controls(
    s: &Surface,
    span: [usize; 2],
    domain: [[f64; 2]; 2],
) -> Result<Vec<Vec<Interval>>> {
    let [iu, iv] = span;
    let origin = &s.control_points[iu - s.degree_u][iv - s.degree_v];
    let mut scale: f64 = 0.;
    for i in iu - s.degree_u..=iu {
        for j in iv - s.degree_v..=iv {
            scale = scale.max(s.weights[i][j]);
        }
    }
    let mut weights = [f64::INFINITY, 0_f64];
    let mut controls = Vec::with_capacity(s.degree_u + 1);
    let mut hull = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for i in iu - s.degree_u..=iu {
        let mut row = Vec::with_capacity(s.degree_v + 1);
        for j in iv - s.degree_v..=iv {
            let ratio = s.weights[i][j] / scale;
            let w = if s.weights[i][j] == scale {
                Interval::point(1.)
            } else {
                Interval::new(ratio.next_down().max(0.), ratio.next_up())?
            };
            weights[0] = weights[0].min(w.lo);
            weights[1] = weights[1].max(w.hi);
            let mut p = [Interval::point(0.); 4];
            for axis in 0..3 {
                let x = s.control_points[i][j][axis];
                hull[axis][0] = hull[axis][0].min(x);
                hull[axis][1] = hull[axis][1].max(x);
                p[axis] = Interval::point(x)
                    .sub(Interval::point(origin[axis]))?
                    .mul(w)?;
            }
            p[3] = w;
            row.push(p);
        }
        controls.push(row);
    }
    // A complete clamped original Bernstein span can be restricted with two
    // convex subdivisions instead of separately evaluating every blossom.
    // This changes interval computation only; original surface controls stay intact.
    if bezier_restriction::is_complete_span(s.degree_u, &s.knots_u, iu)
        && bezier_restriction::is_complete_span(s.degree_v, &s.knots_v, iv) {
        let rows = controls.iter().map(|row| bezier_restriction::restrict(row,
            [s.knots_v[iv], s.knots_v[iv+1]], domain[1], weights))
            .collect::<Result<Vec<_>>>()?;
        let mut restricted = Vec::with_capacity((s.degree_u + 1) * rows[0].len());
        let mut column = Vec::with_capacity(rows.len());
        for j in 0..rows[0].len() {
            column.clear();
            column.extend(rows.iter().map(|row| row[j]));
            for h in bezier_restriction::restrict(&column,
                [s.knots_u[iu], s.knots_u[iu+1]], domain[0], weights)? {
                let mut control = Vec::with_capacity(3);
                for k in 0..3 {
                    control.push(h[k].div(h[3])?.add(Interval::point(origin[k]))?
                        .intersect(hull[k][0], hull[k][1])?);
                }
                restricted.push(control);
            }
        }
        return Ok(restricted);
    }
    // Blossom values at lo^(p-k), hi^k are the restricted Bernstein
    // coefficients of this original span. Keep their homogeneous arithmetic
    // interval-valued; convex hulls of the positive rational coefficients then
    // enclose the entire rectangle, including edges and knot endpoints.
    let parameters = |degree: usize, d: [f64; 2]| -> Vec<Vec<f64>> {
        if d[0] == d[1] {
            return vec![vec![d[0]; degree]];
        }
        (0..=degree)
            .map(|k| {
                (0..degree)
                    .map(|j| if j < degree - k { d[0] } else { d[1] })
                    .collect()
            })
            .collect()
    };
    let us = parameters(s.degree_u, domain[0]);
    let vs = parameters(s.degree_v, domain[1]);
    let u_plans = us.iter().map(|u| interpolation_plan(s.degree_u, &s.knots_u, iu, u))
        .collect::<Result<Vec<_>>>()?;
    let mut restricted = Vec::with_capacity(us.len() * vs.len());
    let mut rows = Vec::with_capacity(controls.len());
    for v in vs {
        let v_plan = interpolation_plan(s.degree_v, &s.knots_v, iv, &v)?;
        rows.clear();
        for row in &controls {
            rows.push(interpolate_planned(row, s.degree_v, &v_plan, weights)?);
        }
        for u_plan in &u_plans {
            let h = interpolate_planned(&rows, s.degree_u, u_plan, weights)?;
            let mut control = Vec::with_capacity(3);
            for k in 0..3 {
                let value = h[k]
                    .div(h[3])?
                    .add(Interval::point(origin[k]))?
                    .intersect(hull[k][0], hull[k][1])?;
                control.push(value);
            }
            restricted.push(control);
        }
    }
    Ok(restricted)
}

/// One-entry-per-span cache of the original homogeneous Bernstein net of a
/// surface knot span. The active `p+1` (resp. `q+1`) original controls and
/// weights ARE the Bernstein representation of that polynomial segment, so any
/// sub-rectangle is enclosed by the two outward de Casteljau subdivisions
/// below instead of re-deriving blossom coefficients from the B-spline basis
/// for every rectangle. Allocation work is therefore one span net (built once)
/// plus per-query restriction vectors, while every interval operation stays on
/// original coefficients.
pub struct SpanEnclosureCache<'a> {
    surface: &'a Surface,
    nets: std::collections::BTreeMap<[usize; 2], SpanNet>,
    scratch: bezier_restriction::RestrictScratch,
    row_controls: Vec<[Interval; 4]>,
    column: Vec<[Interval; 4]>,
    restricted: Vec<[Interval; 4]>,
    /// Computed once: repeated rectangle queries skip re-validation, knot-span
    /// scans and the natural-domain lookup on every grid cell.
    validated: bool,
    spans_u: Vec<usize>,
    spans_v: Vec<usize>,
    natural: [[f64; 2]; 2],
    /// v-restricted control rows keyed by (span, v-domain bits). Uniform LOD
    /// grids revisit the same v-band for every u-column of a row.
    rows_cache: std::collections::HashMap<([usize; 2], [u64; 2]), (Vec<[Interval; 4]>, usize)>,
}
#[derive(Clone)]
struct SpanNet {
    controls: Vec<Vec<[Interval; 4]>>,
    weights: [f64; 2],
    hull: [[f64; 2]; 3],
    origin: [f64; 3],
}
impl<'a> SpanEnclosureCache<'a> {
    pub fn new(surface: &'a Surface) -> Self {
        let natural = [
            [
                surface.knots_u[surface.degree_u],
                surface.knots_u[surface.control_points.len()],
            ],
            [
                surface.knots_v[surface.degree_v],
                surface.knots_v[surface.control_points[0].len()],
            ],
        ];
        Self {
            surface,
            nets: std::collections::BTreeMap::new(),
            scratch: bezier_restriction::RestrictScratch::new(),
            row_controls: Vec::new(),
            column: Vec::new(),
            restricted: Vec::new(),
            validated: false,
            rows_cache: std::collections::HashMap::new(),
            spans_u: super::spans(surface.degree_u, &surface.knots_u, surface.control_points.len()),
            spans_v: super::spans(
                surface.degree_v,
                &surface.knots_v,
                surface.control_points[0].len(),
            ),
            natural,
        }
    }
    fn net(&mut self, span: [usize; 2]) -> Result<&SpanNet> {
        use std::collections::btree_map::Entry;
        match self.nets.entry(span) {
            Entry::Occupied(entry) => Ok(entry.into_mut()),
            Entry::Vacant(entry) => {
                let net = span_net(self.surface, span)?;
                Ok(entry.insert(net))
            }
        }
    }
    /// Outward image bounds of an arbitrary UV rectangle, unioned over every
    /// overlapping original span. The same enclosure primitive as the public
    /// `rectangle_bounds`, but spans are converted to Bernstein nets once.
    pub fn rectangle_enclosure(&mut self, domain: [[f64; 2]; 2]) -> Result<[Interval; 3]> {
        let s = self.surface;
        if !self.validated {
            s.validate()?;
            self.validated = true;
        }
        crate::numerics::guards::require_finite_point(&domain[0], "rectangle u")?;
        crate::numerics::guards::require_finite_point(&domain[1], "rectangle v")?;
        let natural = self.natural;
        crate::check(
            (0..2).all(|k| {
                domain[k].iter().all(|x| x.is_finite())
                    && domain[k][0] >= natural[k][0]
                    && domain[k][1] <= natural[k][1]
                    && domain[k][0] <= domain[k][1]
            }),
            "Distance rectangle must lie in the surface domain",
        )?;
        // Move the cached span lists out while `enclosure` mutably borrows the
        // cache, then restore them even on error (no per-query allocation).
        let spans_u = std::mem::take(&mut self.spans_u);
        let spans_v = std::mem::take(&mut self.spans_v);
        let result = (|| -> Result<[Interval; 3]> {
            let mut union = [Interval::point(0.); 3];
            let mut set = false;
            for &u in &spans_u {
                for &v in &spans_v {
                    let rect = [
                        [
                            domain[0][0].max(s.knots_u[u]),
                            domain[0][1].min(s.knots_u[u + 1]),
                        ],
                        [
                            domain[1][0].max(s.knots_v[v]),
                            domain[1][1].min(s.knots_v[v + 1]),
                        ],
                    ];
                    if rect.iter().any(|d| d[0] > d[1]) {
                        continue;
                    }
                    let bounds = self.enclosed_rect_with_rows_cache([u, v], rect)?;
                    for axis in 0..3 {
                        if set {
                            union[axis] = Interval {
                                lo: union[axis].lo.min(bounds[axis].lo),
                                hi: union[axis].hi.max(bounds[axis].hi),
                            };
                        } else {
                            union[axis] = bounds[axis];
                        }
                    }
                    set = true;
                }
            }
            Ok(union)
        })();
        self.spans_u = spans_u;
        self.spans_v = spans_v;
        result
    }
    /// `rectangle_enclosure` variant that memoizes the v-restricted control
    /// rows of a span. Uniform grids query many cells of the same v-band, and
    /// the memoized rows are bitwise identical to recomputation.
    fn enclosed_rect_with_rows_cache(
        &mut self,
        span: [usize; 2],
        domain: [[f64; 2]; 2],
    ) -> Result<[Interval; 3]> {
        let s = self.surface;
        let [iu, iv] = span;
        self.net(span)?;
        let net = self.nets.get(&span).unwrap();
        let span_u = [s.knots_u[iu], s.knots_u[iu + 1]];
        let span_v = [s.knots_v[iv], s.knots_v[iv + 1]];
        let key = ([iu, iv], [domain[1][0].to_bits(), domain[1][1].to_bits()]);
        let (rows, row_len) = if let Some((rows, len)) = self.rows_cache.get(&key) {
            (rows.clone(), *len)
        } else {
            self.row_controls.clear();
            let mut row_len = 0;
            for row in &net.controls {
                bezier_restriction::restrict_into(
                    row,
                    span_v,
                    domain[1],
                    net.weights,
                    &mut self.restricted,
                    &mut self.scratch,
                )?;
                row_len = self.restricted.len();
                self.row_controls.extend_from_slice(&self.restricted);
            }
            let rows = self.row_controls.clone();
            self.rows_cache.insert(key, (rows.clone(), row_len));
            (rows, row_len)
        };
        let mut bounds = [Interval::point(0.); 3];
        let mut set = false;
        for j in 0..row_len {
            self.column.clear();
            for u in 0..net.controls.len() {
                self.column.push(rows[u * row_len + j]);
            }
            bezier_restriction::restrict_into(
                &self.column,
                span_u,
                domain[0],
                net.weights,
                &mut self.restricted,
                &mut self.scratch,
            )?;
            for h in &self.restricted {
                for axis in 0..3 {
                    let value = h[axis]
                        .div(h[3])?
                        .add(Interval::point(net.origin[axis]))?
                        .intersect(net.hull[axis][0], net.hull[axis][1])?;
                    if set {
                        bounds[axis] = Interval {
                            lo: bounds[axis].lo.min(value.lo),
                            hi: bounds[axis].hi.max(value.hi),
                        };
                    } else {
                        bounds[axis] = value;
                    }
                }
                set = true;
            }
        }
        Ok(bounds)
    }
    pub fn enclosure(
        &mut self,
        span: [usize; 2],
        domain: [[f64; 2]; 2],
    ) -> Result<[Interval; 3]> {
        let s = self.surface;
        let [iu, iv] = span;
        self.net(span)?;
        let net = self.nets.get(&span).unwrap();
        let span_u = [s.knots_u[iu], s.knots_u[iu + 1]];
        let span_v = [s.knots_v[iv], s.knots_v[iv + 1]];
        // Restrict every u-row along v, storing the rows flat. Then restrict
        // each v-column along u and fold the bounds. All split/restriction
        // buffers are reused, so a query does no heap allocation.
        self.row_controls.clear();
        let rows = net.controls.len();
        let mut row_len = 0;
        for row in &net.controls {
            bezier_restriction::restrict_into(
                row,
                span_v,
                domain[1],
                net.weights,
                &mut self.restricted,
                &mut self.scratch,
            )?;
            row_len = self.restricted.len();
            self.row_controls.extend_from_slice(&self.restricted);
        }
        let mut bounds = [Interval::point(0.); 3];
        let mut set = false;
        for j in 0..row_len {
            self.column.clear();
            for u in 0..rows {
                self.column.push(self.row_controls[u * row_len + j]);
            }
            bezier_restriction::restrict_into(
                &self.column,
                span_u,
                domain[0],
                net.weights,
                &mut self.restricted,
                &mut self.scratch,
            )?;
            for h in &self.restricted {
                for axis in 0..3 {
                    let value = h[axis]
                        .div(h[3])?
                        .add(Interval::point(net.origin[axis]))?
                        .intersect(net.hull[axis][0], net.hull[axis][1])?;
                    if set {
                        bounds[axis] = Interval {
                            lo: bounds[axis].lo.min(value.lo),
                            hi: bounds[axis].hi.max(value.hi),
                        };
                    } else {
                        bounds[axis] = value;
                    }
                }
                set = true;
            }
        }
        Ok(bounds)
    }
}
fn span_net(s: &Surface, span: [usize; 2]) -> Result<SpanNet> {
    let [iu, iv] = span;
    let origin = &s.control_points[iu - s.degree_u][iv - s.degree_v];
    let origin = [origin[0], origin[1], origin[2]];
    let mut scale: f64 = 0.;
    for i in iu - s.degree_u..=iu {
        for j in iv - s.degree_v..=iv {
            scale = scale.max(s.weights[i][j]);
        }
    }
    let mut weights = [f64::INFINITY, 0_f64];
    let mut controls = Vec::with_capacity(s.degree_u + 1);
    let mut hull = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for i in iu - s.degree_u..=iu {
        let mut row = Vec::with_capacity(s.degree_v + 1);
        for j in iv - s.degree_v..=iv {
            let ratio = s.weights[i][j] / scale;
            let w = if s.weights[i][j] == scale {
                Interval::point(1.)
            } else {
                Interval::new(ratio.next_down().max(0.), ratio.next_up()).unwrap()
            };
            weights[0] = weights[0].min(w.lo);
            weights[1] = weights[1].max(w.hi);
            let mut p = [Interval::point(0.); 4];
            for axis in 0..3 {
                let x = s.control_points[i][j][axis];
                hull[axis][0] = hull[axis][0].min(x);
                hull[axis][1] = hull[axis][1].max(x);
                p[axis] = Interval::point(x)
                    .sub(Interval::point(origin[axis])).unwrap()
                    .mul(w).unwrap();
            }
            p[3] = w;
            row.push(p);
        }
        controls.push(row);
    }
    // Convert the original span polynomial to its homogeneous Bernstein net
    // ONCE (blossom at the span endpoints), then subdivide that net per query.
    // Active B-spline controls are not Bernstein coefficients unless the span
    // is clamped at both ends, so this conversion is required for soundness.
    let span_domain = [
        [s.knots_u[iu], s.knots_u[iu + 1]],
        [s.knots_v[iv], s.knots_v[iv + 1]],
    ];
    let parameters = |degree: usize, d: [f64; 2]| -> Vec<Vec<f64>> {
        if d[0] == d[1] {
            return vec![vec![d[0]; degree]];
        }
        (0..=degree)
            .map(|k| {
                (0..degree)
                    .map(|j| if j < degree - k { d[0] } else { d[1] })
                    .collect()
            })
            .collect()
    };
    let us = parameters(s.degree_u, span_domain[0]);
    let vs = parameters(s.degree_v, span_domain[1]);
    let u_plans = us
        .iter()
        .map(|u| interpolation_plan(s.degree_u, &s.knots_u, iu, u))
        .collect::<Result<Vec<_>>>()?;
    let mut rows = Vec::with_capacity(controls.len());
    let mut net = Vec::with_capacity(us.len());
    for v in vs {
        let v_plan = interpolation_plan(s.degree_v, &s.knots_v, iv, &v)?;
        rows.clear();
        for row in &controls {
            rows.push(interpolate_planned(row, s.degree_v, &v_plan, weights)?);
        }
        for u_plan in &u_plans {
            net.push(interpolate_planned(&rows, s.degree_u, u_plan, weights)?);
        }
    }
    // `net` is ordered v-major x u-minor; transpose to u-major rows.
    let u_len = s.degree_u + 1;
    let mut rows_major = vec![Vec::with_capacity(s.degree_v + 1); u_len];
    for (index, h) in net.into_iter().enumerate() {
        rows_major[index % u_len].push(h);
    }
    Ok(SpanNet {
        controls: rows_major,
        weights,
        hull,
        origin,
    })
}

/// Per-rectangle homogeneous Bernstein-net arena for tessellation-style
/// subdivision. A root is the exact Bernstein net of one original knot span;
/// splitting at the exact midpoint halves the parameter rectangle with one
/// de Casteljau pass along a single axis. Every stored bound is the outward
/// dehomogenized convex hull of that net, so bounds enclose the true image.
pub struct SpanNetArena<'a> {
    surface: &'a Surface,
    nets: Vec<Option<FlatNet>>,
    free: Vec<usize>,
    column: Vec<[Interval; 4]>,
    left_col: Vec<[Interval; 4]>,
    right_col: Vec<[Interval; 4]>,
}
struct FlatNet {
    rows: usize,
    cols: usize,
    points: Vec<[Interval; 4]>,
    weights: [f64; 2],
    origin: [f64; 3],
    bounds: [[f64; 2]; 3],
    /// All span weights are exactly one, so every homogeneous weight is the
    /// exact point interval 1 and bounds need no division.
    non_rational: bool,
}

/// Exact-midpoint subdivision of a homogeneous interval net. For the exact
/// parameter 0.5 each child coefficient is the pointwise average of the two
/// parent coefficients, so the conservative interval is directly
/// `[next_down((lo_a + lo_b)/2), next_up((hi_a + hi_b)/2)]`; this avoids the
/// general blend-factor path's extra interval products and intersections.
fn split_midpoint_into(
    controls: &[[Interval; 4]],
    weights: [f64; 2],
    left: &mut Vec<[Interval; 4]>,
    right: &mut Vec<[Interval; 4]>,
) -> Result<()> {
    let len = controls.len();
    let mut d = [[Interval::point(0.); 4]; 33];
    d[..len].copy_from_slice(controls);
    left.clear();
    right.clear();
    left.reserve(len);
    right.reserve(len);
    left.push(d[0]);
    right.push(d[len - 1]);
    for remaining in (1..len).rev() {
        for j in 0..remaining {
            let a = d[j];
            let b = d[j + 1];
            for k in 0..4 {
                let lo = ((a[k].lo + b[k].lo) * 0.5).next_down();
                let hi = ((a[k].hi + b[k].hi) * 0.5).next_up();
                d[j][k] = Interval::new(lo, hi)?;
            }
            d[j][3] = d[j][3].intersect(weights[0], weights[1])?;
        }
        left.push(d[0]);
        right.push(d[remaining - 1]);
    }
    right.reverse();
    Ok(())
}

impl<'a> SpanNetArena<'a> {
    pub fn new(surface: &'a Surface) -> Self {
        Self {
            surface,
            nets: Vec::new(),
            free: Vec::new(),
            column: Vec::new(),
            left_col: Vec::new(),
            right_col: Vec::new(),
        }
    }
    fn net(&self, id: usize) -> &FlatNet {
        self.nets[id].as_ref().expect("live span net id")
    }
    fn store(&mut self, net: FlatNet) -> usize {
        if let Some(id) = self.free.pop() {
            self.nets[id] = Some(net);
            id
        } else {
            self.nets.push(Some(net));
            self.nets.len() - 1
        }
    }
    fn bounds_of(
        points: &[[Interval; 4]],
        origin: [f64; 3],
        non_rational: bool,
    ) -> Result<[[f64; 2]; 3]> {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in points.iter() {
            if non_rational {
                for axis in 0..3 {
                    let absolute = p[axis].add(Interval::point(origin[axis]))?;
                    lo[axis] = lo[axis].min(absolute.lo);
                    hi[axis] = hi[axis].max(absolute.hi);
                }
                continue;
            }
            let (dlo, dhi) = (p[3].lo, p[3].hi);
            for axis in 0..3 {
                let (nlo, nhi) = (p[axis].lo, p[axis].hi);
                // Positive-denominator quotient extremes need only two
                // divisions (case split on the numerator sign); outward one
                // ULP past the exact sum keeps the enclosure conservative.
                let absolute_lo;
                let absolute_hi;
                if dlo > 0. && dlo.is_finite() && dhi.is_finite() && nlo.is_finite() && nhi.is_finite() {
                    let (qlo, qhi) = if nlo >= 0. {
                        (nlo / dhi, nhi / dlo)
                    } else if nhi <= 0. {
                        (nlo / dlo, nhi / dhi)
                    } else {
                        (nlo / dlo, nhi / dlo)
                    };
                    absolute_lo = (qlo + origin[axis]).next_down();
                    absolute_hi = (qhi + origin[axis]).next_up();
                } else {
                    let absolute = p[axis]
                        .div(p[3])?
                        .add(Interval::point(origin[axis]))?;
                    absolute_lo = absolute.lo;
                    absolute_hi = absolute.hi;
                }
                lo[axis] = lo[axis].min(absolute_lo);
                hi[axis] = hi[axis].max(absolute_hi);
            }
        }
        Ok([[lo[0], hi[0]], [lo[1], hi[1]], [lo[2], hi[2]]])
    }
    /// Root net of one complete original span.
    pub fn root(&mut self, span: [usize; 2]) -> Result<usize> {
        let net = span_net(self.surface, span)?;
        let rows = net.controls.len();
        let cols = net.controls[0].len();
        let mut points = Vec::with_capacity(rows * cols);
        for row in &net.controls {
            points.extend_from_slice(row);
        }
        let origin = net.origin;
        let non_rational = net.weights == [1., 1.];
        let bounds = Self::bounds_of(&points, origin, non_rational)?;
        Ok(self.store(FlatNet {
            rows,
            cols,
            points,
            weights: net.weights,
            origin,
            bounds,
            non_rational,
        }))
    }
    /// Split a net in half along `axis` (0 = U rows, 1 = V columns). The even
    /// midpoint keeps every split parameter exactly representable; each child
    /// is a conservative Bernstein net of the corresponding half rectangle.
    pub fn split(&mut self, id: usize, axis: usize) -> Result<(usize, usize)> {
        let (rows, cols, weights, origin, non_rational) = {
            let net = self.net(id);
            (net.rows, net.cols, net.weights, net.origin, net.non_rational)
        };
        let parent = self.nets[id].take().expect("live span net id");
        // Reuse the parent's point buffer for the left child; only the right
        // child needs a fresh allocation.
        let mut left_points = parent.points;
        debug_assert_eq!(left_points.len(), rows * cols);
        let mut right_points = vec![[Interval::point(0.); 4]; rows * cols];
        if axis == 0 {
            for col in 0..cols {
                self.column.clear();
                for row in 0..rows {
                    self.column.push(left_points[row * cols + col]);
                }
                split_midpoint_into(
                    &self.column,
                    weights,
                    &mut self.left_col,
                    &mut self.right_col,
                )?;
                for row in 0..rows {
                    left_points[row * cols + col] = self.left_col[row];
                    right_points[row * cols + col] = self.right_col[row];
                }
            }
        } else {
            for row in 0..rows {
                self.column.clear();
                let start = row * cols;
                self.column.extend_from_slice(&left_points[start..start + cols]);
                split_midpoint_into(
                    &self.column,
                    weights,
                    &mut self.left_col,
                    &mut self.right_col,
                )?;
                left_points[start..start + cols].copy_from_slice(&self.left_col);
                right_points[start..start + cols].copy_from_slice(&self.right_col);
            }
        }
        let left_bounds = Self::bounds_of(&left_points, origin, non_rational)?;
        let right_bounds = Self::bounds_of(&right_points, origin, non_rational)?;
        let left_id = self.store(FlatNet {
            rows,
            cols,
            points: left_points,
            weights,
            origin,
            bounds: left_bounds,
            non_rational,
        });
        let right_id = self.store(FlatNet {
            rows,
            cols,
            points: right_points,
            weights,
            origin,
            bounds: right_bounds,
            non_rational,
        });
        self.free.push(id);
        Ok((left_id, right_id))
    }
    pub fn bounds(&self, id: usize) -> [[f64; 2]; 3] {
        self.net(id).bounds
    }
    pub fn release(&mut self, id: usize) {
        if self.nets[id].take().is_some() {
            self.free.push(id);
        }
    }
    /// Bytes retained per live net for the caller's memory admission.
    pub fn net_bytes(&self) -> usize {
        self.nets
            .iter()
            .map(|net| {
                net.as_ref()
                    .map_or(0, |net| std::mem::size_of::<FlatNet>() + net.points.capacity() * std::mem::size_of::<[Interval; 4]>())
            })
            .sum()
    }
}


#[cfg(test)]
mod cache_scratch_tests {
    use super::*;
    fn surface(degree: usize, clamped: bool) -> Surface {
        let mut knots = vec![0.; degree + 1];
        if !clamped {
            knots.extend([0.3, 0.7]);
        }
        knots.extend(std::iter::repeat_n(1., degree + 1));
        let n = knots.len() - degree - 1;
        let controls: Vec<Vec<Vec<f64>>> = (0..n)
            .map(|i| {
                (0..n)
                    .map(|j| {
                        let (x, y) = (i as f64 / (n - 1) as f64, j as f64 / (n - 1) as f64);
                        vec![x, y, 0.35 * (3. * x).sin() * (2. * y).cos()]
                    })
                    .collect()
            })
            .collect();
        let weights: Vec<Vec<f64>> = (0..n)
            .map(|i| {
                (0..n)
                    .map(|j| 0.6 + ((i * 5 + j * 3) % 7) as f64 * 0.2)
                    .collect()
            })
            .collect();
        Surface {
            degree_u: degree,
            degree_v: degree,
            knots_u: knots.clone(),
            knots_v: knots,
            control_points: controls,
            weights,
            periodic_u: false,
            periodic_v: false,
        }
    }
    /// Previous allocation-returning algorithm, kept verbatim as the bitwise
    /// reference for the reusable-buffer implementation.
    fn reference(net: &SpanNet, s: &Surface, span: [usize; 2], domain: [[f64; 2]; 2]) -> Result<[Interval; 3]> {
        let [iu, iv] = span;
        let rows = net
            .controls
            .iter()
            .map(|row| {
                bezier_restriction::restrict(
                    row,
                    [s.knots_v[iv], s.knots_v[iv + 1]],
                    domain[1],
                    net.weights,
                )
            })
            .collect::<Result<Vec<_>>>()?;
        let mut column = Vec::with_capacity(rows.len());
        let mut bounds = [Interval::point(0.); 3];
        let mut set = false;
        for j in 0..rows[0].len() {
            column.clear();
            column.extend(rows.iter().map(|row| row[j]));
            for h in bezier_restriction::restrict(
                &column,
                [s.knots_u[iu], s.knots_u[iu + 1]],
                domain[0],
                net.weights,
            )? {
                for axis in 0..3 {
                    let value = h[axis]
                        .div(h[3])?
                        .add(Interval::point(net.origin[axis]))?
                        .intersect(net.hull[axis][0], net.hull[axis][1])?;
                    if set {
                        bounds[axis] = Interval {
                            lo: bounds[axis].lo.min(value.lo),
                            hi: bounds[axis].hi.max(value.hi),
                        };
                    } else {
                        bounds[axis] = value;
                    }
                }
                set = true;
            }
        }
        Ok(bounds)
    }
    #[test]
    fn reusable_buffers_preserve_reference_interval_bits() {
        for degree in 1..=3 {
            for clamped in [false, true] {
                let s = surface(degree, clamped);
                s.validate().unwrap();
                let mut cache = SpanEnclosureCache::new(&s);
                let n = s.control_points.len();
                for span in degree..n {
                    let (a, b) = (s.knots_u[span], s.knots_u[span + 1]);
                    if a >= b {
                        continue;
                    }
                    let mut domains = vec![[[a, b], [a, b]]];
                    for step in 0..4 {
                        let lo = step as f64 / 6.;
                        let hi = 1. - step as f64 / 6.;
                        domains.push([[a + lo * (b - a), a + hi * (b - a)]; 2]);
                    }
                    domains.push([[a, a], [a, a]]);
                    domains.push([[a, b], [b, b]]);
                    domains.push([[a, a], [a, b]]);
                    for domain in domains {
                        let net = cache.net([span, span]).unwrap().clone();
                        let expected = reference(&net, &s, [span, span], domain).unwrap();
                        let actual = cache.enclosure([span, span], domain).unwrap();
                        for axis in 0..3 {
                            assert_eq!(
                                expected[axis].lo.to_bits(),
                                actual[axis].lo.to_bits(),
                                "lo degree={degree} clamped={clamped} span={span} domain={domain:?} axis={axis}"
                            );
                            assert_eq!(
                                expected[axis].hi.to_bits(),
                                actual[axis].hi.to_bits(),
                                "hi degree={degree} clamped={clamped} span={span} domain={domain:?} axis={axis}"
                            );
                        }
                    }
                }
            }
        }
    }
}

impl<'a> SpanNetArena<'a> {
    /// Upper bound on bytes retained by `max_cells` live nets of these degrees,
    /// for the caller's allocation admission.
    pub fn required_bytes(degree_u: usize, degree_v: usize, max_cells: usize) -> usize {
        let point = std::mem::size_of::<[Interval; 4]>();
        let net = std::mem::size_of::<FlatNet>();
        max_cells.saturating_mul(net + (degree_u + 1).saturating_mul(degree_v + 1).saturating_mul(point))
    }
}
