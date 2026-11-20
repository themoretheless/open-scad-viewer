use super::RootedCircularRim;
use crate::{
    Result, material_chord, material_segment, material_wall_coverage, ray_parity, shell_orientation,
};

#[derive(Debug)]
pub struct CircularRimVolumeAudit {
    pub closed_boundary: bool,
    pub unresolved_trim_faces: Vec<usize>,
    pub embedded: bool,
    pub outward: Option<bool>,
}

#[derive(Debug)]
pub struct CircularRimChordAudit {
    pub length_mm: [f64; 2],
    pub aligned: [Option<bool>; 2],
}

#[derive(Debug)]
pub struct CircularRimWallAudit {
    pub chord: Option<CircularRimChordAudit>,
    pub total_pairs: usize,
    pub inspected_pairs: usize,
    pub normal_excluded_pairs: Vec<[usize; 2]>,
    pub subdivided_pairs_improved: usize,
    pub adaptive_pairs_improved: usize,
    pub tightened_pairs: usize,
    pub zero_lower_bound_pairs: Vec<[usize; 2]>,
    pub limiting_pairs: Vec<[usize; 2]>,
    pub interval_mm: Option<[f64; 2]>,
}

impl CircularRimVolumeAudit {
    pub fn proven(&self) -> bool {
        self.closed_boundary
            && self.unresolved_trim_faces.is_empty()
            && self.embedded
            && self.outward == Some(true)
    }
}

impl RootedCircularRim {
    pub fn audit_wall(
        &self,
        orientation_ray: [[f64; 3]; 2],
        chord_ray: [[f64; 3]; 2],
        max_sine_squared: f64,
        refine_to_mm: Option<f64>,
    ) -> Result<CircularRimWallAudit> {
        if refine_to_mm.is_some_and(|value| !value.is_finite() || value <= 0.) {
            return Err(crate::Error::new(
                "BREP_INVALID_INPUT",
                "Wall refinement target must be finite and positive",
            ));
        }
        let chord = self.audit_material_chord(orientation_ray, chord_ray, max_sine_squared)?;
        let upper = chord
            .as_ref()
            .filter(|chord| chord.aligned == [Some(true); 2])
            .map(|chord| chord.length_mm[1]);
        // Complete support bounds remain conservative for algebraic trims.
        // Numeric trim subdivision is omitted where it cannot represent them.
        let mut coverage = material_wall_coverage::cover_pairs(
            &self.model,
            1e-5,
            1e-8,
            max_sine_squared,
            material_wall_coverage::PairLimits {
                pairs: 10_000,
                plane_controls: 10_000,
                normal_spans: 10_000,
                distance_cells: 0,
                distance_domain_cells: 0,
            },
            upper,
            false,
        )?;
        let normal_excluded_pairs = if upper.is_some() {
            material_wall_coverage::exclude_rooted_zero_pairs(
                &self.model,
                &mut coverage.pairs,
                max_sine_squared,
            )?
        } else {
            Vec::new()
        };
        let subdivided_pairs_improved = if upper.is_some() {
            material_wall_coverage::refine_rooted_zero_pairs(
                &self.model,
                &mut coverage.pairs,
                max_sine_squared,
            )?
        } else {
            0
        };
        let adaptive_pairs_improved = if let Some(upper) = upper {
            material_wall_coverage::adapt_rooted_pairs(
                &self.model,
                &mut coverage.pairs,
                max_sine_squared,
                upper * 0.5,
                1024,
                |face, uv| self.excludes_planar_region(face, uv),
            )?
        } else {
            0
        };
        let tightened_pairs = match (upper, refine_to_mm) {
            (Some(upper), Some(target)) if target > upper * 0.5 => {
                let target = target.min(upper);
                let mut improved = material_wall_coverage::adapt_rooted_pairs(
                    &self.model,
                    &mut coverage.pairs,
                    max_sine_squared,
                    target,
                    1024,
                    |face, uv| self.excludes_planar_region(face, uv),
                )?;
                let remaining = coverage
                    .pairs
                    .iter()
                    .filter(|pair| pair.lower_bound_mm.is_some_and(|lo| lo < target))
                    .count();
                if (1..=4).contains(&remaining) {
                    improved += material_wall_coverage::adapt_rooted_pairs(
                        &self.model,
                        &mut coverage.pairs,
                        max_sine_squared,
                        target,
                        8192,
                        |face, uv| self.excludes_planar_region(face, uv),
                    )?;
                }
                improved
            }
            _ => 0,
        };
        let lower = if coverage.enumeration_complete {
            coverage
                .pairs
                .iter()
                .filter_map(|pair| pair.lower_bound_mm)
                .reduce(f64::min)
        } else {
            Some(0.)
        };
        let interval_mm = lower.zip(upper).map(|(lo, hi)| [lo, hi]);
        if interval_mm.is_some_and(|[lo, hi]| lo > hi) {
            return Err(crate::Error::new(
                "BREP_INVALID_INPUT",
                "Whole-wall coverage contradicts its material witness",
            ));
        }
        Ok(CircularRimWallAudit {
            chord,
            total_pairs: coverage.total_pairs,
            inspected_pairs: coverage.pairs.len(),
            normal_excluded_pairs,
            subdivided_pairs_improved,
            adaptive_pairs_improved,
            tightened_pairs,
            limiting_pairs: coverage
                .pairs
                .iter()
                .filter(|pair| lower.is_some() && pair.lower_bound_mm == lower)
                .map(|pair| pair.faces)
                .collect(),
            zero_lower_bound_pairs: coverage
                .pairs
                .into_iter()
                .filter(|pair| pair.lower_bound_mm == Some(0.))
                .map(|pair| pair.faces)
                .collect(),
            interval_mm,
        })
    }

    /// Arms the interior-chord proof only after this exact rooted model
    /// passes the closed, outward material volume audit.
    pub fn audit_material_chord(
        &self,
        [seed, ray]: [[f64; 3]; 2],
        [origin, direction]: [[f64; 3]; 2],
        max_sine_squared: f64,
    ) -> Result<Option<CircularRimChordAudit>> {
        if !max_sine_squared.is_finite() || !(0. ..1.).contains(&max_sine_squared) {
            return Err(crate::Error::new(
                "BREP_INVALID_INPUT",
                "Normal alignment requires squared-sine tolerance in [0,1)",
            ));
        }
        if !self.audit_volume(seed, ray)?.proven() {
            return Ok(None);
        }
        let tolerance_uv = 1e-8;
        let outside = ray_parity::classify_point(
            &self.model,
            origin,
            &[direction.map(|x| -x), [0., 0., 1.], [1., 0.317, 0.173]],
            tolerance_uv,
            100_000,
            1_000_000,
        )?;
        if outside.parity != Some(false) {
            return Ok(None);
        }
        let mut contacts = material_segment::inspect_boundary_with_outside(
            &self.model,
            origin,
            direction,
            tolerance_uv,
            100_000,
            1_000_000,
            |face, uv| self.excludes_planar_region(face, uv),
        )?;
        let Ok(chord) = material_chord::certify_crossings(&self.model, &mut contacts)? else {
            return Ok(None);
        };
        let mut aligned = [None; 2];
        for (slot, crossing) in aligned.iter_mut().zip(&contacts.contacts) {
            *slot = nurbs_core::normal_alignment::inspect(
                &self.model.faces[crossing.face].surface,
                crossing.uv,
                direction,
                max_sine_squared,
                100,
            )?
            .aligned;
        }
        Ok(Some(CircularRimChordAudit {
            length_mm: chord.length_mm,
            aligned,
        }))
    }

    /// Test the actual rooted shell, including its algebraic planar joins.
    /// The ray supplies orientation only after the boundary is qualified.
    pub fn audit_volume(
        &self,
        point: [f64; 3],
        direction: [f64; 3],
    ) -> Result<CircularRimVolumeAudit> {
        let model = &self.model;
        let topology = model.validate_active_edge_geometry()?;
        let mut result = CircularRimVolumeAudit {
            closed_boundary: false,
            unresolved_trim_faces: Vec::new(),
            embedded: false,
            outward: None,
        };
        let ([body], [shell]) = (model.bodies.as_slice(), model.shells.as_slice()) else {
            return Ok(result);
        };
        if body.outer_shell != 0
            || !body.inner_shells.is_empty()
            || !shell.closed
            || shell.faces.len() != model.faces.len()
            || topology.boundary_edge_count != 0
        {
            return Ok(result);
        }
        let closure = self.audit_closure(1_000_000)?;
        result.closed_boundary = closure.numeric.all_equal && closure.all_rooted_contours_closed;
        if !result.closed_boundary {
            return Ok(result);
        }
        result.unresolved_trim_faces = self.audit_trim_winding(1e-8, 10_000, 100_000, 1_000_000)?;
        if !result.unresolved_trim_faces.is_empty() {
            return Ok(result);
        }
        let contacts = self.audit_embedding()?;
        let faces = model.faces.len();
        result.embedded = contacts.injective_faces == faces
            && contacts.unresolved_pairs.is_empty()
            && contacts.disjoint_pairs + contacts.confined_contacts == faces * (faces - 1) / 2;
        if result.embedded {
            let orientation = shell_orientation::inspect_trimmed(
                model,
                point,
                direction,
                1e-8,
                shell_orientation::RayBudget {
                    max_cells: 100_000,
                    max_domain_cells: 1_000_000,
                    max_spans: 4096,
                },
                10_000,
            )?;
            result.outward = orientation.outward;
        }
        Ok(result)
    }
}
