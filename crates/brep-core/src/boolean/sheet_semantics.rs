//! Explicit dispatch of sheet Boolean operations to their retained-sheet kernels.
use crate::boolean_robustness::{BooleanOperandKind, classify_boolean_operand};
use crate::same_surface_uv_boolean::UvBooleanOperation;
use crate::{Model, Result};
use nurbs_core::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetBooleanSemantics {
    /// Retain the negative side of the oriented sheet normal (du × dv,
    /// negated for a reversed face). The sheet must cover the entire cap.
    TrimSolidBySheet,
    /// Regularized two-dimensional intersection of two sheets.
    RegularizedSheetIntersection,
    /// Sew same-carrier sheets into their regularized union; no solid is implied.
    SewnSheetUnion,
    /// Regularized two-dimensional difference of same-carrier sheets.
    RegularizedSheetDifference,
    /// Retain the sheet region inside a convex planar solid.
    TrimSheetBySolid,
    /// Retain the sheet region outside a convex planar solid.
    SubtractSheetBySolid,
}

/// Explicit sheet-operation boundary, never folded implicitly into solid CSG.
/// Certified same-carrier and sheet/solid subsets return retained open sheets;
/// operations without an arrangement/closure proof remain typed refusals.
pub fn boolean_with_sheet_semantics(
    a: &Model,
    b: &Model,
    semantics: SheetBooleanSemantics,
) -> Result<Model> {
    a.validate()?;
    b.validate()?;
    let kinds = [classify_boolean_operand(a)?, classify_boolean_operand(b)?];
    let shape_matches = match semantics {
        SheetBooleanSemantics::TrimSolidBySheet => matches!(
            kinds,
            [BooleanOperandKind::Solid, BooleanOperandKind::Sheet]
                | [BooleanOperandKind::Sheet, BooleanOperandKind::Solid]
        ),
        SheetBooleanSemantics::RegularizedSheetIntersection
        | SheetBooleanSemantics::SewnSheetUnion
        | SheetBooleanSemantics::RegularizedSheetDifference => {
            kinds == [BooleanOperandKind::Sheet, BooleanOperandKind::Sheet]
        }
        SheetBooleanSemantics::TrimSheetBySolid | SheetBooleanSemantics::SubtractSheetBySolid => {
            kinds == [BooleanOperandKind::Sheet, BooleanOperandKind::Solid]
        }
    };
    if !shape_matches {
        return Err(Error::new(
            "BREP_SHEET_BOOLEAN_OPERAND_MISMATCH",
            "Operand dimensions do not match the requested sheet Boolean semantics",
        ));
    }
    match semantics {
        SheetBooleanSemantics::RegularizedSheetIntersection => {
            crate::sheet_boolean::same_carrier_sheets(a, b, UvBooleanOperation::Intersection)
        }
        SheetBooleanSemantics::SewnSheetUnion => {
            crate::sheet_boolean::same_carrier_sheets(a, b, UvBooleanOperation::Union)
        }
        SheetBooleanSemantics::RegularizedSheetDifference => {
            crate::sheet_boolean::same_carrier_sheets(a, b, UvBooleanOperation::Difference)
        }
        SheetBooleanSemantics::TrimSheetBySolid => {
            Ok(crate::sheet_boolean::split_sheet_by_solid(a, b)?.inside)
        }
        SheetBooleanSemantics::SubtractSheetBySolid => {
            Ok(crate::sheet_boolean::split_sheet_by_solid(a, b)?.outside)
        }
        SheetBooleanSemantics::TrimSolidBySheet => {
            let (solid, sheet) = if kinds[0] == BooleanOperandKind::Solid {
                (a, b)
            } else {
                (b, a)
            };
            crate::sheet_boolean::trim_solid_by_sheet(solid, sheet)
        }
    }
}
