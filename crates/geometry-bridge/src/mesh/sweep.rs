//! Extrusion and revolution of a stored profile: in one call, or as a job in steps.
use super::*;
use polygon_core::pause::complete;

/// Triangles below which a job would cost more than it saves: the solid is made at once.
const SHORT: usize = 1 << 14;

#[derive(Clone, Copy)]
enum Sweep {
    Extrude {
        height: f64,
        slices: usize,
        twist: f64,
        scale: [f64; 2],
        center: bool,
    },
    Revolve {
        angle: f64,
        segments: usize,
    },
}

impl Sweep {
    fn read(v: &Value) -> Result<Self> {
        Ok(if v["action"] == "revolve" {
            Self::Revolve {
                angle: field(v, "angle")?,
                segments: field(v, "segments")?,
            }
        } else {
            Self::Extrude {
                height: field(v, "height")?,
                slices: field(v, "slices")?,
                twist: field(v, "twist")?,
                scale: field(v, "scale")?,
                center: field(v, "center")?,
            }
        })
    }
    /// About how many triangles the sides of the solid take.
    fn triangles(self, rings: &Rings) -> usize {
        let rows = match self {
            Self::Extrude { slices, .. } => slices.max(1),
            Self::Revolve { segments, .. } => segments,
        };
        rings
            .iter()
            .map(Vec::len)
            .sum::<usize>()
            .saturating_mul(rows.saturating_mul(2))
    }
    async fn of(self, rings: &Rings) -> Result<Mesh> {
        match self {
            Self::Extrude {
                height,
                slices,
                twist,
                scale,
                center,
            } => {
                modeling::extrude_rings_in_steps(rings, height, slices, twist, scale, center).await
            }
            Self::Revolve { angle, segments } => match &rings[..] {
                [] => Ok(solid::empty()),
                [ring] => Ok(modeling::revolve_in_steps(ring, angle, segments, true)
                    .await?
                    .mesh),
                _ => modeling::revolve_rings_in_steps(rings, angle, segments).await,
            },
        }
    }
}

/// Returns the id of the solid or, for a host that asked for a `job` of a dense one, `{job}`.
pub(super) fn sweep(v: &Value, shape: Rc<Shape>) -> Result<Value> {
    let sweep = Sweep::read(v)?;
    let rings = profile(&shape)?;
    if v["job"].as_bool() != Some(true) || sweep.triangles(rings) <= SHORT {
        return put_solid(complete(sweep.of(rings))?);
    }
    let job =
        crate::kernel_jobs::start_shape(
            async move { put_solid(sweep.of(profile(&shape)?).await?) },
        )?;
    Ok(json!({ "job": job }))
}
