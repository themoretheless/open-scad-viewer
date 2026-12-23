//! Variable widths must survive scheduling, reordering and the job writer.
use gcode_core::{JobProfile, extrusion_length_mm};
use slicer_core::{
    LayerSection, OptimizeSettings, ThinWallConfig, ToolpathSettings, emit_job_gcode,
    emit_job_gcode_with_widths, schedule_layers, schedule_layers_with_thin_walls,
};

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

fn sections(contours: Vec<Vec<[f64; 2]>>) -> impl FnMut(f64) -> slicer_core::Result<LayerSection> {
    move |z_mm| {
        Ok(LayerSection {
            z_mm,
            contours: contours.clone(),
        })
    }
}

/// `(start, end, filament)` of every extruding move, retraction pairs left out.
fn beads(gcode: &str) -> Vec<([f64; 2], [f64; 2], f64)> {
    let (mut at, mut e) = ([0.0; 2], 0.0);
    let mut out = Vec::new();
    for line in gcode.lines().filter(|l| l.starts_with("G0") || l.starts_with("G1")) {
        let word = |key: char| {
            line.split_whitespace()
                .find_map(|w| w.strip_prefix(key))
                .map(|v| v.parse::<f64>().unwrap())
        };
        let next = [word('X').unwrap_or(at[0]), word('Y').unwrap_or(at[1])];
        let filament = word('E').map_or(0.0, |v| v - std::mem::replace(&mut e, v));
        if next != at && filament > 0.0 {
            out.push((at, next, filament));
        }
        at = next;
    }
    out
}

#[test]
fn reordered_ribs_keep_the_filament_of_their_own_width() {
    // Ribs of three widths, listed so that ordering moves and turns them.
    let ribs = [(0.0, 0.35), (30.0, 0.6), (4.0, 0.5), (26.0, 0.7)];
    let contours: Vec<_> = ribs
        .iter()
        .map(|&(y, w)| rect(0.0, y, 20.0, y + w))
        .chain([rect(40.0, 0.0, 60.0, 20.0)])
        .collect();
    let settings = ToolpathSettings::default();
    let plan = schedule_layers_with_thin_walls(
        sections(contours),
        0.2,
        0.5,
        &settings,
        Some(&ThinWallConfig::for_nozzle(0.4)),
        None,
    )
    .unwrap();
    let job = JobProfile::default();
    let gcode = emit_job_gcode_with_widths(plan, &job, &OptimizeSettings::default()).unwrap();
    slicer_core::parse_gcode_job(&gcode).unwrap();
    let moves = beads(&gcode);
    let mut directions = Vec::new();
    for (y, width) in ribs {
        let found: Vec<_> = moves
            .iter()
            .filter(|(a, b, _)| a[0].max(b[0]) <= 20.0 && (a[1] - (y + 0.5 * width)).abs() < 1e-4)
            .collect();
        assert_eq!(found.len(), 2, "one move per layer for the rib at {y}");
        for (a, b, filament) in found {
            let length = (b[0] - a[0]).abs();
            let expected = extrusion_length_mm(
                width,
                settings.layer_height_mm,
                length,
                settings.filament_diameter_mm,
            );
            assert!(length > 19.0, "{length}");
            assert!((filament - expected).abs() < 1e-3 * expected, "{filament} / {expected}");
            directions.push(b[0] > a[0]);
        }
    }
    assert!(directions.contains(&true) && directions.contains(&false), "some ribs were turned");
}

#[test]
fn a_tapered_rib_changes_width_along_its_length_after_being_turned() {
    let taper = vec![[0.0, 0.0], [20.0, 0.15], [20.0, 0.45], [0.0, 0.6]];
    // The block ends nearest the thin end, so the rib is printed from there.
    let contours = vec![rect(22.0, -10.0, 40.0, 10.0), taper];
    let plan = schedule_layers_with_thin_walls(
        sections(contours),
        0.2,
        0.3,
        &ToolpathSettings::default(),
        Some(&ThinWallConfig::for_nozzle(0.4)),
        None,
    )
    .unwrap();
    let gcode =
        emit_job_gcode_with_widths(plan, &JobProfile::default(), &OptimizeSettings::default())
            .unwrap();
    let rib: Vec<_> = beads(&gcode)
        .into_iter()
        .filter(|(a, b, _)| a[0].max(b[0]) <= 20.0)
        .collect();
    assert!(rib.len() > 10);
    for (a, b, filament) in rib {
        let x = 0.5 * (a[0] + b[0]);
        let width = 0.6 - 0.3 * x / 20.0;
        let per_mm = filament / (b[0] - a[0]).hypot(b[1] - a[1]);
        let expected = extrusion_length_mm(width, 0.2, 1.0, 1.75);
        assert!((per_mm - expected).abs() < 0.02 * expected, "at {x}: {per_mm} / {expected}");
    }
}

#[test]
fn a_part_without_thin_walls_prints_byte_for_byte_as_before() {
    let contours = vec![rect(0.0, 0.0, 20.0, 20.0), rect(30.0, 0.0, 45.0, 9.0)];
    let settings = ToolpathSettings::default();
    let job = JobProfile::default();
    let optimize = OptimizeSettings::default();
    let plain = schedule_layers(sections(contours.clone()), 0.2, 1.0, &settings).unwrap();
    let plan = schedule_layers_with_thin_walls(
        sections(contours),
        0.2,
        1.0,
        &settings,
        Some(&ThinWallConfig::for_nozzle(0.4)),
        None,
    )
    .unwrap();
    let before = emit_job_gcode(&plain, &job, &optimize).unwrap();
    let after = emit_job_gcode_with_widths(plan, &job, &optimize).unwrap();
    assert!(before == after, "the job changed");
}
