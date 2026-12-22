let dispatcher = null
let lastRefusal = null

export function installSolidGeometryHost(fn) {
  dispatcher = fn
}

export function dispatchGeometryJson(requestJson) {
  if (!dispatcher) {
    throw new Error('Solid geometry host is not installed')
  }
  try {
    return dispatcher(requestJson)
  } catch (error) {
    lastRefusal = error
    throw error
  }
}

/**
 * Run a Forma Solid action. The module passes a refusal of the geometry kernel on as text only,
 * so the original error, with its code and the edges it names, is thrown in its place.
 */
export function withKernelRefusals(action) {
  lastRefusal = null
  try {
    return action()
  } catch (error) {
    throw lastRefusal?.message !== undefined && lastRefusal.message === error?.message ? lastRefusal : error
  } finally {
    lastRefusal = null
  }
}
