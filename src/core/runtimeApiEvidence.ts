/** The three names of a runtime record that follow from its bytes and its date. */
export function runtimeApiEvidence<const Sha extends string, const Day extends string>(wasmSha256: Sha, day: Day) {
  const id = `${wasmSha256.slice(0, 12)}-${day}`
  return {
    wasmSha256,
    recordId: `docs/qualification/runtime-provider-${id}.json`,
    corpusVersion: `runtime-direct-api-${id}`,
  }
}
