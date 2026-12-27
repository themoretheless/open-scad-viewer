//! Validated millimeter mesh artifacts. Serialization and numeric admission are native.
use crate::export_file::Number;
use crate::{MeshView, Result, check, color, cross, error, norm, sub};
use mesh_topology::MAX_SCENE_TRIANGLES;
use std::collections::BTreeMap;
use std::fmt::{self, Write};

/// Largest file: the densest scene fits as binary STL, OBJ, PLY or 3MF. A host
/// that can carry less, such as a chat attachment, checks the size itself.
pub const MAX_BYTES: usize = 128 * 1024 * 1024;
pub(crate) const TOO_LARGE: &str = "Export exceeds 128 MiB.";
pub(crate) fn admit(mesh: &MeshView<'_>) -> Result<()> {
    check(
        mesh.indices.len() / 3 <= MAX_SCENE_TRIANGLES,
        &format!("Mesh export exceeds {MAX_SCENE_TRIANGLES} triangles."),
    )
}
struct Output(Vec<u8>);
impl Write for Output {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if text.len() > MAX_BYTES.saturating_sub(self.0.len()) {
            return Err(fmt::Error);
        }
        self.0.try_reserve(text.len()).map_err(|_| fmt::Error)?;
        self.0.extend_from_slice(text.as_bytes());
        Ok(())
    }
}

/// Length unit of the coordinates in a file whose format has no unit field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileUnit {
    Millimeter,
    Centimeter,
    Meter,
    Inch,
}

impl FileUnit {
    pub fn parse(code: &str) -> Result<Self> {
        match code {
            "mm" => Ok(Self::Millimeter),
            "cm" => Ok(Self::Centimeter),
            "m" => Ok(Self::Meter),
            "in" => Ok(Self::Inch),
            _ => Err(error("Mesh file unit must be mm, cm, m or in.")),
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Millimeter => "millimeter",
            Self::Centimeter => "centimeter",
            Self::Meter => "meter",
            Self::Inch => "inch",
        }
    }
    fn millimeters(self) -> f64 {
        match self {
            Self::Millimeter => 1.,
            Self::Centimeter => 10.,
            Self::Meter => 1000.,
            Self::Inch => 25.4,
        }
    }
}

/// [`export_colored`] of a millimeter mesh with the coordinates in `unit`. STL, OBJ and PLY
/// name the unit in their header or comment; OFF has no agreed place for it. AMF has a unit
/// field, so it always stays in millimeters.
pub fn export_in_unit(
    mesh: &MeshView<'_>,
    format: &str,
    colors: &[u32],
    unit: FileUnit,
) -> Result<Vec<u8>> {
    check(
        format != "amf" || unit == FileUnit::Millimeter,
        "AMF declares its own unit; export it in millimeters.",
    )?;
    if unit == FileUnit::Millimeter {
        return write(mesh, format, colors, unit);
    }
    let factor = unit.millimeters();
    let positions: Vec<f64> = mesh.positions.iter().map(|v| v / factor).collect();
    let scaled = MeshView {
        positions: &positions,
        indices: mesh.indices,
        uv: None,
    };
    write(&scaled, format, colors, unit)
}

pub fn export(mesh: &MeshView<'_>, format: &str) -> Result<Vec<u8>> {
    export_colored(mesh, format, &[])
}

/// PLY holds a colour for every face. OBJ holds colours at vertices, so a vertex between two
/// colours is written twice and an exact weld joins it again. The other formats ignore colours.
pub fn export_colored(mesh: &MeshView<'_>, format: &str, colors: &[u32]) -> Result<Vec<u8>> {
    write(mesh, format, colors, FileUnit::Millimeter)
}

fn write(mesh: &MeshView<'_>, format: &str, colors: &[u32], unit: FileUnit) -> Result<Vec<u8>> {
    let unit = unit.name();
    color::admit(colors, mesh.indices.len() / 3)?;
    check(
        matches!(format, "stl" | "stl_binary" | "obj" | "ply" | "off" | "amf"),
        "Unsupported mesh export format.",
    )?;
    admit(mesh)?;
    let report = mesh.inspect()?;
    check(
        report.degenerate_triangles == 0
            && report.non_manifold_edges == 0
            && report.orientation_conflicts == 0,
        "Mesh has invalid or inconsistent topology.",
    )?;
    if matches!(format, "stl" | "stl_binary" | "amf") {
        check(
            report.closed && report.signed_volume_mm3 > 0.,
            "Printing export requires a closed oriented mesh with positive volume.",
        )?;
    }
    if format == "stl" {
        // The name of an ASCII solid is free text up to the end of its line.
        let text = crate::export_stl(mesh)?.replacen('\n', &format!(" units: {unit}\n"), 1);
        check(text.len() <= MAX_BYTES, TOO_LARGE)?;
        return Ok(text.into_bytes());
    }
    if format == "stl_binary" {
        return binary_stl(mesh, unit);
    }
    if format == "obj" && !colors.is_empty() {
        return colored_obj(mesh, colors, unit);
    }
    let v_count = mesh.positions.len() / 3;
    let f_count = mesh.indices.len() / 3;
    let est_cap = match format {
        "obj" => 36 + v_count * 36 + f_count * 28,
        "ply" => 180 + v_count * 36 + f_count * 28,
        "off" => 32 + v_count * 36 + f_count * 28,
        "amf" => 160 + v_count * 96 + f_count * 64,
        _ => 256,
    }
    .min(MAX_BYTES);
    let mut out = Output(Vec::with_capacity(est_cap));
    let written = (|| -> fmt::Result {
        match format {
            "obj" => writeln!(out, "# RushGraph; units: {unit}")?,
            "ply" => write!(out, "ply\nformat ascii 1.0\ncomment units {unit}\nelement vertex {}\nproperty double x\nproperty double y\nproperty double z\nelement face {}\nproperty list uchar int vertex_indices\n{}end_header\n", mesh.positions.len()/3, mesh.indices.len()/3, if colors.is_empty() { "" } else { "property uchar red\nproperty uchar green\nproperty uchar blue\n" })?,
            "off" => writeln!(out, "OFF\n{} {} 0", mesh.positions.len()/3, mesh.indices.len()/3)?,
            "amf" => out.write_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?><amf unit=\"millimeter\" version=\"1.1\"><object id=\"0\"><mesh><vertices>")?,
            _ => unreachable!(),
        }
        for p in mesh.positions.as_chunks::<3>().0 {
            let [x, y, z] = [Number(p[0]), Number(p[1]), Number(p[2])];
            match format {
                "obj" => writeln!(out, "v {x} {y} {z}")?,
                "amf" => write!(
                    out,
                    "<vertex><coordinates><x>{x}</x><y>{y}</y><z>{z}</z></coordinates></vertex>"
                )?,
                _ => writeln!(out, "{x} {y} {z}")?,
            }
        }
        if format == "amf" {
            out.write_str("</vertices><volume>")?;
        }
        for (id, t) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
            let [a, b, c] = [t[0], t[1], t[2]];
            match format {
                "ply" if !colors.is_empty() => {
                    let [r, g, blue] = color::channels(colors[id]);
                    writeln!(out, "3 {a} {b} {c} {r} {g} {blue}")?
                }
                "obj" => writeln!(out, "f {} {} {}", a + 1, b + 1, c + 1)?,
                "amf" => write!(
                    out,
                    "<triangle><v1>{a}</v1><v2>{b}</v2><v3>{c}</v3></triangle>"
                )?,
                _ => writeln!(out, "3 {a} {b} {c}")?,
            }
        }
        if format == "amf" {
            out.write_str("</volume></mesh></object></amf>")?;
        }
        Ok(())
    })();
    written.map_err(|_| error("Export exceeds 128 MiB or allocation failed."))?;
    Ok(out.0)
}

fn colored_obj(mesh: &MeshView<'_>, colors: &[u32], unit: &str) -> Result<Vec<u8>> {
    let mut ids = BTreeMap::new();
    let mut out = Output(Vec::new());
    let mut faces = Output(Vec::new());
    let written = (|| -> fmt::Result {
        writeln!(out, "# RushGraph; units: {unit}; colours at vertices")?;
        for (t, &color) in mesh.indices.as_chunks::<3>().0.iter().zip(colors) {
            faces.write_str("f")?;
            for &vertex in t {
                let next = ids.len() + 1;
                let id = *ids.entry((vertex, color)).or_insert(next);
                if id == next {
                    let p = &mesh.positions[vertex * 3..vertex * 3 + 3];
                    write!(out, "v {} {} {}", Number(p[0]), Number(p[1]), Number(p[2]))?;
                    for channel in color::channels(color) {
                        write!(out, " {:.4}", f64::from(channel) / 255.)?;
                    }
                    out.write_str("\n")?;
                }
                write!(faces, " {id}")?;
            }
            faces.write_str("\n")?;
        }
        Ok(())
    })();
    written.map_err(|_| error("Export exceeds 128 MiB or allocation failed."))?;
    check(out.0.len() + faces.0.len() <= MAX_BYTES, TOO_LARGE)?;
    out.0.append(&mut faces.0);
    Ok(out.0)
}

/// Print-mesh trio: STL, OBJ, and mesh 3MF. Other mesh codecs stay on [`export`].
pub fn export_print_mesh(mesh: &MeshView<'_>, format: &str) -> Result<Vec<u8>> {
    match format {
        "stl" | "stl_binary" | "obj" => export(mesh, format),
        "3mf" => {
            let report = mesh.inspect()?;
            check(
                report.closed
                    && report.signed_volume_mm3 > 0.
                    && report.degenerate_triangles == 0
                    && report.non_manifold_edges == 0
                    && report.orientation_conflicts == 0,
                "Printing export requires a closed oriented mesh with positive volume.",
            )?;
            crate::package_3mf::export(mesh, &[], false)
        }
        _ => Err(error(
            "Unsupported print mesh format; use stl, stl_binary, obj, or 3mf.",
        )),
    }
}

fn binary_stl(mesh: &MeshView<'_>, unit: &str) -> Result<Vec<u8>> {
    let size = 84 + mesh.indices.len() / 3 * 50;
    check(size <= MAX_BYTES, TOO_LARGE)?;
    let positions: Vec<f64> = mesh.positions.iter().map(|&v| (v as f32) as f64).collect();
    let rounded = MeshView {
        positions: &positions,
        indices: mesh.indices,
        uv: None,
    };
    check(
        rounded.positions.iter().all(|v| v.is_finite()),
        "STL float32 range exceeded.",
    )?;
    check(
        {
            let report = rounded.inspect()?;
            report.closed && report.signed_volume_mm3 > 0.
        },
        "Binary STL precision would collapse triangles; use ASCII STL or 3MF.",
    )?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| error("Export allocation failed."))?;
    bytes.resize(84, 0);
    let header = format!("RushGraph mesh; units: {unit}");
    bytes[..header.len()].copy_from_slice(header.as_bytes());
    bytes[80..84].copy_from_slice(&((mesh.indices.len() / 3) as u32).to_le_bytes());
    for t in mesh.indices.as_chunks::<3>().0 {
        // Declare the normal of the triangle that is actually stored. Near
        // a long thin rim float32 rounding can even reverse an individual
        // triangle without collapsing it or reversing total volume.
        let [u, v, w] = [mesh.point(t[0])?, mesh.point(t[1])?, mesh.point(t[2])?];
        let [a, b, c] = [
            rounded.point(t[0])?,
            rounded.point(t[1])?,
            rounded.point(t[2])?,
        ];
        let original = cross(sub(v, u), sub(w, u));
        let n = cross(sub(b, a), sub(c, a));
        check(
            n.iter().zip(original).map(|(x, y)| x * y).sum::<f64>() > 0.,
            "Binary STL precision would reverse a facet. Use ASCII STL or 3MF.",
        )?;
        let length = norm(n);
        for value in n.map(|v| v / length).into_iter().chain(a).chain(b).chain(c) {
            let f = value as f32;
            check(f.is_finite(), "STL float32 range exceeded.")?;
            bytes.extend_from_slice(&f.to_le_bytes());
        }
        bytes.extend_from_slice(&[0, 0]);
    }
    Ok(bytes)
}

/// Exports a validated `MeshView` to either ASCII PLY (`binary_little_endian == false`)
/// or compact binary little-endian PLY (`binary_little_endian == true`).
pub fn export_ply(mesh: &MeshView<'_>, binary_little_endian: bool) -> Result<Vec<u8>> {
    if !binary_little_endian {
        return export(mesh, "ply");
    }
    admit(mesh)?;
    let report = mesh.inspect()?;
    check(
        report.degenerate_triangles == 0
            && report.non_manifold_edges == 0
            && report.orientation_conflicts == 0,
        "Mesh has invalid or inconsistent topology.",
    )?;
    let v_count = mesh.positions.len() / 3;
    let f_count = mesh.indices.len() / 3;
    let header = format!(
        "ply\nformat binary_little_endian 1.0\ncomment units millimeter\nelement vertex {v_count}\nproperty double x\nproperty double y\nproperty double z\nelement face {f_count}\nproperty list uchar int vertex_indices\nend_header\n"
    );
    let body_size = v_count * 24 + f_count * 13;
    check(header.len() + body_size <= MAX_BYTES, TOO_LARGE)?;
    let mut out = Vec::with_capacity(header.len() + body_size);
    out.extend_from_slice(header.as_bytes());
    for &coord in mesh.positions {
        out.extend_from_slice(&coord.to_le_bytes());
    }
    for tri in mesh.indices.as_chunks::<3>().0 {
        out.push(3u8);
        for &idx in tri {
            out.extend_from_slice(&(idx as i32).to_le_bytes());
        }
    }
    Ok(out)
}

/// Exports a validated `MeshView` to a Wavefront `.obj` string along with a companion `.mtl`
/// material library string defining `material_name` with RGB diffuse color `diffuse_rgb` ($\in [0, 1]^3$).
pub fn export_obj_with_mtl(
    mesh: &MeshView<'_>,
    material_name: &str,
    diffuse_rgb: [f64; 3],
) -> Result<(String, String)> {
    let mat = material_name.trim();
    check(
        !mat.is_empty()
            && mat
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')),
        "Invalid OBJ material name.",
    )?;
    check(
        diffuse_rgb
            .iter()
            .all(|&c| c.is_finite() && (0.0..=1.0).contains(&c)),
        "Diffuse RGB components must be finite and within 0.0..=1.0.",
    )?;
    admit(mesh)?;
    let report = mesh.inspect()?;
    check(
        report.degenerate_triangles == 0
            && report.non_manifold_edges == 0
            && report.orientation_conflicts == 0,
        "Mesh has invalid or inconsistent topology.",
    )?;

    let v_count = mesh.positions.len() / 3;
    let f_count = mesh.indices.len() / 3;
    let est_cap = (64 + mat.len() * 2 + v_count * 36 + f_count * 28).min(MAX_BYTES);
    let mut obj = Output(Vec::with_capacity(est_cap));
    let written = (|| -> fmt::Result {
        writeln!(
            obj,
            "# RushGraph; units: millimeter\nmtllib {mat}.mtl\nusemtl {mat}"
        )?;
        for p in mesh.positions.as_chunks::<3>().0 {
            let [x, y, z] = [Number(p[0]), Number(p[1]), Number(p[2])];
            writeln!(obj, "v {x} {y} {z}")?;
        }
        for t in mesh.indices.as_chunks::<3>().0 {
            writeln!(obj, "f {} {} {}", t[0] + 1, t[1] + 1, t[2] + 1)?;
        }
        Ok(())
    })();
    written.map_err(|_| error("Export exceeds 128 MiB or allocation failed."))?;
    let obj_source = String::from_utf8(obj.0).map_err(|_| error("UTF-8 encoding failed."))?;
    let mut mtl_source = String::with_capacity(140 + mat.len());
    let _ = write!(
        mtl_source,
        "# RushGraph material library\nnewmtl {mat}\nKa 0.1000 0.1000 0.1000\nKd {:.4} {:.4} {:.4}\nKs 0.2000 0.2000 0.2000\nNs 32.0\nd 1.0\nillum 2\n",
        diffuse_rgb[0], diffuse_rgb[1], diffuse_rgb[2]
    );
    Ok((obj_source, mtl_source))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_normals_match_saved_corners_and_local_inversions_are_refused() {
        let mut positions = [
            0., 0., 0., 10., 0., 0., 0., 10., 0., 0., 0., 10., 1000000., 0., 0., 1000001.03, 1.,
            0., 1000002.1, 2.3, 0., 1000000., 0., 1.,
        ];
        let indices = [
            0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3, 4, 6, 5, 4, 5, 7, 5, 6, 7, 6, 4, 7,
        ];
        let view = MeshView::new(&positions, &indices);
        let bytes = export(&view, "stl_binary").unwrap();
        let record = &bytes[84 + 5 * 50..];
        let n = f32::from_le_bytes(record[0..4].try_into().unwrap());
        assert_eq!(n, std::f32::consts::FRAC_1_SQRT_2);
        positions[19] = 2.045;
        let view = MeshView::new(&positions, &indices);
        assert!(view.inspect().unwrap().signed_volume_mm3 > 0.);
        assert!(export(&view, "stl").is_ok());
        assert!(
            export(&view, "stl_binary")
                .unwrap_err()
                .message
                .contains("reverse a facet")
        );
    }

    #[test]
    fn every_unit_scales_the_coordinates_and_names_itself() {
        let positions = [0., 0., 0., 254., 0., 0., 0., 254., 0., 0., 0., 254.];
        let indices = [0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3];
        let view = MeshView::new(&positions, &indices);
        for (code, name, edge) in [
            ("mm", "millimeter", 254.),
            ("cm", "centimeter", 25.4),
            ("m", "meter", 0.254),
            ("in", "inch", 10.),
        ] {
            let unit = FileUnit::parse(code).unwrap();
            for format in ["stl", "stl_binary", "obj", "ply", "off"] {
                let bytes = export_in_unit(&view, format, &[], unit).unwrap();
                let head = String::from_utf8_lossy(&bytes[..bytes.len().min(80)]).into_owned();
                assert_eq!(head.contains(name), format != "off", "{format} {head}");
                let mesh = match format {
                    "ply" => crate::import::ply(&bytes),
                    "obj" => crate::import::obj(&bytes),
                    "off" => crate::import::off(&bytes),
                    _ => crate::import::stl(&bytes),
                }
                .unwrap();
                let longest = mesh.positions.iter().copied().fold(0., f64::max);
                assert!((longest - edge).abs() < edge * 1e-7, "{format} {code} {longest}");
            }
        }
        assert!(FileUnit::parse("ft").is_err());
        assert!(export_in_unit(&view, "amf", &[], FileUnit::Inch).is_err());
        assert!(export_in_unit(&view, "amf", &[], FileUnit::Millimeter).is_ok());
    }

    #[test]
    fn bounded_text_never_appends_past_limit() {
        assert!(TOO_LARGE.contains(&format!("{} MiB", MAX_BYTES >> 20)));
        let mut out = Output(vec![0; MAX_BYTES - 1]);
        assert!(out.write_str("xx").is_err());
        assert_eq!(out.0.len(), MAX_BYTES - 1);
        out.write_str("x").unwrap();
        assert!(out.write_str("x").is_err());
        assert_eq!(out.0.len(), MAX_BYTES);
    }

    #[test]
    fn export_and_import_ply_binary_and_ascii_roundtrip() {
        let positions = [
            0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0,
        ];
        let indices = [0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3];
        let view = MeshView::new(&positions, &indices);

        let bin_bytes = export_ply(&view, true).unwrap();
        let imported_bin = crate::import_ply(&bin_bytes).unwrap();
        assert_eq!(imported_bin.positions, positions);
        assert_eq!(imported_bin.indices, indices);

        let ascii_bytes = export_ply(&view, false).unwrap();
        let imported_ascii = crate::import_ply(&ascii_bytes).unwrap();
        assert_eq!(imported_ascii.positions, positions);
        assert_eq!(imported_ascii.indices, indices);

        let (obj_src, mtl_src) =
            export_obj_with_mtl(&view, " anodized_alu ", [0.25, 0.55, 0.85]).unwrap();
        assert!(obj_src.contains("mtllib anodized_alu.mtl"));
        assert!(obj_src.contains("usemtl anodized_alu"));
        assert!(obj_src.contains("f 1 3 2"));
        assert!(mtl_src.contains("newmtl anodized_alu"));
        assert!(mtl_src.contains("Kd 0.2500 0.5500 0.8500"));
    }
}
