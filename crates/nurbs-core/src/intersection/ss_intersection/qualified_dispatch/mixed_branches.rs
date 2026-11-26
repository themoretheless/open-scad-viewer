//! Disjoint branch owners from a separating slice of a shared affine projection.
use super::*;
use fiber_coverage::AffineGraphExclusion;
use num_rational::BigRational;

#[derive(Clone, Debug, PartialEq)]
enum OpenArc {
    Axial([[BigRational; 4]; 2]),
    Strip(fiber_coverage::GraphStripArc),
}

fn open_arc(
    graph: &AffineGraphExclusion,
    domain: Domain,
    axis: usize,
) -> crate::Result<Option<OpenArc>> {
    // Geometric confinement alone also accepts a repeated axial factor.
    // Require one simple transverse root before exposing a regular trim.
    let Some(strip) = graph.strip_arc(domain, axis)? else {
        return Ok(None);
    };
    if let Some(ends) = graph.axial_segment(domain)? {
        return Ok(Some(OpenArc::Axial(ends)));
    }
    Ok(Some(OpenArc::Strip(strip)))
}

type Domain = [[f64; 2]; 4];

#[derive(Clone, Debug)]
pub struct QualifiedSeparatedSsBranches {
    source: FiberSources,
    open_domain: Domain,
    closed_domain: Domain,
    tightened: bool,
    axis: usize,
    cut: f64,
    open_above: bool,
    open_arc: OpenArc,
    closed: QualifiedClosedFiberBranches,
}

impl QualifiedSeparatedSsBranches {
    /// Both original UV pairs at one open-arc station. The algebraic root
    /// stays enclosed on both carriers, including at the two boundary ports.
    pub fn open_parameter_bounds(
        &self,
        fraction: &BigRational,
        refinements: usize,
    ) -> crate::Result<[[BigRational; 2]; 4]> {
        crate::check(
            fraction.numer().bits() <= 4096
                && fraction.denom().bits() <= 4096
                && fraction >= &BigRational::from_integer(0.into())
                && fraction <= &BigRational::from_integer(1.into())
                && refinements <= 256,
            "Invalid open branch station or refinement allowance",
        )?;
        Ok(match &self.open_arc {
            OpenArc::Axial([start, end]) => std::array::from_fn(|k| {
                let v = &start[k] + fraction * (&end[k] - &start[k]);
                [v.clone(), v]
            }),
            OpenArc::Strip(arc) => arc.station(fraction, refinements),
        })
    }

    pub fn open_parameter_bounds_at(
        &self,
        fraction: f64,
        refinements: usize,
    ) -> crate::Result<[[BigRational; 2]; 4]> {
        let t = BigRational::from_float(fraction)
            .ok_or_else(|| crate::input("Invalid open branch station"))?;
        self.open_parameter_bounds(&t, refinements)
    }

    /// Intersection of outward spatial enclosures from both original carriers.
    pub fn root_world_bounds(&self, uv: [[f64; 2]; 4]) -> crate::Result<[[f64; 2]; 3]> {
        self.source.root_world_bounds(uv)
    }

    pub fn open_station(
        &self,
        fraction: f64,
        refinements: usize,
    ) -> crate::Result<([[BigRational; 2]; 4], [[f64; 2]; 3])> {
        let native = self.open_parameter_bounds_at(fraction, refinements)?;
        let mut uv = [[0.; 2]; 4];
        for k in 0..4 {
            for end in 0..2 {
                uv[k][end] = fiber_coverage::outward_scalar(&native[k][end], end == 1)?;
            }
        }
        Ok((native, self.root_world_bounds(uv)?))
    }

    /// Native UV axis and natural-domain shore on the closed side of the separator.
    pub fn closed_shore(&self, support: usize) -> crate::Result<(usize, usize, [[f64; 2]; 2])> {
        crate::check(support < 2, "Invalid mixed SS support")?;
        let natural = closed_proposals::natural_product(&self.source);
        let mut high = !self.open_above;
        if support == 1 {
            let graph = AffineGraphExclusion::new(&self.source)?;
            let [a, b] = natural[self.axis];
            let a = graph.matching_parameter(self.axis, a)?;
            let b = graph.matching_parameter(self.axis, b)?;
            crate::check(
                a[1] < b[0] || b[1] < a[0],
                "Unresolved SS projection direction",
            )?;
            high ^= b[1] < a[0];
        }
        Ok((
            self.axis,
            usize::from(high),
            [natural[2 * support], natural[2 * support + 1]],
        ))
    }

    pub fn on_positive_side_of_other(&self, support: usize, uv: [f64; 2]) -> crate::Result<bool> {
        AffineGraphExclusion::new(&self.source)?.positive_side(support, uv)
    }

    /// Original first-support window containing only the spanning open arc.
    pub fn open_source_window(&self) -> (usize, [[f64; 2]; 2]) {
        (self.axis, [self.open_domain[0], self.open_domain[1]])
    }

    pub fn closed_branches(&self) -> &QualifiedClosedFiberBranches {
        &self.closed
    }

    pub fn source(&self) -> &FiberSources {
        &self.source
    }

    pub fn reverify(&self) -> crate::Result<()> {
        let graph = AffineGraphExclusion::new(&self.source)?;
        let (open, closed) = domains(&self.source, &graph, self.axis, self.cut, self.open_above)?;
        let closed = if self.tightened {
            tighten(&graph, closed)?
        } else {
            closed
        };
        crate::check(
            open == self.open_domain
                && closed == self.closed_domain
                && open_arc(&graph, open, self.axis)?.as_ref() == Some(&self.open_arc)
                && self.closed.owner().proof().coverage().domain() == closed,
            "Separated SS partition or original axial branch changed",
        )?;
        self.closed.reverify()
    }
}

fn domains(
    source: &FiberSources,
    graph: &AffineGraphExclusion,
    axis: usize,
    cut: f64,
    open_above: bool,
) -> crate::Result<(Domain, Domain)> {
    let mut open = closed_proposals::natural_product(source);
    let mut closed = open;
    open[axis][usize::from(!open_above)] = cut;
    closed[axis][usize::from(open_above)] = cut;
    // Equal projected coordinates are necessary at every original root.
    // Round the image of the retained interval out on the other carrier.
    match_projection(graph, &mut closed, axis)?;
    Ok((open, closed))
}

fn match_projection(
    graph: &AffineGraphExclusion,
    domain: &mut Domain,
    axis: usize,
) -> crate::Result<()> {
    let [a, b] = domain[axis].map(|t| graph.matching_parameter(axis, t));
    let (a, b) = (a?, b?);
    let other = axis + 2;
    domain[other][0] = domain[other][0].max(a[0].min(b[0]));
    domain[other][1] = domain[other][1].min(a[1].max(b[1]));
    Ok(())
}

/// Remove a shore only when the *closed* discarded slab is root-free.
/// This preserves the full component census and gives the proposal grid
/// more resolution around physically small loops.
fn tighten(graph: &AffineGraphExclusion, mut domain: Domain) -> crate::Result<Domain> {
    for _ in 0..2 {
        for axis in 0..2 {
            for end in 0..2 {
                let [lo, hi] = domain[axis];
                let cut = if end == 0 {
                    0.75 * lo + 0.25 * hi
                } else {
                    0.25 * lo + 0.75 * hi
                };
                if !(lo < cut && cut < hi) {
                    continue;
                }
                let mut discarded = domain;
                discarded[axis][1 - end] = cut;
                if graph.excludes_subdivided(discarded, 32)?.0 {
                    let mut candidate = domain;
                    candidate[axis][end] = cut;
                    match_projection(graph, &mut candidate, axis)?;
                    if candidate[axis + 2][0] < candidate[axis + 2][1] {
                        domain = candidate;
                    }
                }
            }
        }
    }
    Ok(domain)
}

pub(super) fn attempt(
    source: &FiberSources,
    limits: ClosedSSBuildLimits,
) -> crate::Result<Option<QualifiedSeparatedSsBranches>> {
    let Ok(graph) = AffineGraphExclusion::new(source) else {
        return Ok(None);
    };
    let natural = closed_proposals::natural_product(source);
    for axis in 0..2 {
        let [lo, hi] = natural[axis];
        for fraction in [0.25, 0.75, 0.5, 0.375, 0.625, 0.125, 0.875] {
            let cut = (1. - fraction) * lo + fraction * hi;
            if !(lo < cut && cut < hi) {
                continue;
            }
            for open_above in [false, true] {
                let (open_domain, closed_domain) = domains(source, &graph, axis, cut, open_above)?;
                if closed_domain[axis + 2][0] >= closed_domain[axis + 2][1] {
                    continue;
                }
                let Some(open_arc) = open_arc(&graph, open_domain, axis)? else {
                    continue;
                };
                // A segment ending at the separating plane may continue on the
                // other side. Only complete, strictly interior closed owners
                // qualify there, so no such continuation can be discarded.
                // Opposite parameter directions can put the first sparse native
                // grid on just one side of successive projection overlaps.
                // Prefer the root-preserving compact window and staggered stations
                // when the carriers run in opposite directions.
                let reflected = (0..2).any(|k| {
                    let [a, b] = natural[k].map(|x| graph.matching_parameter(k, x));
                    matches!((a,b), (Ok(a),Ok(b)) if b[1] < a[0])
                });
                for tightened in [reflected, !reflected] {
                    let window = if tightened {
                        tighten(&graph, closed_domain)?
                    } else {
                        closed_domain
                    };
                    if tightened && window == closed_domain && !reflected {
                        continue;
                    }
                    let closed =
                        match construct_closed_branches(source, Some(window), limits, tightened) {
                            Ok(owner) if !owner.branches().is_empty() => owner,
                            Err(e) if e.code == crate::RESOURCE_LIMIT => return Err(e),
                            _ => continue,
                        };
                    return Ok(Some(QualifiedSeparatedSsBranches {
                        source: source.clone(),
                        open_domain,
                        closed_domain: window,
                        tightened,
                        axis,
                        cut,
                        open_above,
                        open_arc,
                        closed,
                    }));
                }
            }
        }
    }
    Ok(None)
}

/// A single simple root on every transverse section of a specified product
/// window. The two surface parameterizations can have exchanged U and V.
#[derive(Clone, Debug)]
pub struct QualifiedOriginalStripArc {
    source: FiberSources,
    domain: Domain,
    solved: usize,
    swapped: bool,
    strip: fiber_coverage::GraphStripArc,
}

impl QualifiedOriginalStripArc {
    pub fn qualify(source: &FiberSources, domain: Domain, solved: usize) -> crate::Result<Self> {
        crate::check(
            solved < 2 && domain.iter().all(|r| r[0] < r[1]),
            "Invalid original strip domain",
        )?;
        for swapped in [false, true] {
            let mut view_domain = domain;
            let view;
            let pair = if swapped {
                let second = source.second();
                if second.periodic_u || second.periodic_v {
                    continue;
                }
                view_domain.swap(2, 3);
                view =
                    FiberSources::new(source.first(), &crate::gordon::transpose(second.clone()))?;
                &view
            } else {
                source
            };
            if let Ok(graph) = AffineGraphExclusion::new(pair)
                && let Some(strip) = graph.strip_arc(view_domain, solved)?
            {
                return Ok(Self {
                    source: source.clone(),
                    domain,
                    solved,
                    swapped,
                    strip,
                });
            }
        }
        Err(crate::input(
            "Original strip lacks a unique transverse root on every section",
        ))
    }

    pub fn station(
        &self,
        fraction: f64,
        refinements: usize,
    ) -> crate::Result<[[BigRational; 2]; 4]> {
        crate::check(
            (0.0..=1.0).contains(&fraction) && refinements <= 256,
            "Invalid original strip station",
        )?;
        let mut uv = self
            .strip
            .station(&BigRational::from_float(fraction).unwrap(), refinements);
        if self.swapped {
            uv.swap(2, 3);
        }
        Ok(uv)
    }

    pub fn reverify(&self) -> crate::Result<()> {
        let fresh = Self::qualify(&self.source, self.domain, self.solved)?;
        crate::check(
            fresh.swapped == self.swapped && fresh.strip == self.strip,
            "Original strip proof has changed",
        )
    }

    /// Prove the complementary parameter slab contains only regular closed
    /// branches. The returned owner's second UV pair is transposed exactly
    /// when the flag is true; its first support is always the original chart.
    pub fn complete_partition(
        &self,
        limits: ClosedSSBuildLimits,
    ) -> crate::Result<(QualifiedSeparatedSsBranches, bool)> {
        let transposed;
        let pair = if self.swapped {
            transposed = FiberSources::new(
                self.source.first(),
                &crate::gordon::transpose(self.source.second().clone()),
            )?;
            &transposed
        } else {
            &self.source
        };
        let natural = closed_proposals::natural_product(pair);
        let mut domain = self.domain;
        if self.swapped {
            domain.swap(2, 3);
        }
        let axis = self.solved;
        let open_above = domain[axis][0] != natural[axis][0];
        let cut = domain[axis][usize::from(!open_above)];
        let graph = AffineGraphExclusion::new(pair)?;
        let (open, closed) = domains(pair, &graph, axis, cut, open_above)?;
        crate::check(
            open == domain && natural[axis][0] < cut && cut < natural[axis][1],
            "Complete partition requires one original spanning strip",
        )?;
        let arc = open_arc(&graph, open, axis)?
            .ok_or_else(|| crate::input("Lost original spanning arc"))?;
        let compact = tighten(&graph, closed)?;
        let closed_branches = construct_closed_branches(pair, Some(compact), limits, true)?;
        let partition = QualifiedSeparatedSsBranches {
            source: pair.clone(),
            open_domain: open,
            closed_domain: compact,
            tightened: true,
            axis,
            cut,
            open_above,
            open_arc: arc,
            closed: closed_branches,
        };
        partition.reverify()?;
        Ok((partition, self.swapped))
    }

    pub fn source(&self) -> &FiberSources {
        &self.source
    }
}
