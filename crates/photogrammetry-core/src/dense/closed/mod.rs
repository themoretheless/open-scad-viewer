//! A closed body from the open surface that the photos show.
//!
//! The observed surface fixes the answer where there is one, and the cameras fix
//! it in front of every surface they see: that space is empty. What is left is
//! closed with the smallest skin that agrees with both. This was preferred to a
//! Poisson solve because overlapping patches and missing pieces shift a Poisson
//! level, while the smallest skin depends only on which side is which, closes a
//! flat rim with a flat cap, and takes the seen empty space as a plain data term.
//!
//! Stages: loose specks and the support are left out (`object`), samples of the surface are spread over a regular grid and give a signed
//! distance next to them (`observe`), cameras vote for empty nodes (`visibility`),
//! a convex total variation problem labels the rest (`partition`), a thin plate
//! makes the filled part smooth (`smooth`), and cubes are cut into a closed mesh
//! (`extract`, `bodies`).
mod base;
mod bodies;
mod crossing;
mod cubes;
mod extract;
mod grid;
mod object;
mod observe;
mod partition;
mod reduce;
#[cfg(test)]
mod reduce_tests;
mod smooth;
#[cfg(test)]
mod tests;
mod visibility;

use super::{Surface, ViewDepth, cancelled};
use crate::{Reconstruction, Result, math::*};
pub use base::BasePlane;
use grid::Grid;
pub use reduce::{REDUCED_TRIANGLES, check_closed, reduce_closed};

/// Grid cells along the longest side that a caller may ask for.
pub const MAX_CELLS: usize = 160;
const MIN_CELLS: usize = 24;
const MAX_CAMERAS: usize = 1_000;
/// Volumes of larger scenes do not fit into the numbers they are reported in.
const MAX_COORDINATE: f64 = 1e100;
/// Largest share of the main piece that is still taken for a loose speck.
const MAX_STRAY: f64 = 0.005;

/// What to do with the side that no camera could see because the object stood on
/// something.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum BaseSupport {
    /// No base. An open underside gets the smallest skin over its rim.
    #[default]
    None,
    /// A known plane; the object is on the side its normal points to. Surface lying
    /// in the plane or below it belongs to the support and is dropped.
    Plane(BasePlane),
    /// Use the largest seen plane that has everything else above it, such as a
    /// table, or else the plane of the longest open boundary.
    Estimate,
}

/// Lengths inside are relative to the grid, so the same options work for any scene
/// unit.
#[derive(Clone, Debug)]
pub struct ClosedOptions {
    /// Cells along the longest side of the grid, margins included: 24 to 160.
    pub cells: usize,
    pub base: BaseSupport,
    /// Keep only surface inside this box, for scenes with other things around.
    pub bounds: Option<[V3; 2]>,
    /// Cameras that must see through a point before it counts as empty, 1 to 4. Two is
    /// the support every dense point has anyway. Zero ignores what the cameras saw.
    ///
    /// Without measured depths (see `close_surface_with_views`) a camera seems to look
    /// through every part that failed to match, at the scene behind. A bare patch on
    /// the front of an object whose back was never photographed is enough to hollow it
    /// out. `ClosedReport::carved_share` is then large, and zero keeps the body solid.
    pub min_empty_views: usize,
    /// Bodies smaller than this share of the largest body's volume are dropped. Loose
    /// specks away from the object that cover less than this share (at most 0.005) of
    /// the area of the largest piece are left out before the grid is laid. Zero keeps
    /// all, and then a single far speck makes the grid coarse.
    pub min_body_share: f64,
    /// Largest number of separate bodies to keep, largest first.
    pub max_bodies: usize,
}
impl Default for ClosedOptions {
    fn default() -> Self {
        Self {
            cells: 128,
            base: BaseSupport::None,
            bounds: None,
            min_empty_views: 2,
            min_body_share: 0.005,
            max_bodies: 16,
        }
    }
}
impl ClosedOptions {
    fn validate(&self) -> Result<()> {
        if !(MIN_CELLS..=MAX_CELLS).contains(&self.cells) {
            return Err(crate::error(format!(
                "Closing grid must have {MIN_CELLS} to {MAX_CELLS} cells along its longest side"
            )));
        }
        let bounds_ok = self.bounds.is_none_or(|[low, high]| {
            (0..3).all(|k| low[k].is_finite() && high[k].is_finite() && low[k] < high[k])
        });
        if !bounds_ok
            || self.min_empty_views > visibility::VOTE_CAP as usize
            || !(0. ..=1.).contains(&self.min_body_share)
            || !(1..=1024).contains(&self.max_bodies)
        {
            return Err(crate::error("Invalid closing options"));
        }
        Ok(())
    }
}

/// Where a part of the closed surface comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Observed,
    Filled,
}

/// Lengths, areas and volumes are in scene units.
#[derive(Clone, Debug, Default)]
pub struct ClosedReport {
    /// Distance between neighbouring grid nodes.
    pub spacing: f64,
    pub grid: [usize; 3],
    pub area: f64,
    /// Share of `area` in triangles that are not fully supported by the input.
    pub filled_share: f64,
    /// Positive for an outward oriented body.
    pub signed_volume: f64,
    /// Volume of every kept body, largest first.
    pub body_volumes: Vec<f64>,
    pub bodies_dropped: usize,
    /// Total volume of the dropped bodies.
    pub dropped_volume: f64,
    /// Volume of closed hollows that were made solid: no camera can see one.
    pub hollows_filled: f64,
    /// Plane used as the underside, if any.
    pub base: Option<BasePlane>,
    /// Flat surface up to this height over the base was taken for the support.
    pub support_layer: f64,
    /// Input triangles left out as part of the support, outside the bounds, or loose.
    pub triangles_ignored: usize,
    /// Those of them that were loose specks away from the object.
    pub strays_ignored: usize,
    pub cameras_used: usize,
    /// Cameras whose centre ended up inside the body, which cannot be right.
    pub cameras_inside: usize,
    /// Share of the volume, judged on a coarse grid, that is missing only because
    /// cameras saw through it. It is right for an opening whose walls failed to match,
    /// and wrong for an object whose own front failed to match. Without measured depths
    /// the two look the same: compare with `min_empty_views` zero when this is large.
    pub carved_share: f64,
    /// Share of the nodes seen to be empty that ended up inside the closed body.
    pub empty_inside_share: f64,
    /// Distance from the vertices of the used input to the closed surface, to first
    /// order: mean, and the value that 95 percent stay under.
    pub input_distance_mean: f64,
    pub input_distance_p95: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ClosedSurface {
    /// Closed, two-manifold and oriented outward. Bodies follow one another, the
    /// largest first, and share no vertices.
    pub surface: Surface,
    /// One entry per vertex.
    pub vertex_origin: Vec<Origin>,
    pub report: ClosedReport,
}
impl ClosedSurface {
    /// A triangle counts as observed only when all its corners are.
    pub fn triangle_origin(&self, triangle: usize) -> Option<Origin> {
        let corners = self.surface.triangles.get(triangle)?;
        let observed = corners
            .iter()
            .all(|&i| self.vertex_origin.get(i as usize) == Some(&Origin::Observed));
        Some(if observed {
            Origin::Observed
        } else {
            Origin::Filled
        })
    }
}

/// Close `surface` into solid bodies. Its triangles must face the cameras, as those
/// of `densify_with_options` do. The cameras come from `sparse`; an empty camera list
/// is allowed and only means that no space is known to be empty.
/// Which camera saw which part is guessed here; `close_surface_with_views` knows it.
pub fn close_surface(
    surface: &Surface,
    sparse: &Reconstruction,
    options: &ClosedOptions,
    progress: impl FnMut(&str, usize, usize) -> bool,
) -> Result<ClosedSurface> {
    close_surface_with_views(surface, sparse, &[], options, progress)
}

/// Like `close_surface`, with the depths every view measured itself, as
/// `densify_with_options` returns them. A camera then proves only the space in front of
/// what it measured, so parts that failed to match are not taken for openings. An empty
/// list means that the depths are unknown.
pub fn close_surface_with_views(
    surface: &Surface,
    sparse: &Reconstruction,
    views: &[ViewDepth],
    options: &ClosedOptions,
    mut progress: impl FnMut(&str, usize, usize) -> bool,
) -> Result<ClosedSurface> {
    options.validate()?;
    validate_input(surface, sparse)?;
    validate_views(views, sparse)?;
    cancelled(&mut progress, "close", 0, 1)?;
    let inside = within_bounds(surface, options.bounds)?;
    let stray_share = options.min_body_share.min(MAX_STRAY);
    let base = match options.base {
        BaseSupport::None => None,
        BaseSupport::Plane(plane) => Some(plane.normalized()?),
        BaseSupport::Estimate => {
            let mut scene = inside.clone();
            object::drop_strays(surface, &mut scene, stray_share, &mut progress)?;
            Some(base::estimate(surface, &scene, sparse, &mut progress)?)
        }
    };
    // The specks are sought again without the support, next to which a small object
    // would look like one.
    let object::Selection {
        kept,
        grid,
        layer,
        strays,
    } = object::select(
        surface,
        &inside,
        base.as_ref(),
        options.cells,
        stray_share,
        &mut progress,
    )?;
    drop(inside);
    // Cameras look at the whole input: a table in view also proves the air over it.
    let (votes, cameras_used) = if options.min_empty_views == 0 {
        (vec![0; grid.nodes()], 0)
    } else {
        visibility::empty_votes(surface, sparse, views, &grid, base.as_ref(), &mut progress)?
    };
    let observed = observe::observe(surface, &kept, &grid, &mut progress)?;
    let below = base.as_ref().map(|plane| grid.below(plane));
    let parts = partition::partition(
        &grid,
        &observed,
        &votes,
        options.min_empty_views,
        below.as_deref(),
        &mut progress,
    )?;
    let mut field = smooth::smooth(&grid, &observed, parts.labels, base.as_ref(), &mut progress)?;
    let hollow_nodes = bodies::fill_hollows(&grid, &mut field);
    let cameras_inside = cameras_inside(sparse, &grid, &field)?;
    let shell = extract::extract(&grid, &field, &observed, &mut progress)?;
    let mut closed = bodies::assemble(shell, &grid, options, &mut progress)?;
    let report = &mut closed.report;
    report.spacing = grid.step;
    report.grid = grid.size;
    report.hollows_filled = hollow_nodes as f64 * grid.step.powi(3);
    report.base = base;
    report.triangles_ignored = surface.triangles.len() - kept.len();
    report.support_layer = layer;
    report.strays_ignored = strays;
    report.cameras_used = cameras_used;
    report.cameras_inside = cameras_inside;
    report.carved_share = parts.carved_share;
    report.empty_inside_share = empty_inside(&votes, &field, options.min_empty_views);
    (report.input_distance_mean, report.input_distance_p95) =
        input_distance(surface, &kept, &grid, &field);
    cancelled(&mut progress, "close", 1, 1)?;
    Ok(closed)
}

fn validate_input(surface: &Surface, sparse: &Reconstruction) -> Result<()> {
    let n = surface.positions.len();
    if surface.colors.len() != n
        || surface
            .positions
            .iter()
            .flatten()
            .any(|v| v.is_nan() || v.abs() > MAX_COORDINATE)
        || surface.triangles.iter().flatten().any(|&i| i as usize >= n)
    {
        return Err(crate::error("Invalid surface for closing"));
    }
    if n > super::limits::MAX_SURFACE_VERTICES
        || surface.triangles.len() > super::limits::MAX_SURFACE_TRIANGLES
    {
        return Err(crate::error("Closing input surface budget exceeded"));
    }
    if surface.triangles.is_empty() {
        return Err(crate::error("Closing needs a surface with triangles"));
    }
    if sparse.cameras.len() > MAX_CAMERAS {
        return Err(crate::error(format!(
            "Closing accepts at most {MAX_CAMERAS} cameras"
        )));
    }
    for camera in sparse.cameras.iter().flatten() {
        if !(camera.focal.is_finite() && camera.focal > 0.)
            || !(camera.cx.is_finite() && camera.cy.is_finite())
            || camera
                .rotation
                .iter()
                .flatten()
                .chain(&camera.translation)
                .any(|v| !v.is_finite())
        {
            return Err(crate::error("Invalid camera for closing"));
        }
    }
    Ok(())
}

fn validate_views(views: &[ViewDepth], sparse: &Reconstruction) -> Result<()> {
    let ok = views.len() <= sparse.cameras.len()
        && views.iter().all(|v| {
            v.image < sparse.cameras.len()
                && v.step.is_finite()
                && v.step > 0.
                && v.width.checked_mul(v.height) == Some(v.depth.len())
                && v.depth.iter().all(|d| d.is_finite() && *d >= 0.)
        });
    if ok {
        Ok(())
    } else {
        Err(crate::error("Invalid view depths for closing"))
    }
}

fn within_bounds(surface: &Surface, bounds: Option<[V3; 2]>) -> Result<Vec<u32>> {
    let inside =
        |p: V3| bounds.is_none_or(|[low, high]| (0..3).all(|k| p[k] >= low[k] && p[k] <= high[k]));
    let list: Vec<u32> = surface
        .triangles
        .iter()
        .enumerate()
        .filter(|(_, t)| t.iter().all(|&v| inside(surface.positions[v as usize])))
        .map(|(i, _)| i as u32)
        .collect();
    if list.is_empty() {
        return Err(crate::error("No surface is left inside the bounds"));
    }
    Ok(list)
}

/// A camera stands in open space. One wrong camera may be a wrong pose, but if most of
/// them end up in the body, the scene was photographed from inside, like a room, and
/// the surface is no skin of a solid.
fn cameras_inside(sparse: &Reconstruction, grid: &Grid, field: &[f32]) -> Result<usize> {
    let cameras = sparse.cameras.iter().flatten();
    let (mut all, mut inside) = (0usize, 0usize);
    for camera in cameras {
        all += 1;
        let value = grid.interpolate(field, grid.local(camera.center()));
        inside += usize::from(value.is_some_and(|v| v < 0.));
    }
    if inside * 2 > all {
        return Err(crate::error(
            "Most cameras stand inside the closed body; a scene photographed from inside, \
             such as a room, cannot be closed into a solid",
        ));
    }
    Ok(inside)
}

fn empty_inside(votes: &[u8], field: &[f32], minimum: usize) -> f64 {
    let minimum = minimum.max(1) as u8;
    let (mut seen, mut inside) = (0usize, 0usize);
    for (&v, &f) in votes.iter().zip(field) {
        if v >= minimum {
            seen += 1;
            inside += usize::from(f < 0.);
        }
    }
    inside as f64 / seen.max(1) as f64
}

fn input_distance(surface: &Surface, kept: &[u32], grid: &Grid, field: &[f32]) -> (f64, f64) {
    let mut used = vec![false; surface.positions.len()];
    for &t in kept {
        for v in surface.triangles[t as usize] {
            used[v as usize] = true;
        }
    }
    let mut distances: Vec<f64> = surface
        .positions
        .iter()
        .zip(&used)
        .filter(|(_, used)| **used)
        .filter_map(|(&p, _)| grid.interpolate(field, grid.local(p)))
        .map(|d| d.abs() * grid.step)
        .collect();
    if distances.is_empty() {
        return (0., 0.);
    }
    let mean = distances.iter().sum::<f64>() / distances.len() as f64;
    let rank = (distances.len() - 1) * 95 / 100;
    let (_, p95, _) = distances.select_nth_unstable_by(rank, f64::total_cmp);
    (mean, *p95)
}
