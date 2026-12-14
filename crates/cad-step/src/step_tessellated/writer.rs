//! Canonical AP242 replica output. Localise the point/normal table on each
//! face so that sharp edges survive even without an explicit pnindex map.
use super::*;
use crate::step_part21::{MAX_BYTES, MAX_INSTANCES};
use std::fmt::Write;

fn real(value: f64) -> String {
    if value == 0. {
        return "0.".into();
    }
    let mut s = format!("{value:E}");
    if !s.contains('.') {
        s.insert(s.find('E').unwrap_or(s.len()), '.');
    }
    s
}

fn triples(values: &[[f64; 3]]) -> Result<String> {
    let mut s = String::new();
    for &[x, y, z] in values {
        if ![x, y, z].into_iter().all(f64::is_finite) {
            return Err(refuse("Nonfinite STEP tessellation value"));
        }
        if !s.is_empty() {
            s.push(',');
        }
        let _ = write!(s, "({},{},{})", real(x), real(y), real(z));
        if s.len() > MAX_BYTES {
            return Err(refuse("STEP replica exceeds file budget"));
        }
    }
    Ok(s)
}

fn link(target: Option<usize>) -> String {
    target.map_or_else(|| "$".to_owned(), |i| format!("#{i}"))
}

fn quoted(value: &str) -> Result<String> {
    if value.chars().any(char::is_control) {
        return Err(refuse("Control character in tessellation label"));
    }
    let escaped =
        crate::step_interchange_v3::step_xde::encode_step_string(&value.replace('\\', "\\\\"));
    Ok(format!("'{}'", escaped.replace('\'', "''")))
}

struct Writer {
    next: usize,
    rows: String,
}

impl Writer {
    fn emit(&mut self, body: String) -> Result<usize> {
        let id = self.next;
        self.next = id
            .checked_add(1)
            .ok_or_else(|| refuse("STEP replica entity number overflow"))?;
        let _ = writeln!(self.rows, "#{id}={body};");
        if self.rows.len() > MAX_BYTES {
            return Err(refuse("STEP replica exceeds file budget"));
        }
        Ok(id)
    }

    fn mesh(&mut self, lod: &StepTessellatedLod0) -> Result<usize> {
        let start = self.next;
        let set = lod.source_kind == "surface-set";
        if start == 0
            || lod.faces.is_empty()
            || !matches!(lod.source_kind, "surface-set" | "solid" | "shell")
            || (set
                && (lod.faces.len() != 1
                    || lod.linked_entity_id.is_some()
                    || lod.faces[0].geometric_link.is_some()))
            || lod
                .faces
                .len()
                .saturating_mul(2)
                .saturating_add(lod.exact_brep_entity_ids.len())
                .saturating_add(16)
                > MAX_INSTANCES
        {
            return Err(refuse(
                "Invalid STEP replica start, kind or number of faces",
            ));
        }
        let mut budget = triangles::Budget::default();
        let mut refs = String::new();
        let mut last = 0;
        for face in &lod.faces {
            let n = face.positions.len();
            budget.add(n, face.triangles.len())?;
            if face.triangles.is_empty()
                || (face.normals.len() > 1 && face.normals.len() != n)
                || face.normals.contains(&[0.; 3])
            {
                return Err(refuse("Invalid STEP replica triangles or normals"));
            }
            let mut rows = String::new();
            for t in &face.triangles {
                let [a, b, c] = t.map(|v| v as usize);
                if a >= n
                    || b >= n
                    || c >= n
                    || face.positions[a] == face.positions[b]
                    || face.positions[a] == face.positions[c]
                    || face.positions[b] == face.positions[c]
                {
                    return Err(refuse("Invalid STEP replica triangle"));
                }
                if !rows.is_empty() {
                    rows.push(',');
                }
                let _ = write!(rows, "({},{},{})", a + 1, b + 1, c + 1);
            }
            let coordinates = self.emit(format!(
                "COORDINATES_LIST('',{n},({}))",
                triples(&face.positions)?
            ))?;
            let name = quoted(&face.name)?;
            let normals = triples(&face.normals)?;
            let row = if set {
                format!(
                    "TRIANGULATED_SURFACE_SET({name},#{coordinates},{n},({normals}),(),({rows}))"
                )
            } else {
                format!(
                    "TRIANGULATED_FACE({name},#{coordinates},{n},({normals}),{},(),({rows}))",
                    link(face.geometric_link)
                )
            };
            last = self.emit(row)?;
            if !refs.is_empty() {
                refs.push(',');
            }
            let _ = write!(refs, "#{last}");
        }
        let root = if set {
            last
        } else {
            let kind = if lod.source_kind == "solid" {
                "TESSELLATED_SOLID"
            } else {
                "TESSELLATED_SHELL"
            };
            self.emit(format!(
                "{kind}({},({refs}),{})",
                quoted(&lod.name)?,
                link(lod.linked_entity_id)
            ))?
        };
        for id in &lod.exact_brep_entity_ids {
            self.emit(format!("GEOMETRIC_MODEL_RELATIONSHIP('','',#{root},#{id})"))?;
        }
        if lod
            .linked_entity_id
            .into_iter()
            .chain(lod.faces.iter().filter_map(|f| f.geometric_link))
            .chain(lod.exact_brep_entity_ids.iter().copied())
            .any(|id| id == 0 || (start..self.next).contains(&id))
        {
            return Err(refuse("Invalid or colliding external STEP replica link"));
        }
        Ok(root)
    }

    fn product(&mut self, root: usize, uncertainty: Option<f64>) -> Result<()> {
        let mm = self.emit("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".into())?;
        let rad = self.emit("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".into())?;
        let sr = self.emit("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".into())?;
        let accuracy = if let Some(t) = uncertainty {
            if !t.is_finite() || t < 0. {
                return Err(refuse("Invalid STEP replica uncertainty"));
            }
            let id=self.emit(format!("UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#{mm},'distance_accuracy_value','')",real(t)))?;
            format!("GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{id}))")
        } else {
            String::new()
        };
        let ctx=self.emit(format!("(GEOMETRIC_REPRESENTATION_CONTEXT(3){accuracy}GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr}))REPRESENTATION_CONTEXT('','3D'))"))?;
        let rep = self.emit(format!(
            "TESSELLATED_SHAPE_REPRESENTATION('',(#{root}),#{ctx})"
        ))?;
        let app = self.emit("APPLICATION_CONTEXT('managed model based 3d engineering')".into())?;
        let pc = self.emit(format!("PRODUCT_CONTEXT('',#{app},'mechanical')"))?;
        let p = self.emit(format!("PRODUCT('replica','replica','',(#{pc}))"))?;
        let form = self.emit(format!("PRODUCT_DEFINITION_FORMATION('1','',#{p})"))?;
        let dc = self.emit(format!(
            "PRODUCT_DEFINITION_CONTEXT('part definition',#{app},'design')"
        ))?;
        let d = self.emit(format!("PRODUCT_DEFINITION('design','',#{form},#{dc})"))?;
        let shape = self.emit(format!("PRODUCT_DEFINITION_SHAPE('','',#{d})"))?;
        self.emit(format!("SHAPE_DEFINITION_REPRESENTATION(#{shape},#{rep})"))?;
        Ok(())
    }
}

/// Export DATA rows in millimetres. The caller resolves all external exact
/// topology references and supplies a millimetre context alongside the rows.
pub fn export_tessellated_replica_fragment(
    lod0: &StepTessellatedLod0,
    first_entity_id: usize,
) -> Result<String> {
    let mut w = Writer {
        next: first_entity_id,
        rows: String::new(),
    };
    w.mesh(lod0)?;
    Ok(w.rows)
}

/// Export an unlinked mesh in millimetres. Refuse to drop links to exact data.
pub fn export_tessellated_replica(lod0: &StepTessellatedLod0) -> Result<String> {
    if !lod0.exact_brep_entity_ids.is_empty()
        || lod0.linked_entity_id.is_some()
        || lod0.faces.iter().any(|f| f.geometric_link.is_some())
    {
        return Err(refuse(
            "Standalone replica cannot preserve exact-B-rep links; export a fragment beside the exact graph",
        ));
    }
    let mut w = Writer {
        next: 1,
        rows: String::from(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('OpenSCAD Viewer AP242 LOD-0 replica'),'2;1');\nFILE_NAME('lod0-replica.step','1970-01-01T00:00:00',('open-scad-viewer'),(''),'cad-step','','');\nFILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF'));\nENDSEC;\nDATA;\n",
        ),
    };
    let root = w.mesh(lod0)?;
    w.product(root, lod0.declared_tolerance)?;
    w.rows.push_str("ENDSEC;\nEND-ISO-10303-21;\n");
    if w.rows.len() > MAX_BYTES {
        return Err(refuse("STEP replica exceeds file budget"));
    }
    Ok(w.rows)
}
