/** This private compile-time flag is provided only by the local candidate
 * plugin. Vite and Vitest can coerce import.meta.env values to strings. */
declare const __OSV_STAGED_CAD_KERNELS__: boolean
export const cadCandidateActive =
  typeof __OSV_STAGED_CAD_KERNELS__ !== 'undefined' && __OSV_STAGED_CAD_KERNELS__ === true
