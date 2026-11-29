mod model_and_assembly;
mod mechanical_parts;
mod analytic_primitives;
mod surface_edits;
mod clearance_and_motion;
mod measures_and_continuity;
mod parameter_maps_and_shells;
mod trimmed_faces;
mod modeling;

pub(super) fn signature(name: &str) -> Option<&'static [&'static str]> {
    model_and_assembly::signature(name)
        .or_else(|| mechanical_parts::signature(name))
        .or_else(|| analytic_primitives::signature(name))
        .or_else(|| surface_edits::signature(name))
        .or_else(|| clearance_and_motion::signature(name))
        .or_else(|| measures_and_continuity::signature(name))
        .or_else(|| parameter_maps_and_shells::signature(name))
        .or_else(|| trimmed_faces::signature(name))
        .or_else(|| modeling::signature(name))
}
