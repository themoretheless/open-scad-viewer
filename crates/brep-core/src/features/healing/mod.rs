//! Compound healing pipelines with typed stage evidence.
#[cfg(feature = "codec")]
pub mod canonical_cast;
#[cfg(feature = "codec")]
pub mod edge_fix;
#[cfg(feature = "codec")]
pub mod edge_sew;
mod edge_join;
pub use edge_join::{insert_edge_vertex, remove_edge_vertex};
#[cfg(feature = "codec")]
pub mod edge_split;
#[cfg(feature = "codec")]
pub mod surface_extension;
#[cfg(feature = "codec")]
pub mod tolerant_sew;

#[cfg(feature = "codec")]
pub use canonical_cast::{CanonicalCastBudget, cast_canonical_surfaces};
#[cfg(feature = "codec")]
pub use edge_fix::{
    EdgeFixBudget, EdgeSplitRequest, SewnChain, fix_edges, fix_edges_with_sewing,
    fix_edges_with_splits, free_edges, sew_edge_chain, sew_free_edges, split_edge,
    verify_sewn_chain,
};
#[cfg(feature = "codec")]
pub use surface_extension::{SurfaceExtensionBudget, extend_surface_seams};
#[cfg(feature = "codec")]
pub use tolerant_sew::{SewingBudget, sew_tolerant};
