import { type GeometryExecutionDescriptor } from '../core/geometryExecution'

export class GeometryEngineUnavailableError extends Error {
  constructor(
    readonly execution: GeometryExecutionDescriptor,
    readonly reason: string,
    readonly availabilityCause: GeometryEngineAvailabilityCause = 'not-deployed',
  ) {
    super(`Geometry engine ${execution.engineClass} is unavailable: ${reason}`)
    this.name = 'GeometryEngineUnavailableError'
  }
}

export type GeometryEngineAvailabilityCause =
  'not-deployed' | 'provider-missing' | 'readiness-timeout' | 'readiness-failed' | 'revoked' | 'quarantined'

export class GeometryCapabilityUnavailableError extends Error {
  constructor(
    readonly execution: GeometryExecutionDescriptor,
    readonly missingCapabilities: string[],
  ) {
    super(
      `Geometry engine ${execution.engineClass} does not provide required capabilities: ${missingCapabilities.join(', ')}`,
    )
    this.name = 'GeometryCapabilityUnavailableError'
  }
}

export class GeometryProviderContractError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'GeometryProviderContractError'
  }
}
