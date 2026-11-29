let dispatcher = null

export function installSolidGeometryHost(fn) {
  dispatcher = fn
}

export function dispatchGeometryJson(requestJson) {
  if (!dispatcher) {
    throw new Error('Solid geometry host is not installed')
  }
  return dispatcher(requestJson)
}
