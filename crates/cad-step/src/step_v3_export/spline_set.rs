//! AP242 bounded wireframe or rectangular surface carriers. The same
//! encoder writes exact multiplicities and weights for trimmed B-reps.
use super::*;
use crate::step_interchange_v3::spline_set::{SURFACE, StepSplineSet, WIRE};
use std::fmt::Write;

/// Write one geometric set with no fabricated shell, face or solid. The
/// coordinates and uncertainty use the requested unit. Parameters, weights
/// and knot values are dimensionless and are not rescaled.
pub fn export_step_splines(
    set: &StepSplineSet,
    unit: StepLengthUnit,
    tolerance_mm: f64,
) -> Result<String> {
    set.check()?;
    if !tolerance_mm.is_finite() || !(1e-12..=1.).contains(&tolerance_mm) {
        return Err(refuse(
            "Expected a STEP spline uncertainty in [1e-12, 1] mm",
        ));
    }
    let mut w = Writer::new();
    w.unit = unit;
    w.geometric_set = true;
    w.enable_point_sharing();
    let mut ids = Vec::new();
    let (kind, group) = match set {
        StepSplineSet::Curves(curves) => {
            for c in curves {
                ids.push(emit_curve_source(&mut w, c));
            }
            (WIRE, "GEOMETRIC_CURVE_SET")
        }
        StepSplineSet::Surfaces(surfaces) => {
            for s in surfaces {
                let id = emit_surface_source(&mut w, s);
                let ([a, b], [c, d]) = crate::step_interchange_v3::spline_set::limits(s);
                ids.push(w.emit(format!(
                    "RECTANGULAR_TRIMMED_SURFACE('',#{id},{},.T.,.T.)",
                    floats(&[a, b, c, d])
                )));
            }
            (SURFACE, "GEOMETRIC_SET")
        }
    };
    if w.max_roundoff_mm > tolerance_mm * 0.125 {
        return Err(refuse(
            "Requested unit cannot retain the spline coordinates within tolerance",
        ));
    }
    let entry = w.emit(format!("{group}('',({}))", refs_text(&ids)));
    let length = unit.emit(&mut w);
    representation::write_representation(
        &mut w,
        length,
        tolerance_mm,
        representation::RepresentationItems {
            geometry_type: Some(kind),
            faces: &[],
            bodies: &[],
            surface_models: &[entry],
        },
        None,
        None,
        None,
    )?;
    let mut text = String::from(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('Bounded NURBS geometry'),'2;1');\nFILE_NAME('splines.step','',(''),(''),'OpenSCAD Viewer','OpenSCAD Viewer','');\nFILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));\nENDSEC;\nDATA;\n",
    );
    for (i, row) in w.rows.iter().enumerate() {
        let _ = writeln!(text, "#{}={row};", i + 1);
        enforce_output_limit(&text)?;
    }
    text.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    enforce_output_limit(&text)?;
    Ok(text)
}
