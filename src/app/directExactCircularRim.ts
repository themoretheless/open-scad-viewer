import type { CircularRimRecipe } from '../kernel/geometry/kernelJobs'

export interface DirectExactCircularRim extends CircularRimRecipe {
  format: 'exact-circular-rim/1'
}

export function isDirectExactCircularRim(value: unknown): value is DirectExactCircularRim {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false
  const rim = value as DirectExactCircularRim
  const topology = rim.source?.topologyIds
  return Object.keys(rim).length === 5 &&
    rim.format === 'exact-circular-rim/1' &&
    Number.isFinite(rim.setback) && rim.setback > 0 &&
    typeof rim.sourceBodyId === 'string' &&
    Array.isArray(topology?.bodies) && topology.bodies.length === 1 &&
    topology.bodies[0] === rim.sourceBodyId &&
    Array.isArray(topology.edges) &&
    Array.isArray(rim.edgeIds) && rim.edgeIds.length > 0 &&
    new Set(rim.edgeIds).size === rim.edgeIds.length &&
    rim.edgeIds.every(id => typeof id === 'string' && topology.edges.includes(id))
}
