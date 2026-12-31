/** Only the owning edit knows whether the selection, support or replay failed. */
const changeCarrier = { reason: 'changeCarrier', input: 'face', step: 'reviewCarrier', detail: true } as const
const changeFace = { reason: 'changeFace', input: 'face', step: 'reviewFace', detail: true } as const
const removeFeature = { reason: 'removeFeature', input: 'body', step: 'reviewFeature', detail: true } as const
const staleSelection = { reason: 'staleSelection', input: 'face', step: 'selectDirect', detail: true } as const
const changedHistory = { reason: 'changedHistory', input: 'body', step: 'reopenHistory', detail: true } as const
const historyOrder = { reason: 'historyOrder', input: 'body', step: 'reviewOrder', detail: true } as const

export const directEditErrors = {
  BREP_GEAR_TOOTH_REFUSED: { reason: 'toothEdit', input: 'body', step: 'reviewTooth', detail: true },
  BREP_GEAR_PROFILE_EMBEDDING_UNPROVEN: { reason: 'toothEdit', input: 'body', step: 'reviewTooth', detail: true },
  BREP_PRISM_LIGHTENING_REFUSED: { reason: 'prismLighten', input: 'body', step: 'reviewCells', detail: true },
  BREP_PRISM_FINISH_REFUSED: { reason: 'prismFinish', input: 'body', step: 'reviewBlends', detail: true },
  BREP_ROUND_REFUSED: { reason: 'roundEdit', input: 'face', step: 'reviewRound', detail: true },
  BREP_EULER_UNSUPPORTED: changeFace,
  BREP_EULER_INVALID_OPERATION: changeFace,
  BREP_CARRIER_EDIT_REFUSED: changeCarrier,
  BREP_DEFEATURE_AUDIT_FAILED: removeFeature,
  BREP_DEFEATURE_FILLET_ATOMIC_REFUSED: removeFeature,
  BREP_DEFEATURE_FILLET_AUDIT_FAILED: removeFeature,
  BREP_DEFEATURE_REPORT_CODEC: removeFeature,
  BREP_DEFEATURE_REPORT_INVALID: removeFeature,
  BREP_DEFEATURE_VOLUME_MISMATCH: removeFeature,
  BREP_DELETE_DIVERGENT: changeFace,
  BREP_DELETE_INVALID: changeFace,
  BREP_DELETE_UNSUPPORTED: changeFace,
  BREP_DIRECT_EDIT_AUDIT_REFUSED: removeFeature,
  BREP_DIRECT_HISTORY_INVALID: changedHistory,
  BREP_DIRECT_HISTORY_STALE: changedHistory,
  BREP_DIRECT_SELECTION_STALE: staleSelection,
  BREP_DIRTY_INVALID: removeFeature,
  BREP_FEATURE_GRAPH_INVALID: historyOrder,
  BREP_FEATURE_REBUILD_NAMING: staleSelection,
  BREP_FEATURE_REORDER_CONFLICT: historyOrder,
  BREP_MOVE_INVALID: changeFace,
  BREP_MOVE_UNSUPPORTED: changeFace,
  BREP_OFFSET_INVALID: changeFace,
  BREP_OFFSET_UNSUPPORTED: changeFace,
  BREP_REPLACE_INVALID: changeCarrier,
  BREP_REPLACE_OUT_OF_DOMAIN: changeCarrier,
  BREP_REPLACE_UNSUPPORTED: changeCarrier,
  BREP_SIMPLIFY_CYLINDER_UNSUPPORTED: removeFeature,
  BREP_SIMPLIFY_INVALID: removeFeature,
  BREP_SIMPLIFY_NEIGHBOR_DRIFT: removeFeature,
  BREP_SIMPLIFY_UNKNOWN_FACE: staleSelection,
  BREP_SIMPLIFY_VOLUME_DRIFT: removeFeature,
  BREP_SNAP_INVALID: changeCarrier,
  BREP_SNAP_NO_FIT: changeCarrier,
  BREP_SNAP_UNSUPPORTED: changeCarrier,
  BREP_SUPPRESS_DIVERGENT: removeFeature,
  BREP_SUPPRESS_INVALID: removeFeature,
  BREP_SUPPRESS_UNSUPPORTED: removeFeature,
  BREP_TWEAK_INVALID: changeFace,
  BREP_TWEAK_LIMIT: changeFace,
  BREP_TWEAK_UNSUPPORTED: changeFace,
} as const
export const directEditCodes = Object.keys(directEditErrors) as (keyof typeof directEditErrors)[]
