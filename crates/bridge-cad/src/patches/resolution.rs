//! Choose one circumferential grid for annular skins, rims and end caps.
//! This is a display heuristic. Neither the grid nor a welded result proves
//! the incidence or approximation error of an underlying solid.
use super::*;
use polygon_core::solid::tessellation::{ParametricSurface, untrimmed_cells};

pub(super) enum Resolution {
    Uniform(usize),
    Pair([usize; 2]),
    Auto,
}
const MAX_CELLS: usize = 10_000;

impl Resolution {
    pub(super) fn decode(v: &Value) -> Result<Self> {
        Ok(if v["segments"].as_str() == Some("auto") {
            Self::Auto
        } else if v["segments"].as_array().is_some() {
            Self::Pair(field(v, "segments")?)
        } else {
            Self::Uniform(field(v, "segments")?)
        })
    }
    pub(super) fn plan(&self, patches: &[Surface]) -> Result<Vec<[usize; 2]>> {
        let sizes = match *self {
            Self::Auto => return automatic(patches),
            Self::Uniform(n) if (1..=16).contains(&n) => [n, n],
            Self::Pair(uv) if uv.iter().all(|n| (1..=128).contains(n)) => uv,
            _ => {
                return Err(input(
                    "Expected patch resolution 1..16, a pair in 1..128, or auto",
                ));
            }
        };
        if patches.len() * sizes[0] * sizes[1] > MAX_CELLS {
            return Err(input("NURBS patch tessellation budget exceeded"));
        }
        Ok(vec![sizes; patches.len()])
    }
}

struct Grid {
    domain: [f64; 4],
    breaks: [Vec<f64>; 2],
    ring: Option<usize>,
    sections: usize,
    linear: bool,
}

impl Grid {
    fn new(s: &Surface) -> Result<Self> {
        let adapter = NurbsSurfaceAdapter::new(s)?;
        let seams = adapter.boundary().seams;
        let ring = match (seams.u, seams.v) {
            (true, false) => Some(0),
            (false, true) => Some(1),
            _ => None,
        };
        let (p, k) = if ring == Some(0) {
            (s.degree_v, &s.knots_v)
        } else {
            (s.degree_u, &s.knots_u)
        };
        let sections = k[p..k.len() - p].windows(2).filter(|w| w[0] < w[1]).count();
        Ok(Self {
            domain: adapter.domain(),
            breaks: adapter.split_parameters(),
            ring,
            sections,
            linear: p == 1,
        })
    }
}

fn fits(grids: &[Grid], sizes: &[[usize; 2]]) -> Result<bool> {
    let mut available = MAX_CELLS;
    for (g, &uv) in grids.iter().zip(sizes) {
        let n = untrimmed_cells(g.domain, &g.breaks, uv)?;
        if n > available {
            return Ok(false);
        }
        available -= n;
    }
    Ok(true)
}

fn automatic(patches: &[Surface]) -> Result<Vec<[usize; 2]>> {
    let grids = patches.iter().map(Grid::new).collect::<Result<Vec<_>>>()?;
    if grids.iter().all(|g| g.ring.is_some()) {
        // A rim with a linear cross-section only needs its endpoints.
        // Nonlinear profiles share the budget per active span, even when
        // several consecutive spans are stored in a single long patch.
        let count: usize = grids.iter().filter(|g| !g.linear).map(|g| g.sections).sum();
        let straight: usize = grids.iter().filter(|g| g.linear).map(|g| g.sections).sum();
        for around in (4usize..=128).rev().step_by(4) {
            let target = around.div_ceil(8).min((192 / count.max(1)).max(1));
            // Use spare cells on curved end caps, without sacrificing the
            // minimum cross-section resolution to a denser circumference.
            let available = (MAX_CELLS / around).saturating_sub(straight) / count.max(1);
            let per_span = target.max(available.min(3 * around / 8));
            let sizes: Vec<_> = grids
                .iter()
                .map(|g| {
                    let along = if g.linear {
                        1
                    } else {
                        (per_span * g.sections).min(128)
                    };
                    if g.ring == Some(0) {
                        [around, along]
                    } else {
                        [along, around]
                    }
                })
                .collect();
            if fits(&grids, &sizes)? {
                return Ok(sizes);
            }
        }
    }
    // Unrelated charts may meet along transposed edges. Keep a common
    // subdivision count in both directions and account for all C0 lines.
    for n in (1..=48).rev() {
        if grids.len() * n * n > MAX_CELLS {
            continue;
        }
        let sizes = vec![[n, n]; grids.len()];
        if fits(&grids, &sizes)? {
            return Ok(sizes);
        }
    }
    Err(input(
        "Knot-aware patch tessellation exceeds 20000 triangles",
    ))
}
