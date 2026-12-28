//! Retry existing Boolean proofs after source-exact artificial seam removal.
//! This never promotes a numerical candidate or a new SS family to authority.
use super::*;
use crate::minkowski3d::curved::{self, SameCarrierMergeCertificate};
#[derive(Clone, Debug, PartialEq)]
pub struct SeamNormalizedBooleanCertificate {
    pub version: u32,
    pub sources: [String; 2],
    pub operation: String,
    pub depth: u8,
    /// Each entry binds its immediate input/output: no source change is hidden.
    pub merges: [Vec<SameCarrierMergeCertificate>; 2],
    pub result: String,
}
#[derive(Clone, Debug)]
pub struct CertifiedSeamNormalizedBoolean {
    model: Model,
    certificate: SeamNormalizedBooleanCertificate,
}
impl CertifiedSeamNormalizedBoolean {
    pub fn model(&self) -> &Model {
        &self.model
    }
    pub fn certificate(&self) -> &SeamNormalizedBooleanCertificate {
        &self.certificate
    }
    pub fn into_model(self) -> Model {
        self.model
    }
}
pub(super) fn refusal(code: &str) -> bool {
    super::boolean::proof_refusal(code) || code.ends_with("_UNPROVEN")
}
pub(super) fn normalize(
    source: &Model,
    depth: u8,
) -> Result<(Model, Vec<SameCarrierMergeCertificate>)> {
    if source.faces.len() > 64 {
        return Err(Error::new(
            "BREP_SEAM_BOOLEAN_REFUSED",
            "Bounded seam normalization requires at most 64 source faces",
        ));
    }
    // The proof composes every trimmed surface with its boundary curves in exact
    // numbers. With fitted curves that takes minutes, and no clock stops it.
    let heavy = source.faces.iter().any(|face| {
        let curves = std::iter::once(&face.outer)
            .chain(&face.holes)
            .flat_map(|w| &source.loops[*w].coedges)
            .map(|c| &c.pcurve);
        let own = face.surface.degree_u + face.surface.degree_v;
        // Bent trims with long numbers cost the most: every product doubles them.
        let long = |p: &f64| (p * f64::from(1 << 24)).fract() != 0.;
        curves.clone().any(|c| own * c.degree > 8)
            || own > 2
                && (curves.filter(|c| c.degree > 1))
                    .any(|c| c.control_points.iter().flatten().any(long))
    });
    if heavy {
        return Err(Error::new(
            "BREP_SEAM_BOOLEAN_REFUSED",
            "Seam normalization takes surfaces and boundary curves of low degree",
        ));
    }
    let mut model = source.clone();
    let mut merges = Vec::new();
    loop {
        let mut attempted = BTreeSet::new();
        let mut next = None;
        for face in 0..model.faces.len() {
            if attempted.contains(&face) {
                continue;
            }
            let group = curved::bounded_component(&model, face)?;
            attempted.extend(group.iter().copied());
            if group.len() < 2 {
                continue;
            }
            match curved::certify_bounded_same_carrier_merge(&model, &group, depth) {
                Ok(merge) => {
                    merges.push(merge.certificate().exact.clone());
                    next = Some(merge.into_model());
                    break;
                }
                Err(e) if refusal(e.code) => {}
                Err(e) => return Err(e),
            }
        }
        let Some(next) = next else {
            return Ok((model, merges));
        };
        if merges.len() == 8 {
            return Err(Error::new(
                "BREP_RESOURCE_LIMIT",
                "Same-carrier Boolean exceeds eight merge steps per operand",
            ));
        }
        model = next;
    }
}
/// Source equivalence is proved by whole-carrier/UV identities and exact
/// winding-chain cancellation, including holes. The normalized operands still
/// require an independently admitted EXISTING Boolean path. Different carriers,
/// unresolved SS components, or an unproved retained-region result still refuse.
/// Replay reconstructs the entire chain and the downstream standard operation.
pub fn certify_seam_normalized_boolean(
    a: &Model,
    b: &Model,
    operation: &str,
    depth: u8,
) -> Result<CertifiedSeamNormalizedBoolean> {
    a.validate()?;
    b.validate()?;
    if depth > 3 || !matches!(operation, "union" | "intersection" | "difference" | "xor") {
        return Err(Error::new(
            "BREP_SEAM_BOOLEAN_REFUSED",
            "Need a supported operation and bounded source depth",
        ));
    }
    let (na, ma) = normalize(a, depth)?;
    let (nb, mb) = normalize(b, depth)?;
    if ma.is_empty() && mb.is_empty() {
        return Err(Error::new(
            "BREP_SEAM_BOOLEAN_REFUSED",
            "No exact artificial seam was removed",
        ));
    }
    // False prevents recursive seam retries. Every successful path still runs
    // its usual geometry/material gates on the proved-equivalent full Models.
    let model = super::boolean::boolean_impl(&na, &nb, operation, false)?;
    // Same optional coplanar cleanup as the standard boolean(), so a certified
    // seam-normalized result keeps standard-operation authority.
    let mut model = match super::coincident_faces::merge_coplanar_faces(&model) {
        Ok((merged, _)) => merged,
        Err(_) => model,
    };
    model.inherit_topology_ids(&[&na, &nb]);
    model.refresh_change_set(&[a, b]);
    model.validate()?;
    let certificate = SeamNormalizedBooleanCertificate {
        version: 1,
        sources: [curved::seam_model_id(a)?, curved::seam_model_id(b)?],
        operation: operation.into(),
        depth,
        merges: [ma, mb],
        result: curved::seam_model_id(&model)?,
    };
    Ok(CertifiedSeamNormalizedBoolean { model, certificate })
}
pub fn verify_seam_normalized_boolean(
    a: &Model,
    b: &Model,
    result: &Model,
    cert: &SeamNormalizedBooleanCertificate,
) -> Result<()> {
    if cert.version != 1 {
        return Err(Error::new(
            "BREP_SEAM_BOOLEAN_REFUSED",
            "Seam Boolean certificate version mismatch",
        ));
    }
    let fresh = certify_seam_normalized_boolean(a, b, &cert.operation, cert.depth)?;
    if fresh.model != *result || fresh.certificate != *cert {
        return Err(Error::new(
            "BREP_SEAM_BOOLEAN_REFUSED",
            "Seam Boolean source, material operation, proof chain or result changed",
        ));
    }
    Ok(())
}
pub(super) fn try_seam_normalized_boolean(
    a: &Model,
    b: &Model,
    operation: &str,
) -> Result<Option<Model>> {
    match certify_seam_normalized_boolean(a, b, operation, 0) {
        Ok(r) => Ok(Some(r.into_model())),
        Err(e) if refusal(e.code) => Ok(None),
        Err(e) => Err(e),
    }
}
