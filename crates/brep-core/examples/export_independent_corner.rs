//! Write the exact control panels of the independent six-arm reference corner.
use brep_core::region_replacement::{six_edge_profile_panels, six_edge_radius_panels};
use std::io::Write;
use value_codec::json;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("expected output path")?;
    if std::env::args().skip(2).eq(["--stock"]) {
        let model = brep_core::region_replacement::six_edge_corner_stock()?;
        std::fs::File::create_new(path)?.write_all(value_codec::to_string(&model)?.as_bytes())?;
        return Ok(());
    }
    let handles = [[0., 0.125], [0.25, 0.375], [0.5, 0.625]];
    let requested = std::env::args()
        .skip(2)
        .map(|v| v.parse::<f64>())
        .collect::<Result<Vec<_>, _>>()?;
    let (geometry, handles, radii, intervals) = match requested.as_slice() {
        [] => (six_edge_profile_panels(handles)?, handles, None, None),
        &[a, b, c, d, e, f] => {
            let radii = [[a, b], [c, d], [e, f]];
            let built = six_edge_radius_panels(radii)?;
            (
                built.panels,
                built.handles,
                Some(radii),
                Some(built.midline_radius_intervals_mm),
            )
        }
        _ => return Err("expected six arm midline radii in mm".into()),
    };
    let mut panels = Vec::new();
    for panel in geometry {
        let heights: Vec<Vec<String>> = panel
            .heights_mm
            .iter()
            .map(|row| row.iter().map(ToString::to_string).collect())
            .collect();
        panels
            .push(json!({"polygon":panel.polygon,"bounds":panel.chart_bounds,"heightsMm":heights}));
    }
    let data = json!({"schema":"six-arm-exact-panels/1","xyScaleMm":"17325/32768","handles":handles,"requestedMidlineRadiiMm":radii,"midlineRadiusIntervalsMm":intervals,"panels":panels});
    let bytes = value_codec::to_string(&data)?;
    std::fs::File::create_new(path)?.write_all(bytes.as_bytes())?;
    Ok(())
}
