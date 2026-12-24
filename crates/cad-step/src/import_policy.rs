//! STEP and IGES import entry points that apply the kernel import policy after parsing.
use brep_core::import_policy::{ImportBudget, ImportOutcome, ImportPolicy, ImportResult, apply_import_policy};

/// STEP of any retained protocol (AP203, AP214, AP242) with analytic, B-spline and
/// rational carriers. The versioned `import_step_v*` entry points stay as they are.
pub fn import_step_with_policy(
    text: &str,
    policy: ImportPolicy,
    budget: ImportBudget,
) -> ImportResult<ImportOutcome> {
    use crate::step_interchange_v3::{import_step_geometry, import_step_v3};
    let model = match import_step_geometry(text) {
        Ok(import) => import.model,
        // Files of our `/3` writer select no product, which the general reader requires.
        Err(error) => import_step_v3(text).map_err(|_| error)?.0,
    };
    apply_import_policy(model, policy, budget)
}

/// Additive IGES facade using the same post-parse routing as STEP.
pub fn import_iges_v2_with_policy(
    text: &str,
    policy: ImportPolicy,
    budget: ImportBudget,
) -> ImportResult<ImportOutcome> {
    let (model, _, _) = crate::iges_interchange_v2::import_iges_v2(text)?;
    apply_import_policy(model, policy, budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_exports_with_curved_faces_pass_the_policy() {
        let tool = brep_core::cuboid([1., -5., -1.], [6., 5., 12.]).unwrap();
        let cylinder = brep_core::cylinder(3., 10.).unwrap();
        let cut = brep_core::boolean(&cylinder, &tool, "difference").unwrap();
        for model in [cylinder, cut] {
            let (text, _, _) = crate::export_step_v9(&model).unwrap();
            let outcome =
                import_step_with_policy(&text, ImportPolicy::Strict, ImportBudget::default())
                    .unwrap();
            assert_eq!(outcome.model.faces.len(), model.faces.len());
            assert!(outcome.defects.defects.is_empty());
        }
    }

    #[test]
    fn clean_step_file_passes_every_policy() {
        let model = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
        let (text, _, _) = crate::export_step_v3(&model).unwrap();
        assert_eq!(ImportPolicy::default(), ImportPolicy::RepairWithReport);
        for policy in [
            ImportPolicy::Strict,
            ImportPolicy::RepairWithReport,
            ImportPolicy::BestEffort,
        ] {
            let outcome = import_step_with_policy(&text, policy, ImportBudget::default()).unwrap();
            assert_eq!(outcome.policy, policy);
            assert!(outcome.defects.complete);
            assert!(outcome.defects.defects.is_empty());
            assert!(outcome.repair.is_none());
            outcome.model.validate().unwrap();
        }
    }
}
