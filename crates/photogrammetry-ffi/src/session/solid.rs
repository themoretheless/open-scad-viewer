//! The closed body, its copy for the document, and the photos baked onto a surface.
use super::*;
use photogrammetry_core::dense::closed::{
    BaseSupport, ClosedOptions, ClosedReport, close_surface_with_views, reduce_closed,
};
use photogrammetry_core::texture::{AtlasOptions, AtlasReport, bake_atlas, write_textured_glb};

pub fn solid_host(cells: usize, base: u32) -> Result<Vec<u8>> {
    PHOTO.with(|session| session.borrow_mut().solid(cells, base))
}

pub fn solid_compact_host(max_triangles: usize) -> Result<Vec<u8>> {
    PHOTO.with(|session| session.borrow().solid_compact(max_triangles))
}

pub fn atlas_host(max_side: usize) -> Result<Value> {
    PHOTO.with(|session| session.borrow().atlas(max_side))
}

fn closed_report_value(report: &ClosedReport) -> Value {
    json!({
        "spacing": report.spacing,
        "grid": report.grid,
        "area": report.area,
        "filledShare": report.filled_share,
        "volume": report.signed_volume,
        "bodyVolumes": report.body_volumes,
        "bodiesDropped": report.bodies_dropped,
        "droppedVolume": report.dropped_volume,
        "hollowsFilled": report.hollows_filled,
        "base": report.base.map(|plane| json!({
            "normal": plane.normal,
            "offset": plane.offset,
        })),
        "supportLayer": report.support_layer,
        "trianglesIgnored": report.triangles_ignored,
        "straysIgnored": report.strays_ignored,
        "camerasUsed": report.cameras_used,
        "camerasInside": report.cameras_inside,
        "carvedShare": report.carved_share,
        "emptyInsideShare": report.empty_inside_share,
        "inputDistanceMean": report.input_distance_mean,
        "inputDistanceP95": report.input_distance_p95,
    })
}

fn atlas_report_value(report: &AtlasReport) -> Value {
    json!({
        "scale": report.scale,
        "lowestScale": report.lowest_scale,
        "charts": report.charts,
        "occupancy": report.occupancy,
        "unseenAreaShare": report.unseen_area_share,
        "flatAreaShare": report.flat_area_share,
        "borrowedTexelShare": report.borrowed_texel_share,
        "gains": report.gains,
        "seamStepBefore": report.seam_step_before,
        "seamStepAfter": report.seam_step_after,
    })
}

impl Session {
    /// Close the dense surface. On an error the dense surface stays and there is no body.
    fn solid(&mut self, cells: usize, base: u32) -> Result<Vec<u8>> {
        self.solid = None;
        let options = ClosedOptions {
            cells,
            base: match base {
                0 => BaseSupport::None,
                1 => BaseSupport::Estimate,
                _ => return Err(input("Unknown support of the base")),
            },
            ..Default::default()
        };
        let (dense, sparse) = self
            .dense
            .as_ref()
            .zip(self.sparse.as_ref())
            .ok_or_else(|| input("Build a surface first"))?;
        let closed =
            close_surface_with_views(dense, sparse, &self.views, &options, |_, _, _| true)?;
        let bytes = response::solid(&closed, &closed_report_value(&closed.report))?;
        // Later steps use only a body that the host has received.
        self.solid = Some(closed.surface);
        Ok(bytes)
    }

    fn solid_compact(&self, max_triangles: usize) -> Result<Vec<u8>> {
        let solid = self
            .solid
            .as_ref()
            .ok_or_else(|| input("Close the surface first"))?;
        response::surface(&reduce_closed(solid, max_triangles, |_, _, _| true)?, None)
    }

    /// The stored pixels are always pinhole images of the stored cameras, so no lens is
    /// given: a measured photo is rectified when it is added, and self-calibration puts
    /// rectified photos into the session together with their cameras.
    pub(super) fn bake(
        &self,
        surface: &Surface,
        max_side: usize,
    ) -> Result<photogrammetry_core::texture::TextureAtlas> {
        let sparse = self
            .sparse
            .as_ref()
            .ok_or_else(|| input("Reconstruct cameras first"))?;
        let options = AtlasOptions {
            max_side,
            ..Default::default()
        };
        bake_atlas(surface, &self.images, sparse, &options, |_, _, _| true)
    }

    /// The value carries ptr/len of the GLB file in a buffer the caller must free.
    fn atlas(&self, max_side: usize) -> Result<Value> {
        let (surface, source) = match (&self.solid, &self.dense) {
            (Some(solid), _) => (solid, "solid"),
            (None, Some(dense)) => (dense, "dense"),
            _ => return Err(input("Build a surface first")),
        };
        let atlas = self.bake(surface, max_side)?;
        let glb = write_textured_glb(surface, &atlas)?.into_boxed_slice();
        let len = glb.len();
        let ptr = Box::into_raw(glb) as *mut u8 as usize;
        Ok(json!({
            "ptr": ptr as f64,
            "len": len as f64,
            "source": source,
            "width": atlas.width,
            "height": atlas.height,
            "report": atlas_report_value(&atlas.report),
        }))
    }
}
