//! Bridge operations of the `mesh` family.
use crate::*;

const OPS: &[&str] = &[
    "mesh_picking",
    "mesh_export_file",
    "mesh_to_nurbs_brep",
    "mesh_to_sdf",
    "mesh_to_subdivision",
    "mesh_to_cage",
    "mesh_to_nurbs",
    "mesh_spatial_lattice",
    "mesh_shell_adaptive",
    "mesh_shell_sampled",
    "mesh_boolean",
    "mesh_section",
    "mesh_svg_contours",
    "mesh_display_inspect",
    "mesh_hit_point",
    "mesh_hit_normal",
    "mesh_measure",
    "mesh_editor",
    "mesh_tool",
    "mesh_world_area",
    "mesh_inspect",
    "mesh_regions",
    "mesh_build_surfaces",
    "mesh_thicken",
    "mesh_transform",
    "mesh_boundary_loops",
    "mesh_boundary_curves",
    "mesh_export_stl",
    "mesh_export_format",
    "mesh_export_3mf_model",
    "mesh_export_3mf",
];

pub(crate) fn route(v: Value) -> Routed {
    if !OPS.contains(&v["op"].as_str().unwrap_or("")) {
        return Routed::Unhandled(v);
    }
    Routed::Handled(handle(v))
}

/// One colour per triangle for an export, or none.
fn colors(v: &Value) -> Result<Vec<u32>> {
    if v["colors"].is_null() {
        return Ok(Vec::new());
    }
    field(v, "colors")
}

fn handle(v: Value) -> Result<Value> {
    match v["op"].as_str().unwrap_or("") {
        "mesh_picking" => mesh_picking::dispatch(v),
        "mesh_export_file" => mesh_export_file::dispatch(v),
        "mesh_to_cage" => subdivision_body::from_mesh(&v),
        "mesh_to_nurbs_brep" => encode(reconstruction::nurbs_brep_from_mesh(&field(&v, "mesh")?)?),
        "mesh_to_sdf" => encode(sdf_core::Field::from_triangles(
            triangles_from_mesh(&reconstruction::valid_source(&field(&v, "mesh")?, 4096)?),
            field(&v, "signed")?,
        )?),
        "mesh_to_subdivision" => encode(reconstruction::mesh_to_subdivision(
            &field(&v, "mesh")?,
            field(&v, "iterations")?,
        )?),
        "mesh_to_nurbs" => encode(reconstruction::nurbs_from_mesh(
            &field(&v, "mesh")?,
            field(&v, "mode")?,
            field(&v, "maxDeviationMm")?,
        )?),
        "mesh_spatial_lattice" => encode(mesh_shell::lattice(
            &field(&v, "mesh")?,
            field(&v, "nodes")?,
            field(&v, "edges")?,
            field(&v, "radius")?,
            field(&v, "step")?,
            mesh_shell::ShellStyle {
                skin: field(&v, "skin")?,
                organic: field(&v, "organic")?,
                open_top: field(&v, "openTop")?,
                wall_depth: v.get("wallDepth").and_then(|x| x.as_f64()).unwrap_or(0.),
                keep_core: v.get("keepCore").and_then(|x| x.as_bool()).unwrap_or(false),
            },
        )?),
        "mesh_shell_adaptive" => encode(mesh_shell::shell_options(
            &field(&v, "mesh")?,
            &field::<Vec<usize>>(&v, "openings")?,
            field(&v, "thickness")?,
            field(&v, "step")?,
            true,
        )?),
        "mesh_shell_sampled" => encode(mesh_shell::shell(
            &field(&v, "mesh")?,
            &field::<Vec<usize>>(&v, "openings")?,
            field(&v, "thickness")?,
            field(&v, "step")?,
        )?),
        "mesh_boolean" => encode(polygon_core::solid::boolean::boolean(
            &field::<Mesh>(&v, "a")?,
            &field::<Mesh>(&v, "b")?,
            field(&v, "operation")?,
            &match v.get("options") {
                Some(options) => {
                    value_codec::from_value(options.clone()).map_err(|e| input(e.to_string()))?
                }
                None => polygon_core::solid::boolean::Options::default(),
            },
        )?),
        // Mesh sections, planned toolpaths and validated G-code previews.
        "mesh_svg_contours" => super::mesh_svg::contours(&v),
        "mesh_section" => {
            let mesh: Mesh = field(&v, "mesh")?;
            let z_mm: f64 = field(&v, "z")?;
            let section = mesh_section::MeshSectionIndex::new(&mesh.view())
                .map_err(legacy_mesh_error)?
                .section(z_mm)
                .map_err(legacy_mesh_error)?;
            Ok(json!({
                "z_mm": section.z_mm,
                "candidateTriangles": section.candidate_triangles,
                "contours": section.contours.iter().map(|contour| json!({
                    "points": contour.points,
                    "sourceTriangles": contour.source_triangles,
                })).collect::<Vec<_>>(),
            }))
        }
        "mesh_display_inspect" | "mesh_hit_point" | "mesh_hit_normal" | "mesh_measure" => {
            mesh_display::dispatch(v)
        }
        "mesh_editor" => mesh_editor::dispatch(v),
        "mesh_tool" => mesh_tools::dispatch(v),
        "mesh_world_area" => {
            let state: [f64; 2] = field(&v, "state")?;
            let mut area = mesh_topology::measure::SurfaceArea {
                sum: state[0],
                correction: state[1],
            };
            area.add_triangles(&field::<Vec<f64>>(&v, "points")?, field(&v, "matrix")?)?;
            encode([area.sum, area.correction])
        }
        "mesh_inspect" => encode(field::<Mesh>(&v, "mesh")?.inspect()?),
        "mesh_regions" => super::mesh_regions::dispatch(&v),
        "mesh_build_surfaces" => print_geometry::dispatch(v),
        "mesh_thicken" => encode(field::<Mesh>(&v, "mesh")?.thicken(field(&v, "vector")?)?),
        "mesh_transform" => {
            let mesh = field::<Mesh>(&v, "mesh")?.transform(field(&v, "matrix")?)?;
            let report = mesh.inspect()?;
            encode(BuiltMesh { mesh, report })
        }
        "mesh_boundary_loops" => encode(field::<Mesh>(&v, "mesh")?.boundary_loops()?),
        "mesh_boundary_curves" => encode(boundary_curves(&field(&v, "mesh")?)?),
        "mesh_export_stl" => encode(field::<Mesh>(&v, "mesh")?.export_stl()?),
        "mesh_export_format" => {
            let bytes = polygon_core::mesh_export::export_in_unit(
                &field(&v, "mesh")?,
                &field::<String>(&v, "format")?,
                &colors(&v)?,
                v["unit"].as_str().unwrap_or("mm"),
            )?;
            encode(mesh_analysis::store(
                mesh_analysis::AnalysisBuffers::Bytes { bytes },
            ))
        }
        "mesh_export_3mf_model" => {
            let bytes = polygon_core::model_3mf::export(
                &field(&v, "mesh")?,
                &field::<Vec<Mesh>>(&v, "parts")?,
            )?;
            encode(mesh_analysis::store(
                mesh_analysis::AnalysisBuffers::Bytes { bytes },
            ))
        }
        "mesh_export_3mf" => {
            let bytes = polygon_core::package_3mf::export(
                &field(&v, "mesh")?,
                &field::<Vec<Mesh>>(&v, "parts")?,
                &colors(&v)?,
                field(&v, "compressed")?,
            )?;
            encode(mesh_analysis::store(
                mesh_analysis::AnalysisBuffers::Bytes { bytes },
            ))
        }
        _ => unreachable!("route admits only OPS"),
    }
}
