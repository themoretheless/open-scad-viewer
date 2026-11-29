use super::*;

pub(super) fn dispatch(v: &Value, op: &str) -> Option<Result<Value>> {
    let res = match op {
        "curve_catenary" => (|| {
            encode(catenary::approximate(
                field(v, "center")?,
                field(v, "scale")?,
                field(v, "start_x")?,
                field(v, "end_x")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_archimedean_spiral" => (|| {
            encode(archimedean_spiral::approximate(
                field(v, "center")?,
                field(v, "start_radius")?,
                field(v, "end_radius")?,
                field(v, "start_degrees")?,
                field(v, "end_degrees")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_epicycloid" => (|| {
            encode(circular_rolling::approximate_epicycloid(
                field(v, "center")?,
                field(v, "fixed_radius")?,
                field(v, "rolling_radius")?,
                field(v, "start_radians")?,
                field(v, "end_radians")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_hypocycloid" => (|| {
            encode(circular_rolling::approximate_hypocycloid(
                field(v, "center")?,
                field(v, "fixed_radius")?,
                field(v, "rolling_radius")?,
                field(v, "start_radians")?,
                field(v, "end_radians")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_trochoid" => (|| {
            encode(trochoid::approximate(
                field(v, "center")?,
                field(v, "rolling_radius")?,
                field(v, "tracing_radius")?,
                field(v, "start_radians")?,
                field(v, "end_radians")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_cycloid" => (|| {
            encode(trochoid::approximate_cycloid(
                field(v, "center")?,
                field(v, "radius")?,
                field(v, "start_radians")?,
                field(v, "end_radians")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_lissajous" => (|| {
            encode(lissajous::approximate(
                field(v, "center")?,
                field(v, "amplitudes")?,
                field(v, "frequencies")?,
                field(v, "phases_degrees")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_logarithmic_spiral" => (|| {
            encode(logarithmic_spiral::approximate(
                field(v, "center")?,
                field(v, "radius")?,
                field(v, "growth")?,
                field(v, "start_radians")?,
                field(v, "end_radians")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_involute" => (|| {
            encode(involute::approximate(
                field(v, "center")?,
                field(v, "radius")?,
                field(v, "start_radians")?,
                field(v, "end_radians")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_variable_pitch_helix" => (|| {
            encode(helix::approximate_variable_pitch(
                field(v, "center")?,
                field(v, "radius")?,
                field(v, "height")?,
                field(v, "turns")?,
                [field(v, "start_pitch")?, field(v, "end_pitch")?],
                field(v, "phase_degrees")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_elliptic_helix" => (|| {
            encode(helix::approximate_elliptic(
                field(v, "center")?,
                field(v, "radius_x")?,
                field(v, "radius_y")?,
                field(v, "height")?,
                field(v, "turns")?,
                field(v, "phase_degrees")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_conical_helix" => (|| {
            encode(helix::approximate_conical(
                field(v, "center")?,
                field(v, "start_radius")?,
                field(v, "end_radius")?,
                field(v, "height")?,
                field(v, "turns")?,
                field(v, "phase_degrees")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        "curve_helix" => (|| {
            encode(helix::approximate(
                field(v, "center")?,
                field(v, "radius")?,
                field(v, "height")?,
                field(v, "turns")?,
                field(v, "phase_degrees")?,
                field(v, "max_deviation")?,
            )?)
        })(),
        _ => return None,
    };
    Some(res)
}
