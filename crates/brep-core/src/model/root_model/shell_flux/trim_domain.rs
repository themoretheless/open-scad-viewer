use super::*;

pub(super) fn flux_trim_domain(
    source: &Arc<RootBrep>,
    charts: Option<&QualifiedRootShellCharts>,
    face_index: usize,
    limits: RootShellFluxLimits,
) -> Result<(RootShellTrimDomain, [[f64; 2]; 2])> {
    let face = &source.topology().faces[face_index];
    let surface = &face.surface;
    let path_limits = ss::OriginalSsPathLimits {
        max_segments: limits.winding.max_segments,
        geometry: limits.winding.geometry,
        ..Default::default()
    };
    let pair = if let Some(charts) = charts {
        let domain = match charts.trim_domain(face_index) {
            RootShellTrimDomain::Lifted(_) => {
                RootShellTrimDomain::Lifted(Arc::new(QualifiedRootPeriodicFace::qualify(
                    source.clone(),
                    face_index,
                    limits.winding,
                )?))
            }
            RootShellTrimDomain::Quotient { .. } => RootShellTrimDomain::Quotient {
                source: source.clone(),
                face: face_index,
                limits: path_limits,
            },
        };
        (domain, charts.face_bounds(face_index))
    } else {
        match QualifiedRootPeriodicFace::qualify(source.clone(), face_index, limits.winding)
        {
            Ok(domain) => (
                RootShellTrimDomain::Lifted(Arc::new(domain)),
                winding::lifted_loop_bounds(
                    source,
                    face_index,
                    face.outer,
                    &mut limits.winding.geometry.clone(),
                )?,
            ),
            Err(_) if surface.periodic_u != surface.periodic_v => (
                RootShellTrimDomain::Quotient {
                    source: source.clone(),
                    face: face_index,
                    limits: path_limits,
                },
                periodic_material::periodic_face_cover_root(
                    source,
                    face_index,
                    limits.winding.geometry,
                )?,
            ),
            Err(error) => return Err(error),
        }
    };
    Ok(pair)
}
