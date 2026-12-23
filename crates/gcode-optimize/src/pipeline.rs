use gcode_core::{JobProfile, MachineProfile, MeshBody, PlannedLayer, PlannedPath};

use crate::comb::comb_layer;
use crate::order::WideBead;
use crate::retract::virtual_retracts;
use crate::seam::rotate_seam;
use crate::simplify::simplify_path;
use crate::travel::{count_paths, path_end, travel_layers_mm};
use crate::{Budget, MAX_LAYERS, OptimizeInput, OptimizeReport, OptimizeSettings, Result, invalid};

pub fn from_planned(layers: &[PlannedLayer]) -> OptimizeInput {
    OptimizeInput {
        layers: layers.to_vec(),
        avoid: Vec::new(),
    }
}

/// Drop slicer roles: keep Z, vertices, and closed flags.
pub fn from_toolpaths(
    layers: impl IntoIterator<Item = (f64, Vec<(Vec<[f64; 2]>, bool)>)>,
) -> OptimizeInput {
    OptimizeInput {
        layers: layers
            .into_iter()
            .map(|(z_mm, paths)| PlannedLayer {
                z_mm,
                paths: paths
                    .into_iter()
                    .map(|(points, closed)| PlannedPath { points, closed })
                    .collect(),
            })
            .collect(),
        avoid: Vec::new(),
    }
}

pub fn optimize(
    input: OptimizeInput,
    settings: &OptimizeSettings,
) -> Result<(Vec<PlannedLayer>, OptimizeReport)> {
    settings.validate()?;
    if input.layers.len() > MAX_LAYERS {
        return Err(invalid(
            "OPT_LAYER_LIMIT",
            "Optimization exceeded 2048 layers",
        ));
    }
    let mut report = OptimizeReport {
        travel_before_mm: travel_layers_mm(&input.layers),
        paths_before: count_paths(&input.layers),
        ..OptimizeReport::default()
    };
    let mut budget = Budget::new();
    let mut layers = input.layers;
    for (index, layer) in layers.iter_mut().enumerate() {
        for path in &mut layer.paths {
            let before = path.points.len();
            let next = simplify_path(path, settings.simplify_tolerance_mm, &mut budget)?;
            report.simplified_vertices += before.saturating_sub(next.points.len());
            *path = next;
        }

        let mut previous = None;
        for path in &mut layer.paths {
            if rotate_seam(path, settings.seam, previous) {
                report.seam_rotations += 1;
            }
            previous = path_end(path);
        }

        let (flips, swaps) =
            crate::order::order_layer(&mut layer.paths, settings.max_2opt_swaps, &mut budget)?;
        report.order_flips += flips;
        report.two_opt_swaps += swaps;

        let contours = input.avoid.get(index).map(Vec::as_slice).unwrap_or(&[]);
        if !contours.is_empty() {
            let paths = std::mem::take(&mut layer.paths);
            let comb = comb_layer(paths, contours, &mut budget)?;
            report.comb_waypoints += comb.waypoints;
            report.uncombed_travels += comb.uncombed;
            layer.paths = comb.paths;
        } else {
            report.uncombed_travels += layer.paths.len().saturating_sub(1);
        }

        report.virtual_retracts += virtual_retracts(&layer.paths, settings.retract_min_travel_mm);
    }
    report.travel_after_mm = travel_layers_mm(&layers);
    report.paths_after = count_paths(&layers);
    Ok((layers, report))
}

pub fn emit_optimized(
    input: OptimizeInput,
    machine: &MachineProfile,
    settings: &OptimizeSettings,
) -> Result<String> {
    let (layers, _) = optimize(input, settings)?;
    gcode_core::emit(&layers, machine)
}

pub fn emit_optimized_3mf(
    input: OptimizeInput,
    machine: &MachineProfile,
    settings: &OptimizeSettings,
) -> Result<Vec<u8>> {
    let (layers, _) = optimize(input, settings)?;
    gcode_core::emit_3mf(&layers, machine)
}

/// Optimize then emit the machine job dialect (heat + retract).
pub fn emit_optimized_job(
    input: OptimizeInput,
    job: &JobProfile,
    settings: &OptimizeSettings,
) -> Result<String> {
    let (layers, _) = optimize(input, settings)?;
    gcode_core::emit_job(&layers, job)
}

/// Like [`emit_optimized_job`] with one extrusion width per segment of the paths
/// that have any in `widths[layer][path]`; the others keep the nominal width.
/// Paths with widths keep every vertex and their start; they are only reordered
/// and turned around, together with their widths. Without any widths the job is
/// exactly the one of [`emit_optimized_job`]. Combing contours are not supported.
pub fn emit_optimized_job_with_widths(
    input: OptimizeInput,
    widths: Vec<Vec<Vec<f64>>>,
    job: &JobProfile,
    settings: &OptimizeSettings,
) -> Result<String> {
    if widths.iter().flatten().all(Vec::is_empty) {
        return emit_optimized_job(input, job, settings);
    }
    settings.validate()?;
    if input.layers.len() > MAX_LAYERS {
        return Err(invalid(
            "OPT_LAYER_LIMIT",
            "Optimization exceeded 2048 layers",
        ));
    }
    let shape = widths.len() == input.layers.len()
        && widths
            .iter()
            .zip(&input.layers)
            .all(|(table, layer)| table.len() == layer.paths.len());
    if !shape || !input.avoid.is_empty() {
        return Err(invalid(
            "OPT_WIDTH_TABLE",
            "Widths need one entry per path and no combing contours",
        ));
    }
    let mut budget = Budget::new();
    let mut layers = Vec::with_capacity(input.layers.len());
    let mut table = Vec::with_capacity(input.layers.len());
    for (layer, widths) in input.layers.into_iter().zip(widths) {
        let mut beads = Vec::with_capacity(layer.paths.len());
        let mut previous = None;
        for (mut path, widths) in layer.paths.into_iter().zip(widths) {
            if widths.is_empty() {
                path = simplify_path(&path, settings.simplify_tolerance_mm, &mut budget)?;
                rotate_seam(&mut path, settings.seam, previous);
            }
            previous = path_end(&path);
            beads.push(WideBead { path, widths });
        }
        crate::order::order_layer(&mut beads, settings.max_2opt_swaps, &mut budget)?;
        let (paths, widths) = beads
            .into_iter()
            .map(|WideBead { path, widths }| {
                let segments = path.points.len().saturating_sub(1)
                    + usize::from(path.closed && path.points.len() >= 3);
                let widths = if widths.is_empty() {
                    vec![job.machine.line_width_mm; segments]
                } else {
                    widths
                };
                (path, widths)
            })
            .unzip();
        layers.push(PlannedLayer {
            z_mm: layer.z_mm,
            paths,
        });
        table.push(widths);
    }
    gcode_core::emit_job_variable_width(&layers, &table, job)
}

/// Optimize then package a thick `.gcode.3mf` job with optional mesh body.
pub fn emit_optimized_gcode_3mf_job(
    input: OptimizeInput,
    job: &JobProfile,
    settings: &OptimizeSettings,
    mesh: Option<&MeshBody>,
) -> Result<Vec<u8>> {
    let (layers, _) = optimize(input, settings)?;
    gcode_core::emit_gcode_3mf_job(&layers, job, mesh)
}
