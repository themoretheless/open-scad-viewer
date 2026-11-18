//! Root-valued edge restrictions and literal closed world incidence. This is
//! not an embedded Jordan contour or a retained material/solid certificate.
use super::*;
use num_traits::ToPrimitive;
#[derive(Clone, Debug)]
pub struct OriginalSsRootEdge {
    start: QualifiedOriginalSsPort,
    end: QualifiedOriginalSsPort,
    forward: bool,
}
impl OriginalSsRootEdge {
    pub fn new(start: QualifiedOriginalSsPort, end: QualifiedOriginalSsPort) -> Result<Self> {
        check(
            start.target().same_definition(end.target())?,
            "Root edge endpoints belong to different original root graphs",
        )?;
        let a = start.parameter_bounds();
        let b = end.parameter_bounds();
        let forward = if a[1] < b[0] {
            true
        } else {
            check(
                b[1] < a[0],
                "Root-valued edge endpoint order remains unproved",
            )?;
            false
        };
        Ok(Self {
            start,
            end,
            forward,
        })
    }
    pub fn start(&self) -> &QualifiedOriginalSsPort {
        &self.start
    }
    pub fn end(&self) -> &QualifiedOriginalSsPort {
        &self.end
    }
    pub fn curve(&self) -> &Arc<OriginalSsRootCurve> {
        self.start.target()
    }
    pub fn forward(&self) -> bool {
        self.forward
    }
    pub fn parameter_bounds(&self) -> [Q; 2] {
        let a = self.start.parameter_bounds();
        let b = self.end.parameter_bounds();
        [
            a[0].clone().min(b[0].clone()),
            a[1].clone().max(b[1].clone()),
        ]
    }
    /// Inner clock interval guaranteed to belong to the edge in original UV.
    /// Algebraic endpoint uncertainty shrinks this interval conservatively.
    pub fn original_inner_clock(&self) -> Result<[Q; 2]> {
        self.inner_clock(false)
    }

    /// Recover exact rational endpoints using the projected clock polynomial.
    /// Other endpoints keep their conservative inward bounds.
    pub fn original_inner_clock_with_projection(&self) -> Result<[Q; 2]> {
        self.inner_clock(true)
    }

    fn inner_clock(&self, project: bool) -> Result<[Q; 2]> {
        let axis = match self.curve().free_axis() {
            FiberAxis::FirstU => 0,
            FiberAxis::FirstV => 1,
            FiberAxis::SecondU => 2,
            FiberAxis::SecondV => 3,
        };
        let [offset, scale] = &frames::frame(self.curve())?[axis];
        let (low, high) = if self.forward {
            (&self.start, &self.end)
        } else {
            (&self.end, &self.start)
        };
        let endpoint = |port: &QualifiedOriginalSsPort, inward: usize| {
            let bounds = port.parameter_bounds();
            if project && bounds[0] != bounds[1] && port.phase() == [0; 4]
                && port.kind() == OriginalSsPortKind::OriginalParameterRoot
                && let Ok(point) = port.point().reparameterize_to(
                    self.curve().clone(), Default::default(), Default::default(),
                )
                && let Some(point) = point.algebraic_point()
            {
                let coefficients = point.clock().polynomial();
                if let [constant, linear] = coefficients {
                    let exact = -constant / linear;
                    if bounds[0] <= exact && exact <= bounds[1] {
                        return offset + scale * exact;
                    }
                }
                // CAD knots and selector clocks often have short dyadic
                // representations. Use the interval only to propose one.
                let midpoint = (&bounds[0] + &bounds[1]) / Q::from_integer(2.into());
                for bits in 0..=32 {
                    let denominator = Q::from_integer((1_i64 << bits).into());
                    let candidate = (&midpoint * &denominator).round() / denominator;
                    if bounds[0] <= candidate && candidate <= bounds[1]
                        && point.clock().equals_rational(&candidate, Default::default())
                            .is_ok_and(|(equal, _)| equal)
                    {
                        return offset + scale * candidate;
                    }
                }
            }
            offset + scale * &bounds[inward]
        };
        Ok([endpoint(low, 1), endpoint(high, 0)])
    }
    /// Bound one original UV coordinate over this entire edge by its
    /// exact source clock or a shared affine world-coordinate identity.
    pub fn affine_support_range(&self, support: usize, axis: usize) -> Result<Option<[f64; 2]>> {
        check(support < 2 && axis < 2, "Invalid SS edge coordinate")?;
        let curve = self.curve();
        let free = curve.free_axis().index();
        let [offset, scale] = &frames::frame(curve)?[free];
        let clock = self.parameter_bounds().map(|t| offset + scale * t);
        let mapped = if 2 * support + axis == free {
            clock
        } else {
            use crate::surface_injectivity::exact_affine_xy::native_coordinate;
            let source = curve.source();
            let surfaces = [source.first(), source.second()];
            let relation = (0..3).find_map(|world| {
                Some((
                    native_coordinate(surfaces[free / 2], free % 2, world).ok()?,
                    native_coordinate(surfaces[support], axis, world).ok()?,
                ))
            });
            let Some(([source_origin, source_slope], [target_origin, target_slope])) = relation else {
                return Ok(None);
            };
            clock.map(|t| (&source_origin + &source_slope * t - &target_origin) / &target_slope)
        };
        let [a, b] = mapped;
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        Ok(Some([frames::outward(lo)?[0], frames::outward(hi)?[1]]))
    }

    pub fn enclose(&self, limits: OriginalSsCurveLimits) -> Result<OriginalSsCurveBounds> {
        let bounds = self.parameter_bounds();
        let natural = self.curve().parameter_domain();
        let mut d = [0.; 2];
        for k in 0..2 {
            let x = bounds[k]
                .to_f64()
                .filter(|x| x.is_finite())
                .ok_or_else(|| crate::input("Root-valued edge clock overflow"))?;
            let q = Q::from_float(x).unwrap();
            d[k] = if k == 0 {
                if q > bounds[k] { x.next_down() } else { x }
            } else {
                if q < bounds[k] { x.next_up() } else { x }
            };
        }
        d[0] = d[0].max(natural[0]);
        d[1] = d[1].min(natural[1]);
        self.curve().enclose(d, limits)
    }
    pub fn reverify(&self) -> Result<()> {
        self.start.reverify()?;
        self.end.reverify()?;
        let fresh = Self::new(self.start.clone(), self.end.clone())?;
        check(
            fresh.forward == self.forward,
            "Original root edge direction changed",
        )
    }
}
#[derive(Clone, Debug)]
pub struct OriginalSsRootWire {
    edges: Vec<OriginalSsRootEdge>,
}
impl OriginalSsRootWire {
    pub fn new(edges: Vec<OriginalSsRootEdge>) -> Result<Self> {
        check(
            (1..=256).contains(&edges.len()),
            "Original root wire requires bounded nonempty edges",
        )?;
        for i in 0..edges.len() {
            check(
                edges[i]
                    .end()
                    .point()
                    .same_selector(edges[(i + 1) % edges.len()].start().point()),
                "Original root wire is not closed by shared exact selectors",
            )?;
        }
        Ok(Self { edges })
    }
    /// Recover directed cycles from already selected boundary fragments.
    /// Shared selectors join fragments from different original graph pairs.
    /// A branch at a selected vertex requires sector selection upstream.
    pub fn assemble_selected_cycles(edges: Vec<OriginalSsRootEdge>) -> Result<Vec<Self>> {
        check(
            (1..=256).contains(&edges.len()),
            "SS boundary assembly requires bounded nonempty fragments",
        )?;
        let mut successor = Vec::with_capacity(edges.len());
        let mut incoming = vec![false; edges.len()];
        for edge in &edges {
            let mut matches = edges.iter().enumerate().filter(|(_, next)| {
                edge.end().point().same_selector(next.start().point())
            });
            let (next, _) = matches.next()
                .ok_or_else(|| crate::input("Selected SS boundary has an open endpoint"))?;
            check(
                matches.next().is_none() && !incoming[next],
                "Selected SS boundary branches at an exact vertex",
            )?;
            incoming[next] = true;
            successor.push(next);
        }
        let mut fragments: Vec<_> = edges.into_iter().map(Some).collect();
        let mut cycles = Vec::new();
        for first in 0..fragments.len() {
            if fragments[first].is_none() {
                continue;
            }
            let mut cycle = Vec::new();
            let mut index = first;
            loop {
                cycle.push(fragments[index].take()
                    .ok_or_else(|| crate::input("Selected SS boundary has inconsistent incidence"))?);
                index = successor[index];
                if index == first {
                    break;
                }
            }
            cycles.push(Self::new(cycle)?);
        }
        Ok(cycles)
    }

    /// Reconcile independent endpoint owners by exact original graph/root
    /// identity, then retain ordinary literal incidence in the returned wire.
    pub fn reconcile_selectors(edges: Vec<OriginalSsRootEdge>, limits: SsAlgebraicClockLimits) -> Result<Self> {
        check((1..=256).contains(&edges.len()),"SS reconciliation requires bounded nonempty edges")?;
        let mut joined=Vec::with_capacity(edges.len());
        for i in 0..edges.len() {
            let edge=&edges[i];
            let next=&edges[(i+1)%edges.len()];
            let end=if edge.end().point().same_selector(next.start().point()) {
                edge.end().clone()
            } else {edge.end().rebind_equivalent(next.start().point().clone(),limits)?};
            joined.push(OriginalSsRootEdge::new(edge.start().clone(),end)?);
        }
        Self::new(joined)
    }
    pub fn edges(&self) -> &[OriginalSsRootEdge] {
        &self.edges
    }
    pub fn reverify(&self) -> Result<()> {
        for edge in &self.edges {
            edge.reverify()?;
        }
        Self::new(self.edges.clone()).map(|_| ())
    }
}
mod winding;
pub use winding::{OriginalSsWindingLimits,QualifiedOriginalSsWinding,qualify_original_ss_winding};
mod path_parity;
pub use path_parity::{OriginalSsPathLimits,QualifiedOriginalSsPathParity,qualify_original_ss_path_box_parity,qualify_original_ss_path_parity};
impl OriginalSsRootWire {
    /// Certify a winding number on a shared nonperiodic support. Each edge
    /// names its local support slot, and the joins must preserve native UV.
    pub fn mixed_winding_box(
        &self,
        supports: &[usize],
        query: [[f64; 2]; 2],
        limits: OriginalSsWindingLimits,
    ) -> Result<QualifiedOriginalSsWinding> {
        winding::qualify_mixed_box(self, supports, query, limits)
    }

    /// One winding for every point of a closed UV query box, not just its
    /// midpoint. Entire original arcs must be separated from the whole box.
    pub fn winding_box(&self,support:usize,query:[[f64;2];2],limits:OriginalSsWindingLimits)->Result<QualifiedOriginalSsWinding> {
        winding::qualify_box(self,support,query,limits)
    }
}
