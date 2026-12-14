//! Deterministic vector feature-control/datum frames and canonical JSON for AP242 PMI.

use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PmiPresentationLayout {
    /// Point on the toleranced/datum geometry for the leader.
    pub anchor: [f64; 3],
    /// Lower-left frame origin in model coordinates, in the XY plane.
    pub frame_origin: [f64; 3],
}

#[derive(Clone, Debug, PartialEq)]
pub struct PmiPresentation {
    pub polylines: Vec<PmiPolyline>,
    /// Complete deterministic Part 21 presentation document. It deliberately
    /// contains no invented semantic copy; `semantic_entity` remains the link
    /// for the parent STEP writer when it merges the two graphs.
    pub part21: String,
}

pub(super) fn validate_point(point: &[f64; 3], entity: Option<usize>) -> PmiResult<()> {
    if point.iter().all(|x| x.is_finite()) {
        Ok(())
    } else {
        Err(PmiError::new(
            PmiErrorKind::InvalidPresentation,
            entity,
            "presentation coordinates must be finite",
        ))
    }
}

pub(super) fn validate_line(line: &PmiPolyline) -> PmiResult<()> {
    if line.points.len() < 2 {
        return Err(PmiError::new(
            PmiErrorKind::InvalidPresentation,
            Some(line.source_entity),
            "presentation polyline requires at least two points",
        ));
    }
    for point in &line.points {
        validate_point(point, Some(line.source_entity))?;
    }
    Ok(())
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn stroke(character: char) -> &'static [[f64; 2]] {
    // A compact deterministic single-stroke font. Unknown characters are a
    // visible box rather than silently disappearing from the control frame.
    match character {
        'A' => &[[0., 0.], [0.5, 1.], [1., 0.], [0.75, 0.4], [0.25, 0.4]],
        'B' => &[
            [0., 0.],
            [0., 1.],
            [0.7, 1.],
            [1., 0.75],
            [0.7, 0.55],
            [0., 0.55],
            [0.75, 0.55],
            [1., 0.25],
            [0.7, 0.],
            [0., 0.],
        ],
        'C' => &[[1., 1.], [0., 1.], [0., 0.], [1., 0.]],
        'D' => &[
            [0., 0.],
            [0., 1.],
            [0.6, 1.],
            [1., 0.6],
            [1., 0.4],
            [0.6, 0.],
            [0., 0.],
        ],
        'E' => &[
            [1., 1.],
            [0., 1.],
            [0., 0.],
            [1., 0.],
            [1., 0.15],
            [0., 0.15],
            [0., 0.5],
            [0.75, 0.5],
        ],
        'F' => &[
            [0., 0.],
            [0., 1.],
            [1., 1.],
            [1., 0.85],
            [0., 0.85],
            [0., 0.5],
            [0.75, 0.5],
        ],
        'G' => &[
            [1., 1.],
            [0., 1.],
            [0., 0.],
            [1., 0.],
            [1., 0.5],
            [0.55, 0.5],
        ],
        'H' => &[[0., 0.], [0., 1.], [0., 0.5], [1., 0.5], [1., 1.], [1., 0.]],
        'I' => &[[0., 1.], [1., 1.], [0.5, 1.], [0.5, 0.], [1., 0.], [0., 0.]],
        'J' => &[[1., 1.], [1., 0.25], [0.75, 0.], [0.25, 0.], [0., 0.25]],
        'K' => &[
            [0., 0.],
            [0., 1.],
            [0., 0.45],
            [1., 1.],
            [0., 0.45],
            [1., 0.],
        ],
        'L' => &[[0., 1.], [0., 0.], [1., 0.]],
        'M' => &[[0., 0.], [0., 1.], [0.5, 0.45], [1., 1.], [1., 0.]],
        'N' => &[[0., 0.], [0., 1.], [1., 0.], [1., 1.]],
        'O' => &[[0., 0.], [0., 1.], [1., 1.], [1., 0.], [0., 0.]],
        'P' => &[
            [0., 0.],
            [0., 1.],
            [0.75, 1.],
            [1., 0.75],
            [0.75, 0.5],
            [0., 0.5],
        ],
        'Q' => &[
            [0., 0.],
            [0., 1.],
            [1., 1.],
            [1., 0.],
            [0., 0.],
            [0.5, 0.4],
            [1.1, -0.1],
        ],
        'R' => &[
            [0., 0.],
            [0., 1.],
            [0.75, 1.],
            [1., 0.75],
            [0.75, 0.5],
            [0., 0.5],
            [1., 0.],
        ],
        'S' => &[[1., 1.], [0., 1.], [0., 0.5], [1., 0.5], [1., 0.], [0., 0.]],
        'T' => &[[0., 1.], [1., 1.], [0.5, 1.], [0.5, 0.]],
        'U' => &[[0., 1.], [0., 0.], [1., 0.], [1., 1.]],
        'V' => &[[0., 1.], [0.5, 0.], [1., 1.]],
        'W' => &[[0., 1.], [0.2, 0.], [0.5, 0.55], [0.8, 0.], [1., 1.]],
        'X' => &[[0., 0.], [1., 1.], [0.5, 0.5], [0., 1.], [1., 0.]],
        'Y' => &[[0., 1.], [0.5, 0.5], [1., 1.], [0.5, 0.5], [0.5, 0.]],
        'Z' => &[[0., 1.], [1., 1.], [0., 0.], [1., 0.]],
        '0' => &[[0., 0.], [0., 1.], [1., 1.], [1., 0.], [0., 0.], [1., 1.]],
        '1' => &[[0., 0.75], [0.5, 1.], [0.5, 0.], [0., 0.], [1., 0.]],
        '2' => &[[0., 1.], [1., 1.], [1., 0.5], [0., 0.], [1., 0.]],
        '3' => &[[0., 1.], [1., 1.], [0.5, 0.5], [1., 0.], [0., 0.]],
        '4' => &[[0., 1.], [0., 0.5], [1., 0.5], [0.75, 1.], [0.75, 0.]],
        '5' => &[[1., 1.], [0., 1.], [0., 0.5], [1., 0.5], [1., 0.], [0., 0.]],
        '6' => &[[1., 1.], [0., 1.], [0., 0.], [1., 0.], [1., 0.5], [0., 0.5]],
        '7' => &[[0., 1.], [1., 1.], [0.25, 0.]],
        '8' => &[
            [0., 0.],
            [0., 1.],
            [1., 1.],
            [1., 0.],
            [0., 0.],
            [0., 0.5],
            [1., 0.5],
            [1., 1.],
        ],
        '9' => &[[1., 0.5], [0., 0.5], [0., 1.], [1., 1.], [1., 0.], [0., 0.]],
        '.' => &[[0.45, 0.], [0.55, 0.], [0.55, 0.1], [0.45, 0.1], [0.45, 0.]],
        '-' => &[[0., 0.5], [1., 0.5]],
        '+' => &[[0., 0.5], [1., 0.5], [0.5, 0.5], [0.5, 1.], [0.5, 0.]],
        '|' => &[[0.5, 0.], [0.5, 1.]],
        '/' => &[[0., 0.], [1., 1.]],
        _ => &[[0., 0.], [0., 1.], [1., 1.], [1., 0.], [0., 0.], [1., 1.]],
    }
}

/// Generates deterministic vector feature-control/datum frames. Layouts are
/// explicit so this function never invents face geometry or a font dependency.
pub fn export_step_pmi_presentation(
    model: &StepPmiModel,
    layouts: &BTreeMap<usize, PmiPresentationLayout>,
    character_height: f64,
) -> PmiResult<PmiPresentation> {
    model.validate()?;
    if !character_height.is_finite() || character_height <= 0.0 {
        return Err(PmiError::new(
            PmiErrorKind::InvalidPresentation,
            None,
            "character_height must be finite and positive",
        ));
    }
    if layouts.len() > model.datum_features.len() + model.tolerances.len() {
        return Err(PmiError::new(
            PmiErrorKind::InvalidPresentation,
            None,
            "Extraneous PMI presentation layouts",
        ));
    }
    let mut polylines = Vec::new();
    for tolerance in &model.tolerances {
        let layout = layouts.get(&tolerance.entity).ok_or_else(|| {
            PmiError::new(
                PmiErrorKind::MissingLayout,
                Some(tolerance.entity),
                "missing tolerance presentation layout",
            )
        })?;
        validate_point(&layout.anchor, Some(tolerance.entity))?;
        validate_point(&layout.frame_origin, Some(tolerance.entity))?;
        let mut label = format!(
            "{} {}",
            tolerance
                .kind
                .as_step_entity()
                .trim_end_matches("_TOLERANCE")
                .replace('_', " "),
            tolerance.magnitude
        );
        for modifier in &tolerance.modifiers {
            label.push('|');
            label.push_str(&modifier.symbol());
        }
        for reference in &tolerance.datum_references {
            label.push('|');
            label.push_str(
                &reference
                    .datums
                    .iter()
                    .map(|d| {
                        format!(
                            "{}{}",
                            d.label,
                            d.modifiers
                                .iter()
                                .map(PmiModifier::symbol)
                                .collect::<String>()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("-"),
            );
            for modifier in &reference.modifiers {
                label.push('|');
                label.push_str(&modifier.symbol());
            }
        }
        emit_frame(
            &mut polylines,
            tolerance.entity,
            PmiPolylineRole::FeatureControlFrame,
            layout,
            &label,
            character_height,
        )?;
    }
    for datum in &model.datum_features {
        let layout = layouts.get(&datum.entity).ok_or_else(|| {
            PmiError::new(
                PmiErrorKind::MissingLayout,
                Some(datum.entity),
                "missing datum presentation layout",
            )
        })?;
        validate_point(&layout.anchor, Some(datum.entity))?;
        validate_point(&layout.frame_origin, Some(datum.entity))?;
        emit_frame(
            &mut polylines,
            datum.entity,
            PmiPolylineRole::DatumFrame,
            layout,
            &datum.label,
            character_height,
        )?;
    }
    polylines.sort_by_key(|line| (line.semantic_entity, line.role));
    for line in &polylines {
        validate_line(line)?;
    }
    if polylines.is_empty() {
        return Err(PmiError::new(
            PmiErrorKind::MissingLayout,
            None,
            "No semantic annotations to draw",
        ));
    }
    let part21 = presentation_part21(&polylines)?;
    Ok(PmiPresentation { polylines, part21 })
}

fn emit_frame(
    out: &mut Vec<PmiPolyline>,
    entity: usize,
    frame_role: PmiPolylineRole,
    layout: &PmiPresentationLayout,
    label: &str,
    height: f64,
) -> PmiResult<()> {
    if out.len() + 2 + label.chars().count() > 4096 {
        return Err(PmiError::new(
            PmiErrorKind::InvalidPresentation,
            Some(entity),
            "PMI vector output exceeds 4096 paths",
        ));
    }
    let source = out.len() + 1;
    let width = (label.chars().count() as f64 * 0.8 + 0.4) * height;
    let o = layout.frame_origin;
    let corners = [
        o,
        add(o, [width, 0., 0.]),
        add(o, [width, 2. * height, 0.]),
        add(o, [0., 2. * height, 0.]),
        o,
    ];
    out.push(PmiPolyline {
        source_entity: source,
        semantic_entity: Some(entity),
        role: frame_role,
        points: corners.to_vec(),
    });
    out.push(PmiPolyline {
        source_entity: source + 1,
        semantic_entity: Some(entity),
        role: PmiPolylineRole::Leader,
        points: vec![
            layout.anchor,
            add(o, [-0.5 * height, height, 0.]),
            add(o, [0., height, 0.]),
        ],
    });
    let mut x = 0.2 * height;
    let mut source_entity = source + 2;
    for character in label.chars() {
        if character != ' ' {
            let points = stroke(character.to_ascii_uppercase())
                .iter()
                .map(|p| {
                    add(
                        o,
                        [x + p[0] * 0.6 * height, 0.5 * height + p[1] * height, 0.],
                    )
                })
                .collect();
            out.push(PmiPolyline {
                source_entity,
                semantic_entity: Some(entity),
                role: PmiPolylineRole::Text,
                points,
            });
        }
        source_entity += 1;
        x += 0.8 * height;
    }
    Ok(())
}

fn step_string(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

pub(super) fn canonical_real(value: f64) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    format!("{value:.17e}").replace('e', "E")
}

/// Emit a self-contained millimetre drawing, optionally retaining explicit
/// back-links when this block is appended to an existing semantic document.
pub(crate) fn drawing_block(
    lines: &[PmiPolyline],
    start: usize,
    attached: bool,
) -> PmiResult<String> {
    if start > usize::MAX - 100_000 || lines.len() > 4096 {
        return Err(PmiError::new(
            PmiErrorKind::InvalidPresentation,
            None,
            "PMI drawing entity limit",
        ));
    }
    let [mm, rad, sr, ctx, font, colour, style, assignment] = std::array::from_fn(|i| start + i);
    let mut next = start + 8;
    let mut body=format!("#{mm}=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.));
#{rad}=(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.));
#{sr}=(NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT());
#{ctx}=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr})) REPRESENTATION_CONTEXT('PMI','3D'));
#{font}=DRAUGHTING_PRE_DEFINED_CURVE_FONT('continuous');
#{colour}=COLOUR_RGB('black',0.,0.,0.);
#{style}=CURVE_STYLE('PMI',#{font},POSITIVE_LENGTH_MEASURE(0.18),#{colour});
#{assignment}=PRESENTATION_STYLE_ASSIGNMENT((#{style}));
");
    let mut items = Vec::new();
    for line in lines {
        let mut point_ids = Vec::new();
        for point in &line.points {
            point_ids.push(next);
            body.push_str(&format!(
                "#{}=CARTESIAN_POINT('',({}, {}, {}));\n",
                next,
                canonical_real(point[0]),
                canonical_real(point[1]),
                canonical_real(point[2])
            ));
            next += 1;
        }
        let polyline = next;
        next += 1;
        body.push_str(&format!(
            "#{}=POLYLINE('',({}));\n",
            polyline,
            point_ids
                .iter()
                .map(|id| format!("#{id}"))
                .collect::<Vec<_>>()
                .join(",")
        ));
        items.push((next, line.semantic_entity));
        body.push_str(&format!(
            "#{}=ANNOTATION_CURVE_OCCURRENCE({},(#{assignment}),#{});\n",
            next,
            step_string(&format!(
                "PMI semantic #{}",
                line.semantic_entity.unwrap_or(line.source_entity)
            )),
            polyline
        ));
        next += 1;
    }
    let model = next;
    let refs = items
        .iter()
        .map(|(id, _)| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(",");
    body.push_str(&format!(
        "#{model}=DRAUGHTING_MODEL('PMI',({refs}),#{ctx});\n"
    ));
    if attached {
        for (item, semantic) in items {
            let Some(id) = semantic else { continue };
            next += 1;
            body.push_str(&format!(
                "#{next}=DRAUGHTING_MODEL_ITEM_ASSOCIATION('','',#{id},#{model},#{item});\n"
            ));
        }
    }
    if body.len() > 4 * 1024 * 1024 {
        return Err(PmiError::new(
            PmiErrorKind::InvalidPresentation,
            None,
            "PMI drawing exceeds 4 MiB",
        ));
    }
    Ok(body)
}

fn presentation_part21(lines: &[PmiPolyline]) -> PmiResult<String> {
    let body = drawing_block(lines, 1, false)?;
    Ok(format!(
        "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('DETERMINISTIC PMI PRESENTATION'),'2;1');\nFILE_NAME('pmi-presentation.step','1970-01-01T00:00:00',(''),(''),'open-scad-viewer','open-scad-viewer','');\nFILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));\nENDSEC;\nDATA;\n{body}ENDSEC;\nEND-ISO-10303-21;\n"
    ))
}
