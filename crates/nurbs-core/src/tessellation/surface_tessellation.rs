//! Conforming rectangular refinement with continuous conservative error bounds.
use crate::{
    Result, check,
    distance::surface_distance::SpanNetArena,
    distance_bounds::{Interval as I, box_distance},
    foundation::guards::{Budget, require_finite_f64},
    numerics::progress::Control,
    resource,
    surface::Surface,
};
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Multiplicative bit mixer for exact `u`/`v` corner keys. Corner positions are
/// evaluated at most once per tessellation, so a cheap deterministic hasher
/// avoids SipHash overhead in the hot refinement loop.
#[derive(Default)]
struct CornerHasher(u64);
impl Hasher for CornerHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(word));
        }
    }
    fn write_u64(&mut self, value: u64) {
        let mut x = value.wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        self.0 ^= x ^ (x >> 31);
    }
}
type CornerCache = HashMap<[u64; 2], [f64; 3], BuildHasherDefault<CornerHasher>>;
fn corner_key(p: [f64; 2]) -> [u64; 2] {
    [p[0].to_bits(), p[1].to_bits()]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    Tolerance,
    WorkLimit,
    PrecisionLimit,
}
#[derive(Clone, Debug)]
pub struct Triangle {
    pub vertices: [usize; 3],
    pub error_upper: f64,
    pub within_tolerance: bool,
}
#[derive(Clone, Debug)]
pub struct Report {
    pub points: Vec<[f64; 3]>,
    pub parameters: Vec<[f64; 2]>,
    pub triangles: Vec<Triangle>,
    pub error_upper: f64,
    pub within_tolerance: bool,
    pub cells: usize,
    pub reason: StopReason,
}
struct Cell {
    span: [usize; 2],
    domain: [[f64; 2]; 2],
    points: [[f64; 3]; 4],
    error: f64,
    /// Live homogeneous Bernstein net of this rectangle in the arena.
    net: usize,
}
// Surface validation has already established a nondecreasing knot vector.
fn continuous_spans(knots: &[f64], degree: usize, count: usize) -> Result<Vec<usize>> {
    let mut run_length = 1;
    for (index, pair) in knots.windows(2).enumerate() {
        run_length = if pair[0] == pair[1] { run_length + 1 } else { 1 };
        if knots[degree] < knots[index + 1] && knots[index + 1] < knots[count] {
            check(
                run_length <= degree,
                "Continuous tessellation requires continuous interior knots",
            )?;
        }
    }
    Ok((degree..count).filter(|&i| knots[i] < knots[i + 1]).collect())
}

fn corners(d: [[f64; 2]; 2]) -> [[f64; 2]; 4] {
    [
        [d[0][0], d[1][0]],
        [d[0][1], d[1][0]],
        [d[0][1], d[1][1]],
        [d[0][0], d[1][1]],
    ]
}
fn measure_net(
    sampler: &crate::surface::SurfaceRefSampler<'_>,
    arena: &SpanNetArena<'_>,
    corners_cache: &mut CornerCache,
    span: [usize; 2],
    domain: [[f64; 2]; 2],
    net: usize,
) -> Result<Cell> {
    // Corners are positions only: the validated point path skips derivative
    // recurrences and per-call surface validation. Adjacent cells share corner
    // parameters exactly, so each distinct (u, v) pair is evaluated once.
    let mut points = [[0.; 3]; 4];
    for (i, p) in corners(domain).into_iter().enumerate() {
        let key = corner_key(p);
        if let Some(point) = corners_cache.get(&key) {
            points[i] = *point;
        } else {
            let point = sampler.point(p[0], p[1])?;
            corners_cache.insert(key, point);
            points[i] = point;
        }
    }
    let mut mesh = [I::point(0.); 3];
    for k in 0..3 {
        mesh[k] = I::new(
            points.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min),
            points
                .iter()
                .map(|p| p[k])
                .fold(f64::NEG_INFINITY, f64::max),
        )?;
    }
    // The arena bounds are the outward hull of this rectangle's own Bernstein
    // net, inherited from exact midpoint de Casteljau splits.
    let bounds = arena.bounds(net);
    let image = [
        I::new(bounds[0][0], bounds[0][1])?,
        I::new(bounds[1][0], bounds[1][1])?,
        I::new(bounds[2][0], bounds[2][1])?,
    ];
    let error = box_distance(&image, &mesh)?.1;
    Ok(Cell {
        span,
        domain,
        points,
        error,
        net,
    })
}
/// Covers every active knot rectangle. Refining an entire grid strip preserves
/// shared edges within the surface. max_cells counts all evaluated rectangles,
/// including replaced parents. Limits return the whole mesh with explicit flags.
/// Bounds certify corresponding positions and symmetric Hausdorff deviation;
/// they do not certify mesh topology or regularity. Periodic seams stay cut.
pub fn tessellate(surface: &Surface, tolerance: f64, max_cells: usize) -> Result<Report> {
    tessellate_with(surface, tolerance, max_cells, &mut Control::none())
}

/// [`tessellate`] with cooperative cancellation, progress (`done` counts
/// evaluated rectangles against `max_cells`) and a byte budget for the grid
/// and output buffers. A cancelled call returns `Cancelled` and no report.
pub fn tessellate_with(
    surface: &Surface,
    tolerance: f64,
    max_cells: usize,
    ctl: &mut Control<'_>,
) -> Result<Report> {
    surface.validate()?;
    require_finite_f64(tolerance, "tessellation tolerance")?;
    check(tolerance > 0., "Tessellation tolerance must be positive")?;
    check(
        (1..=100000).contains(&max_cells),
        "Tessellation needs 1..100000 cells",
    )?;
    let spans = [
        continuous_spans(&surface.knots_u, surface.degree_u, surface.control_points.len())?,
        continuous_spans(&surface.knots_v, surface.degree_v, surface.control_points[0].len())?,
    ];
    ctl.memory.admit::<u8>(
        SpanNetArena::required_bytes(surface.degree_u, surface.degree_v, max_cells),
        "surface-tessellation.nets",
    )?;
    let mut arena = SpanNetArena::new(surface);
    let sampler = crate::surface::SurfaceRefSampler::new(surface)?;
    ctl.memory.admit::<([u64; 2], [f64; 3])>(
        max_cells.saturating_mul(2),
        "surface-tessellation.corner-cache",
    )?;
    let mut corners_cache: CornerCache =
        CornerCache::with_capacity_and_hasher(max_cells.saturating_mul(2), BuildHasherDefault::default());
    if spans[0].len() * spans[1].len() > max_cells {
        return Err(resource(
            "Initial surface knot rectangles exceed the cell budget",
        ));
    }
    let total = max_cells as u64;
    ctl.begin("surface-tessellation", total)?;
    // Worst case: max_cells live rectangles and their output triangles.
    ctl.memory.admit::<Cell>(max_cells, "surface-tessellation.grid")?;
    ctl.memory.admit::<Triangle>(max_cells * 2, "surface-tessellation.triangles")?;
    let mut grid = ctl.memory.vec::<Cell>(max_cells, "surface-tessellation.grid")?;
    let mut tail: Vec<Cell> = ctl.memory.vec::<Cell>(max_cells, "surface-tessellation.spare")?;
    for &u in &spans[0] {
        for &v in &spans[1] {
            ctl.step(grid.len() as u64 + 1, total)?;
            let span = [u, v];
            let domain = [
                [surface.knots_u[u], surface.knots_u[u + 1]],
                [surface.knots_v[v], surface.knots_v[v + 1]],
            ];
            let net = arena.root(span)?;
            grid.push(measure_net(&sampler, &arena, &mut corners_cache, span, domain, net)?);
        }
    }
    let mut work = grid.len();
    // Единый бюджетный guard (пункт 1065) поверх лимита ячеек: каждый раунд
    // измельчения — один тик; wall-clock страховка на путевых точках.
    let mut guard = Budget::with_iterations(max_cells)?.guard("surface-tessellation.refinement");
    let reason = loop {
        guard.tick()?;
        guard.check()?;
        ctl.step(work as u64, total)?;
        let worst = grid
            .iter()
            .max_by(|a, b| a.error.total_cmp(&b.error))
            .unwrap();
        if worst.error <= tolerance {
            break StopReason::Tolerance;
        }
        let d = worst.domain;
        let span = worst.span;
        let ratios = [
            (d[0][1] - d[0][0]) / (surface.knots_u[span[0] + 1] - surface.knots_u[span[0]]),
            (d[1][1] - d[1][0]) / (surface.knots_v[span[1] + 1] - surface.knots_v[span[1]]),
        ];
        let preferred = usize::from(ratios[1] > ratios[0]);
        let mut choice = None;
        let mut representable = false;
        for axis in [preferred, 1 - preferred] {
            let midpoint = d[axis][0] * 0.5 + d[axis][1] * 0.5;
            if !(d[axis][0] < midpoint && midpoint < d[axis][1]) {
                continue;
            }
            representable = true;
            let strip = grid.iter().filter(|c| c.domain[axis] == d[axis]).count();
            if work + 2 * strip <= max_cells {
                choice = Some((axis, midpoint, strip));
                break;
            }
        }
        let Some((axis, midpoint, strip)) = choice else {
            break if representable {
                StopReason::WorkLimit
            } else {
                StopReason::PrecisionLimit
            };
        };
        // Replace the strip in place and append its second halves: unchanged
        // cells are never copied, and the grid only grows by `strip` per
        // refinement instead of being rebuilt from scratch.
        tail.clear();
        let mut measured = work as u64;
        for c in grid.iter_mut() {
            if c.domain[axis] != d[axis] {
                continue;
            }
            let span = c.span;
            let parent_domain = c.domain;
            let (left, right) = arena.split(c.net, axis)?;
            let mut first = parent_domain;
            first[axis][1] = midpoint;
            let mut second = parent_domain;
            second[axis][0] = midpoint;
            measured += 1;
            ctl.step(measured, total)?;
            *c = measure_net(&sampler, &arena, &mut corners_cache, span, first, left)?;
            measured += 1;
            ctl.step(measured, total)?;
            tail.push(measure_net(
                &sampler,
                &arena,
                &mut corners_cache,
                span,
                second,
                right,
            )?);
        }
        grid.append(&mut tail);
        work += 2 * strip;
    };
    let mut out = Report {
        points: ctl.memory.vec(grid.len() + 1, "surface-tessellation.points")?,
        parameters: ctl.memory.vec(grid.len() + 1, "surface-tessellation.parameters")?,
        triangles: ctl.memory.vec(grid.len() * 2, "surface-tessellation.triangles")?,
        error_upper: 0.,
        within_tolerance: reason == StopReason::Tolerance,
        cells: work,
        reason,
    };
    let mut ids = BTreeMap::new();
    for c in grid {
        let mut vertices = [0; 4];
        for (i, uv) in corners(c.domain).into_iter().enumerate() {
            let key = uv.map(|x| if x == 0. { 0 } else { x.to_bits() });
            vertices[i] = *ids.entry(key).or_insert_with(|| {
                let id = out.points.len();
                out.points.push(c.points[i]);
                out.parameters.push(uv);
                id
            });
        }
        out.error_upper = out.error_upper.max(c.error);
        for order in [[0, 1, 2], [0, 2, 3]] {
            out.triangles.push(Triangle {
                vertices: order.map(|i| vertices[i]),
                error_upper: c.error,
                within_tolerance: c.error <= tolerance,
            });
        }
    }
    // Метрика отчёта обязана быть конечной: NaN в отчёте — баг, не данные.
    require_finite_f64(out.error_upper, "tessellation error_upper")?;
    ctl.finish(total, None)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Плоский патч z = 0 на [0,1]², бикубический, clamped.
    fn plane() -> Surface {
        let (n, p) = (4usize, 3usize);
        let knots = vec![0., 0., 0., 0., 1., 1., 1., 1.];
        let greville: Vec<f64> = (0..n).map(|i| i as f64 / (n - 1) as f64).collect();
        let mut control_points = vec![vec![vec![0.; 3]; n]; n];
        for i in 0..n {
            for j in 0..n {
                control_points[i][j] = vec![greville[i], greville[j], 0.];
            }
        }
        Surface {
            degree_u: p,
            degree_v: p,
            knots_u: knots.clone(),
            knots_v: knots,
            control_points,
            weights: vec![vec![1.; n]; n],
            periodic_u: false,
            periodic_v: false,
        }
    }

    #[test]
    fn rejects_non_finite_tolerance_with_param_name() {
        let s = plane();
        let err = tessellate(&s, f64::NAN, 100).unwrap_err();
        assert_eq!(err.code, crate::INVALID_INPUT, "{err:?}");
        assert!(err.contains("tessellation tolerance"), "{err}");
        assert!(tessellate(&s, f64::INFINITY, 100).is_err());
        assert!(tessellate(&s, -1., 100).is_err());
        assert!(tessellate(&s, 0.1, 0).is_err());
    }

    #[test]
    fn flat_plane_tessellates_within_tolerance_with_finite_metrics() {
        let s = plane();
        // Консервативные интервальные границы шире нуля даже на плоскости:
        // берём допуск с запасом.
        let report = tessellate(&s, 1., 1000).unwrap();
        assert!(report.within_tolerance, "reason {:?}", report.reason);
        assert_eq!(report.reason, StopReason::Tolerance);
        assert!(report.error_upper.is_finite());
        assert!(report.error_upper <= 1.);
        assert!(!report.triangles.is_empty());
        assert!(report.points.iter().flatten().all(|v| v.is_finite()));
    }

    #[test]
    fn refinement_budget_guard_is_a_named_stage() {
        // Истощение бюджета измельчения носит имя стадии.
        let mut guard = Budget::with_iterations(1)
            .unwrap()
            .guard("surface-tessellation.refinement");
        guard.tick().unwrap();
        let err = guard.tick().unwrap_err();
        assert_eq!(err.code, crate::RESOURCE_LIMIT, "{err:?}");
        assert!(err.contains("surface-tessellation.refinement"), "{err}");
    }
}
