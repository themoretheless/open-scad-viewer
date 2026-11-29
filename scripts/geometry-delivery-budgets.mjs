import profiles231 from './geometry-delivery-profiles/profiles-231.mjs'
import profiles230 from './geometry-delivery-profiles/profiles-230.mjs'
import profiles229 from './geometry-delivery-profiles/profiles-229.mjs'
import profiles228 from './geometry-delivery-profiles/profiles-228.mjs'
import profiles227 from './geometry-delivery-profiles/profiles-227.mjs'
import profiles6 from './geometry-delivery-profiles/profiles-6-54.mjs'
import profiles55 from './geometry-delivery-profiles/profiles-55-102.mjs'
import profiles103 from './geometry-delivery-profiles/profiles-103-150.mjs'
import profiles151 from './geometry-delivery-profiles/profiles-151-198.mjs'
import profiles199 from './geometry-delivery-profiles/profiles-199-226.mjs'

// Packaging policy, not geometry tolerances, proof work, memory or WASM limits.
// A new artifact cannot inherit a larger budget without a reviewed exact pin.
const profiles = Object.freeze({
  // Post-merge loft kernel: raw 19,169,612 bytes; packed JS 6,844,734 bytes.
  '8fd1d445d233c420c6d97467eb9e70488d8536217a3a754451a355c99103101f':Object.freeze({
    version:37,geometryChunkBytes:6_850_000,totalAssetBytes:13_010_000,rawGeometryBytes:19_170_000,
    namedJsChunkBytes:Object.freeze({
      index:265_300,DirectModeler:498_800,geometryBuildEngine:313_300,wasmStreaming:185_800,
    }),
    exactJsChunkBytes:Object.freeze({'assets/DijHYkRD.js':111_400}),
  }),
  dc7e7ae783ff583e464220a4f332dba11db506d5e722be998b37ff607b572f94: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 232,
    geometryChunkBytes: 8_147_000,
    exactJsChunkBytes: Object.freeze({
      'assets/B7QF0V8X.js': 203_600,
      'assets/Bxavqrj3.js': 146_100,
      'assets/D6NGPqJT.js': 120_900,
      'assets/Dez50fRA.js': 119_200,
      'assets/BYXFQJe9.js': 115_000,
      'assets/sEPyf2cD.js': 226_300,
      'assets/mainSolid.worker-lzqE9SBr.js': 267_500,
    }),
  }),
  ...profiles231,
  ...profiles230,
  ...profiles229,
  ...profiles228,
  ...profiles227,
  ...profiles6,
  ...profiles55,
  ...profiles103,
  ...profiles151,
  ...profiles199,
})

export function selectGeometryDeliveryBudget(wasmSha256) {
  if (typeof wasmSha256 !== 'string' || !Object.hasOwn(profiles, wasmSha256))
    throw new Error('Geometry artifact has no reviewed delivery budget profile')
  return profiles[wasmSha256]
}
