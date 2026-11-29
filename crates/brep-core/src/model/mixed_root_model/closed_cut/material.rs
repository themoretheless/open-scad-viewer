//! Material selection for a whole UV cell in one exact finite cut piece.
use super::*;
use crate::closed_solid::{
    self, BooleanFaceBoxLimits, BooleanMaterialOp, BooleanSourceSide, QualifiedBooleanFaceBox,
};
#[derive(Clone, Copy, Debug, Default)]
pub struct CutMaterialLimits {
    pub region: CutRectangleLimits,
    pub boolean: BooleanFaceBoxLimits,
}
pub struct QualifiedCutMaterialRectangle {
    region: CutRectangleReport,
    material: QualifiedBooleanFaceBox,
    piece_face: usize,
}
impl QualifiedCutMaterialRectangle {
    pub fn region(&self) -> &CutRectangleReport {
        &self.region
    }
    pub fn boolean_material(&self) -> &QualifiedBooleanFaceBox {
        &self.material
    }
    pub fn piece_face(&self) -> usize {
        self.piece_face
    }
    pub fn retain(&self) -> bool {
        self.material.retain()
    }
    pub fn reverse_material_normal(&self) -> bool {
        self.material.reverse_material_normal()
    }
    pub fn reverify(&self) -> Result<()> {
        self.region.reverify()?;
        self.material.reverify()
    }
}
impl ClosedCutCandidate {
    /// Both original finite-region membership and other-body material are
    /// proved for every source point of the rectangle, not for its midpoint.
    pub fn qualify_boolean_rectangle(
        &self,
        other: &closed_solid::QualifiedClosedSolid,
        operation: BooleanMaterialOp,
        source_side: BooleanSourceSide,
        rectangle: [[f64; 2]; 2],
        directions: &[[f64; 3]],
        limits: CutMaterialLimits,
    ) -> Result<QualifiedCutMaterialRectangle> {
        let region = self.classify_rectangle(rectangle, limits.region)?;
        let piece_face = match (region.inside_piece(), region.outside_piece()) {
            (Location::Inside, Location::Outside) => self.inside,
            (Location::Outside, Location::Inside) => self.face,
            _ => {
                return Err(unproved(
                    "Boolean rectangle has no uniquely proved finite cut piece",
                ));
            }
        };
        let (a, b) = match source_side {
            BooleanSourceSide::First => (&self.source, other),
            BooleanSourceSide::Second => (other, &self.source),
        };
        let material = closed_solid::qualify_boolean_face_box(
            closed_solid::BooleanFace {
                solids: [a, b],
                operation,
                side: source_side,
                face: self.face,
            },
            rectangle,
            directions,
            limits.boolean,
        )?;
        Ok(QualifiedCutMaterialRectangle {
            region,
            material,
            piece_face,
        })
    }
}

/// Whole-cell evidence on an original face bounded by a mixed SS contour.
pub struct QualifiedMixedContourRectangle {
    winding: ss::QualifiedOriginalSsWinding,
    material: QualifiedBooleanFaceBox,
}

impl QualifiedMixedContourRectangle {
    pub fn material(&self) -> &QualifiedBooleanFaceBox { &self.material }
    pub fn reverify(&self) -> Result<()> {
        self.winding.reverify()?;
        self.material.reverify()
    }
}

pub fn qualify_mixed_contour_boolean_rectangle(
    query: closed_solid::BooleanFace<'_>, contour: &ss::OriginalSsRootWire,
    supports: &[usize], rectangle: [[f64;2];2], directions: &[[f64;3]],
    winding_limits: ss::OriginalSsWindingLimits, material_limits: BooleanFaceBoxLimits,
) -> Result<QualifiedMixedContourRectangle> {
    let owner = match query.side {
        BooleanSourceSide::First => query.solids[0],
        BooleanSourceSide::Second => query.solids[1],
    };
    let face=owner.model().faces.get(query.face).ok_or_else(||unproved("Missing source face"))?;
    if contour.edges().is_empty() || contour.edges().len()!=supports.len() {
        return Err(unproved("Missing mixed contour supports"));
    }
    for (edge,&slot) in contour.edges().iter().zip(supports) {
        let source=edge.curve().source();
        if [source.first(),source.second()].get(slot).copied()!=Some(&face.surface) {
            return Err(unproved("Mixed contour support differs from the selected face"));
        }
    }
    let winding=contour.mixed_winding_box(supports,rectangle,winding_limits)?;
    if !matches!(winding.winding(), -1 | 1) {
        return Err(unproved("Rectangle is outside the mixed contour"));
    }
    let material=closed_solid::qualify_boolean_face_box(query,rectangle,directions,material_limits)?;
    Ok(QualifiedMixedContourRectangle { winding,material })
}
