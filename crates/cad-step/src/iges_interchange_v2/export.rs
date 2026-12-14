use super::*;

#[derive(Clone)]
pub(super) struct OutEntity {
    ty: usize,
    pub(super) form: usize,
    label: String,
    color: i32,
    values: Vec<String>,
}
pub(super) struct Writer {
    pub(super) entities: Vec<OutEntity>,
}
impl Writer {
    pub(super) fn new() -> Self {
        Self { entities: vec![] }
    }
    pub(super) fn emit(&mut self, ty: usize, values: Vec<String>) -> usize {
        self.entities.push(OutEntity {
            ty,
            form: usize::from(matches!(ty, 502 | 504 | 508 | 510 | 514)),
            label: String::new(),
            color: 0,
            values,
        });
        2 * self.entities.len() - 1
    }
}
pub(super) fn number(x: f64) -> String {
    format!("{x:.17e}")
}
pub(super) fn curve_values(c: &Curve, dim: usize) -> Result<Vec<String>> {
    let (start, end) = CurveDispatcher::endpoints(c)?;
    let n = c.control_points.len();
    let mut v = vec![
        "126".into(),
        (n - 1).to_string(),
        c.degree.to_string(),
        "0".into(),
        ((c.periodic || start == end) as usize).to_string(),
        (c.weights.iter().all(|weight| *weight == c.weights[0]) as usize).to_string(),
        (c.periodic as usize).to_string(),
    ];
    v.extend(c.knots.iter().map(|x| number(*x)));
    v.extend(c.weights.iter().map(|x| number(*x)));
    for p in &c.control_points {
        v.push(number(p[0]));
        v.push(number(p[1]));
        v.push(number(if dim == 3 { p[2] } else { 0. }));
    }
    let d = c.domain();
    v.extend([
        number(d[0]),
        number(d[1]),
        "0".into(),
        "0".into(),
        "1".into(),
    ]);
    Ok(v)
}
pub(super) fn surface_values(s: &Surface) -> Result<Vec<String>> {
    let nu = s.control_points.len();
    let nv = s.control_points[0].len();
    let closed_u = s.periodic_u || s.iso(Axis::U, s.knots_u[s.degree_u])? == s.iso(Axis::U, s.knots_u[nu])?;
    let closed_v = s.periodic_v || s.iso(Axis::V, s.knots_v[s.degree_v])? == s.iso(Axis::V, s.knots_v[nv])?;
    let polynomial = s.weights.iter().flatten().all(|w| *w == s.weights[0][0]);
    let mut v = vec![
        "128".into(),
        (nu - 1).to_string(),
        (nv - 1).to_string(),
        s.degree_u.to_string(),
        s.degree_v.to_string(),
        (closed_u as usize).to_string(),
        (closed_v as usize).to_string(),
        (polynomial as usize).to_string(),
        (s.periodic_u as usize).to_string(),
        (s.periodic_v as usize).to_string(),
    ];
    v.extend(s.knots_u.iter().map(|x| number(*x)));
    v.extend(s.knots_v.iter().map(|x| number(*x)));
    for j in 0..nv {
        v.extend((0..nu).map(|i| number(s.weights[i][j])));
    }
    for j in 0..nv {
        for row in &s.control_points {
            v.extend(row[j].iter().map(|x| number(*x)));
        }
    }
    let u = [
        s.knots_u[s.degree_u],
        s.knots_u[s.knots_u.len() - s.degree_u - 1],
    ];
    let q = [
        s.knots_v[s.degree_v],
        s.knots_v[s.knots_v.len() - s.degree_v - 1],
    ];
    v.extend([number(u[0]), number(u[1]), number(q[0]), number(q[1])]);
    Ok(v)
}
fn canonical(values: &[String]) -> String {
    values
        .iter()
        .map(|v| v.trim())
        .collect::<Vec<_>>()
        .join(",")
}
fn digest_values(values: &[String]) -> String {
    let mut h = 0xcbf29ce484222325u64;
    for b in canonical(values).bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

pub(super) fn pad_record(payload: &str, section: char, sequence: usize, width: usize) -> Result<String> {
    if payload.len() > width {
        return Err(refuse("IGES physical payload overflow"));
    }
    Ok(format!(
        "{payload:<width$}{section}{sequence:>7}",
        width = width
    ))
}
pub(super) fn hollerith(s: &str) -> String {
    format!("{}H{s}", s.len())
}
// Numeric parameters must fit in one physical record. Hollerith metadata may
// span records and retains every payload byte, including spaces.
pub(super) fn parameter_records(ty: usize, values: &[String]) -> Vec<String> {
    if ty == 406 {
        return format!("{};", values.join(",")).as_bytes().chunks(64)
            .map(|part| String::from_utf8_lossy(part).into_owned()).collect();
    }
    let mut rows = Vec::new();
    let mut row = String::new();
    for (i, value) in values.iter().enumerate() {
        if row.len() + value.len() + 1 > 64 {
            rows.push(std::mem::take(&mut row));
        }
        row.push_str(value);
        row.push(if i + 1 == values.len() { ';' } else { ',' });
    }
    rows.push(row);
    rows
}

#[cfg(test)]
pub(super) fn render(w: Writer) -> Result<String> {
    render_in_units(w, IgesLengthUnit::Millimeter, 1.)
}

fn render_in_units(mut w: Writer, unit: IgesLengthUnit, maximum: f64) -> Result<String> {
    let mut p_lines = Vec::new();
    let mut p_start = Vec::new();
    for (index, e) in w.entities.iter().enumerate() {
        let de = 2 * index + 1;
        p_start.push(p_lines.len() + 1);
        if e.values.iter().any(|value| !value.is_ascii()) {
            return Err(refuse("Non-ASCII IGES parameter"));
        }
        let rows = parameter_records(e.ty, &e.values);
        if rows.len() > MAX_ENTITY_PARAMETER_ROWS {
            return Err(refuse("IGES entity parameter span exceeds supported limit"));
        }
        for payload in rows {
            p_lines.push(
                pad_record(&payload, 'P', p_lines.len() + 1, 64)?[..64].to_string()
                    + &format!("{de:>8}P{:>7}", p_lines.len() + 1),
            );
        }
    }
    let mut lines = vec![pad_record(
        "OpenSCAD Viewer direct finite B-rep",
        'S',
        1,
        72,
    )?];
    let name = match unit {
        IgesLengthUnit::Inch => "IN", IgesLengthUnit::Millimeter => "MM",
        IgesLengthUnit::Foot => "FT", IgesLengthUnit::Mile => "MI",
        IgesLengthUnit::Meter => "M", IgesLengthUnit::Kilometer => "KM",
        IgesLengthUnit::Mil => "MIL", IgesLengthUnit::Micrometer => "UM",
        IgesLengthUnit::Centimeter => "CM", IgesLengthUnit::Microinch => "UIN",
    };
    let resolution = if unit == IgesLengthUnit::Millimeter { "0.001".to_owned() }
        else { number(0.001 / unit.scale_to_mm()) };
    let global = format!(
        "1H,,1H;,{} ,{} ,{} ,{} ,32,38,6,308,15,{},1.0,{},{},1,{resolution},{},{resolution},{},{},{},11,0,{};",
        hollerith("OpenSCAD Viewer"),
        hollerith("open-scad-viewer"),
        hollerith("OpenSCAD Viewer"),
        hollerith("open-scad-viewer"),
        hollerith("IGES2.4"),
        unit.flag(),
        hollerith(name),
        hollerith("20260917.000000"),
        number(maximum),
        hollerith(""),
        hollerith(""),
        hollerith("20260917.000000")
    );
    for (i, chunk) in global.as_bytes().chunks(72).enumerate() {
        lines.push(pad_record(
            std::str::from_utf8(chunk).unwrap(),
            'G',
            i + 1,
            72,
        )?);
    }
    p_start.push(p_lines.len() + 1);
    for (index, e) in w.entities.iter_mut().enumerate() {
        let de = 2 * index + 1;
        let status = if matches!(e.ty, 502 | 504 | 508 | 510) { "00010000" } else { "00000000" };
        let a = format!(
            "{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}",
            e.ty, p_start[index], 0, 0, 0, 0, 0, 0, status
        );
        let b = format!(
            "{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:>8}{:<8}{:>8}",
            e.ty, 0, e.color, p_start[index + 1] - p_start[index], e.form, 0, 0, e.label, 0
        );
        lines.push(pad_record(&a, 'D', de, 72)?);
        lines.push(pad_record(&b, 'D', de + 1, 72)?);
    }
    for p in &p_lines {
        lines.push(p.clone());
    }
    let terminate = format!(
        "S{:>7}G{:>7}D{:>7}P{:>7}",
        1,
        lines.iter().filter(|l| l.as_bytes()[72] == b'G').count(),
        2 * w.entities.len(),
        p_lines.len()
    );
    lines.push(pad_record(&terminate, 'T', 1, 72)?);
    if lines.len() > MAX_RECORDS {
        return Err(refuse("IGES output exceeds record limit"));
    }
    let text = lines.join("\n") + "\n";
    if text.len() > MAX_BYTES {
        return Err(refuse("IGES output exceeds 16 MiB"));
    }
    Ok(text)
}

fn write_topology_properties(writer: &mut Writer, groups: [(TopoKind, &[TopoId], Vec<usize>); 6]) {
    for (kind, ids, targets) in groups {
        let mut ordinal = BTreeMap::<usize, usize>::new();
        for (&id, target) in ids.iter().zip(targets) {
            let occurrence = ordinal.entry(target).or_insert(0);
            let values = &writer.entities[(target - 1) / 2].values;
            let payload = format!(
                "OSCAD_TOPO/IGES2|{}|{}|{}|{}",
                kind.as_str(),
                id,
                digest_values(values),
                *occurrence
            );
            *occurrence += 1;
            let de = writer.emit(
                406,
                vec![
                    "406".into(),
                    "15".into(),
                    hollerith(&payload),
                    target.to_string(),
                ],
            );
            writer.entities[(de - 1) / 2].form = 15;
        }
    }
}

pub fn export_iges_v2(model: &Model) -> Result<(String, FeatureCertificate, IgesV2Report)> {
    export_iges_v2_in_units(model, IgesLengthUnit::Millimeter)
}

fn model_in_units(model:&Model,unit:IgesLengthUnit)->Result<(std::borrow::Cow<'_, Model>,f64)>{
    let mut maximum: f64 = 0.;
    let scale = unit.scale_to_mm();
    let model = if unit == IgesLengthUnit::Millimeter {
        std::borrow::Cow::Borrowed(model)
    } else {
        let mut converted = model.clone();
        let convert = |point: &mut [f64]| -> Result<()> {
            for x in point {
                let q = *x / scale;
                if !q.is_finite() || (*x != 0. && q == 0.) || (q * scale - *x).abs() > model.tolerance_mm * 0.125 {
                    return Err(refuse("IGES unit cannot represent the model coordinates within tolerance"));
                }
                *x = q;
            }
            Ok(())
        };
        for v in &mut converted.0.vertices { convert(&mut v.point)?; }
        for e in &mut converted.0.edges {
            for p in &mut e.curve.control_points { convert(p)?; }
        }
        for f in &mut converted.0.faces {
            for p in f.surface.control_points.iter_mut().flatten() { convert(p)?; }
        }
        std::borrow::Cow::Owned(converted)
    };
    for p in model.faces.iter().flat_map(|f| f.surface.control_points.iter().flatten())
        .chain(model.edges.iter().flat_map(|e| &e.curve.control_points)) {
        for value in p { maximum = maximum.max(value.abs()); }
    }
    Ok((model, maximum))
}

/// Emit spatial coordinates in the selected file unit. The original 2D
/// pcurves, spline parameters and rational weights remain dimensionless.
pub fn export_iges_v2_in_units(model: &Model, unit: IgesLengthUnit) -> Result<(String, FeatureCertificate, IgesV2Report)> {
    model.validate()?;
    if model.bodies.is_empty() && model.shells.iter().all(|s| s.closed) {
        return Err(refuse("IGES /2 requires a solid body or an open shell"));
    }
    if model.loops.iter().flat_map(|l| &l.coedges).any(|c| c.trim().is_some()) {
        return Err(refuse("IGES /2 requires full authored edge clocks"));
    }
    let (converted, maximum) = model_in_units(model,unit)?;
    let model = converted.as_ref();
    let mut w = Writer::new();
    let surfaces = model
        .faces
        .iter()
        .map(|face| Ok(w.emit(128, surface_values(&face.surface)?)))
        .collect::<Result<Vec<_>>>()?;
    let curves = model
        .edges
        .iter()
        .map(|edge| Ok(w.emit(126, curve_values(&edge.curve, 3)?)))
        .collect::<Result<Vec<_>>>()?;
    let mut vertex_values = vec!["502".into(), model.vertices.len().to_string()];
    for vertex in &model.vertices {
        vertex_values.extend(vertex.point.iter().map(|x| number(*x)))
    }
    let vertex_list = w.emit(502, vertex_values);
    let mut edge_values = vec!["504".into(), model.edges.len().to_string()];
    for (i, e) in model.edges.iter().enumerate() {
        edge_values.extend([
            curves[i].to_string(),
            vertex_list.to_string(),
            (e.vertices[0] + 1).to_string(),
            vertex_list.to_string(),
            (e.vertices[1] + 1).to_string(),
        ])
    }
    let edge_list = w.emit(504, edge_values);
    let mut loop_des = Vec::new();
    for l in &model.loops {
        let mut values = vec!["508".into(), l.coedges.len().to_string()];
        for c in &l.coedges {
            let pc = w.emit(126, curve_values(&c.pcurve, 2)?);
            values.extend([
                "0".into(),
                edge_list.to_string(),
                (c.edge + 1).to_string(),
                ((!c.reversed) as usize).to_string(),
                "1".into(),
                "0".into(),
                pc.to_string(),
            ]);
        }
        loop_des.push(w.emit(508, values));
    }
    let mut face_des = Vec::new();
    for (i, face) in model.faces.iter().enumerate() {
        let loops = std::iter::once(face.outer)
            .chain(face.holes.iter().copied())
            .collect::<Vec<_>>();
        let mut values = vec![
            "510".into(),
            surfaces[i].to_string(),
            loops.len().to_string(),
            "1".into(),
        ];
        values.extend(loops.iter().map(|i| loop_des[*i].to_string()));
        face_des.push(w.emit(510, values));
    }
    let mut shell_des = Vec::new();
    for shell in &model.shells {
        let mut values = vec!["514".into(), shell.faces.len().to_string()];
        for f in &shell.faces {
            values.extend([
                face_des[f.face].to_string(),
                ((!f.reversed) as usize).to_string(),
            ])
        }
        let de = w.emit(514, values);
        w.entities[(de-1)/2].form = if shell.closed { 1 } else { 2 };
        shell_des.push(de);
    }
    let mut body_des = Vec::new();
    for body in &model.bodies {
        let mut values = vec![
            "186".into(),
            shell_des[body.outer_shell].to_string(),
            "1".into(),
            body.inner_shells.len().to_string(),
        ];
        for s in &body.inner_shells {
            values.extend([shell_des[*s].to_string(), "0".into()])
        }
        body_des.push(w.emit(186, values));
    }
    let groups = [
        (
            TopoKind::Vertex,
            model.1.vertices.as_slice(),
            vec![vertex_list; model.vertices.len()],
        ),
        (
            TopoKind::Edge,
            model.1.edges.as_slice(),
            vec![edge_list; model.edges.len()],
        ),
        (TopoKind::Loop, model.1.loops.as_slice(), loop_des.clone()),
        (TopoKind::Face, model.1.faces.as_slice(), face_des.clone()),
        (
            TopoKind::Shell,
            model.1.shells.as_slice(),
            shell_des.clone(),
        ),
        (TopoKind::Body, model.1.bodies.as_slice(), body_des.clone()),
    ];
    write_topology_properties(&mut w, groups);
    let text = render_in_units(w, unit, maximum)?;
    exchange_report(text,model,unit)
}

fn exchange_report(text:String, model:&Model, unit:IgesLengthUnit)
    -> Result<(String,FeatureCertificate,IgesV2Report)> {
    let entity_count = parse(&text)?.0.len();
    let topology_count = model.vertices.len()
        + model.edges.len()
        + model.loops.len()
        + model.faces.len()
        + model.shells.len()
        + model.bodies.len();
    Ok((
        text,
        FeatureCertificate {
            capability: IGES_INTERCHANGE_V2_CAPABILITY,
            complete: true,
            notes: vec![
                "direct_model_export",
                "rational_126_128",
                if model.bodies.is_empty() { "open_shell_514" } else { "manifold_186_topology" },
                "graph_bound_topoid_properties",
                "no_fallback",
            ],
        },
        IgesV2Report {
            trim_repairs: Vec::new(),
            identity: crate::step_interchange::StepIdentityReport {
                preserved: true,
                source: "internal-metadata",
                preserved_count: topology_count,
                created_count: 0,
                lost_count: 0,
            },
            ignored_metadata: vec![],
            entity_count,
            topology_count,
            units: IgesV2UnitReport::exported(unit),
            discarded: IgesV2DiscardReport::default(),
        },
    ))
}
