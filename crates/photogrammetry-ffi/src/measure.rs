//! Comparison with a reference mesh and the scale from known distances. Nothing here
//! needs a photo session.
use super::{Result, Value, field, input};
use photogrammetry_core::metrology::{
    CompareOptions, Deviation, FitMode, FitStatus, KnownDistance, Mesh, Similarity,
    SurfaceComparison, compare_to_reference, fit_points, scale_from_distances,
};
use value_codec::json;

/// Positions (three f64 per vertex) followed by triangles (three u32 each), little endian.
struct MeshBuffers {
    positions: Vec<[f64; 3]>,
    triangles: Vec<[u32; 3]>,
}
impl MeshBuffers {
    fn read(bytes: &[u8], vertices: usize) -> Result<Self> {
        let wrong = || input("A mesh buffer does not match its vertex count");
        let split = vertices.checked_mul(24).filter(|&n| n <= bytes.len());
        let (positions, triangles) = bytes.split_at(split.ok_or_else(wrong)?);
        let (positions, _) = positions.as_chunks::<8>();
        let (triangles, rest) = triangles.as_chunks::<4>();
        if !rest.is_empty() || !triangles.len().is_multiple_of(3) {
            return Err(wrong());
        }
        Ok(Self {
            positions: positions
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| p.map(f64::from_le_bytes))
                .collect(),
            triangles: triangles
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| t.map(u32::from_le_bytes))
                .collect(),
        })
    }
    fn mesh(&self) -> Mesh<'_> {
        Mesh {
            positions: &self.positions,
            triangles: &self.triangles,
        }
    }
}

fn decode(bytes: &[u8]) -> Result<Value> {
    value_codec::decode_binary(bytes).map_err(|e| input(e.to_string()))
}
fn has(value: &Value, key: &str) -> bool {
    value[key] != Value::Null
}

fn compare_options(value: &Value) -> Result<CompareOptions> {
    let fit = match value["fit"].as_str() {
        Some("none") => FitMode::None,
        Some("rigid") => FitMode::Rigid,
        Some("similarity") => FitMode::Similarity,
        _ => return Err(input("Unknown fit of the comparison")),
    };
    let mut options = CompareOptions {
        fit,
        ..Default::default()
    };
    if has(value, "tolerance") {
        options.tolerance = field(value, "tolerance")?;
    }
    if has(value, "start") {
        let start = &value["start"];
        options.start = Some(Similarity {
            scale: field(start, "scale")?,
            rotation: field(start, "rotation")?,
            translation: field(start, "translation")?,
        });
    } else if has(value, "startPoints") {
        let pairs = &value["startPoints"];
        let source: Vec<[f64; 3]> = field(pairs, "surface")?;
        let target: Vec<[f64; 3]> = field(pairs, "reference")?;
        let with_scale = fit == FitMode::Similarity;
        options.start = Some(fit_points(&source, &target, with_scale)?.transform);
    }
    Ok(options)
}

fn deviation_value(deviation: &Deviation) -> Value {
    let d = &deviation.distances;
    json!({
        "samples": d.samples,
        "mean": d.mean,
        "median": d.median,
        "p95": d.p95,
        "maximum": d.maximum,
        "withinTolerance": d.within_tolerance,
        "rms": deviation.rms,
        "bias": deviation.bias,
    })
}

fn comparison_value(comparison: &SurfaceComparison) -> Value {
    let fit = &comparison.fit;
    json!({
        "fit": {
            "status": match fit.status {
                FitStatus::NotFitted => "not-fitted",
                FitStatus::Reliable => "reliable",
                FitStatus::Unchecked => "unchecked",
                FitStatus::Ambiguous => "ambiguous",
                FitStatus::Poor => "poor",
                FitStatus::ScaleAtLimit => "scale-at-limit",
                FitStatus::NotConverged => "not-converged",
            },
            "transform": {
                "scale": fit.transform.scale,
                "rotation": fit.transform.rotation,
                "translation": fit.transform.translation,
            },
            "iterations": fit.iterations,
            "rms": fit.rms,
            // Not a number without a fit, which the transport turns into null.
            "inlierRms": fit.inlier_rms,
            "outlierShare": fit.outlier_share,
            "missingShare": fit.missing_share,
            "freeMotions": fit.free_motions,
            "otherPoses": fit.other_poses,
            "keptStart": fit.kept_start,
        },
        "surfaceToReference": deviation_value(&comparison.surface_to_reference),
        "referenceToSurface": deviation_value(&comparison.reference_to_surface),
    })
}

pub(super) fn compare(surface: Box<[u8]>, reference: Box<[u8]>, options: &[u8]) -> Result<Value> {
    let value = decode(options)?;
    let options = compare_options(&value)?;
    // The raw buffers may be large and are not needed during the comparison.
    let first = MeshBuffers::read(&surface, field(&value, "surfaceVertices")?)?;
    drop(surface);
    let second = MeshBuffers::read(&reference, field(&value, "referenceVertices")?)?;
    drop(reference);
    let (a, b) = (first.mesh(), second.mesh());
    compare_to_reference(a, b, &options, |_, _, _| true).map(|c| comparison_value(&c))
}

pub(super) fn scale(distances: &[u8]) -> Result<Value> {
    let value = decode(distances)?;
    let entries = value
        .as_array()
        .ok_or_else(|| input("Known distances must be a list"))?;
    let known = entries
        .iter()
        .map(|entry| {
            Ok(KnownDistance {
                from: field(entry, "from")?,
                to: field(entry, "to")?,
                distance: field(entry, "distance")?,
                deviation: if has(entry, "deviation") {
                    field(entry, "deviation")?
                } else {
                    1.
                },
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let estimate = scale_from_distances(&known)?;
    Ok(json!({
        "scale": estimate.scale,
        "standardError": estimate.standard_error,
        "residuals": estimate.residuals,
        "rmsResidual": estimate.rms_residual,
        "suspect": estimate.suspect,
    }))
}
