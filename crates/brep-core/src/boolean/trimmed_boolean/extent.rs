//! Whether a solid reaches over a plane, before anything is cut.
use super::*;

/// The most cells looked at for one solid.
const CELLS: usize = 20_000;

/// Whether a solid has points more than `near` below and above the plane of a unit
/// normal. A side that is not decided counts as reached.
pub fn sides_of_plane(model: &Model, normal: V3, offset: f64, near: f64) -> Result<[bool; 2]> {
    let mut reached = [false; 2];
    let mut cells = 0;
    for face in 0..model.faces.len() {
        if reached == [true; 2] {
            break;
        }
        let site = Site::new(model, face)?;
        let mut open = site.patches.clone();
        while let Some(patch) = open.pop() {
            let over = |p: V3| {
                let h = dot(normal, p) - offset;
                [h < -near, h > near]
            };
            let hull = patch.across(normal).map(|h| h - offset);
            let hull = [hull[0] < -near, hull[1] > near];
            let news = |some: [bool; 2]| (0..2).any(|k| some[k] && !reached[k]);
            if !news(hull) {
                continue;
            }
            cells += 1;
            if cells > CELLS {
                return Ok([true; 2]);
            }
            let middle = patch.middle();
            let here = over(site.carrier.point(middle)?);
            if news(here) && site.holds(middle)? == Some(true) {
                reached = [reached[0] | here[0], reached[1] | here[1]];
                continue;
            }
            if site.lacks(patch.range)? || patch.size() < near {
                continue;
            }
            open.extend(patch.split());
        }
    }
    Ok(reached)
}
