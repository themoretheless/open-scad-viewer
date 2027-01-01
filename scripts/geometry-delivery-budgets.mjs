import profiles232 from './geometry-delivery-profiles/profiles-232.mjs'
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
  '8fd1d445d233c420c6d97467eb9e70488d8536217a3a754451a355c99103101f': Object.freeze({
    version: 37,
    geometryChunkBytes: 6_850_000,
    totalAssetBytes: 13_010_000,
    rawGeometryBytes: 19_170_000,
    namedJsChunkBytes: Object.freeze({
      index: 265_300,
      DirectModeler: 498_800,
      geometryBuildEngine: 313_300,
      wasmStreaming: 185_800,
    }),
    exactJsChunkBytes: Object.freeze({ 'assets/DijHYkRD.js': 111_400 }),
  }),
  ...profiles232,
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
  ab072420b634412ea42130f4e2ab5460da949908a16926876a01edd5a058311b: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 233,
    geometryChunkBytes: 8_145_000,
    totalAssetBytes: 16_650_000,
    exactJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.exactJsChunkBytes,
      'assets/BIOnxOhs.js': 119_200,
      'assets/BVgfXLSW.js': 146_100,
      'assets/BbVOIfvs.js': 115_000,
      'assets/BqtIVh3i.js': 226_300,
      'assets/Bxavqrj3.js': 145_800,
      'assets/CEqUL1ck.js': 226_300,
      'assets/C_Yo2JNK.js': 115_000,
      'assets/CdXD1-4Z.js': 119_200,
      'assets/CkOXpwrJ.js': 115_000,
      'assets/Cqls1sek.js': 119_200,
      'assets/Cy8LCjrn.js': 151_300,
      'assets/DC1-ySI1.js': 203_600,
      'assets/DL7gY5Mb.js': 115_000,
      'assets/DPe6df_L.js': 227_700,
      'assets/DgWAIx5K.js': 120_300,
      'assets/Dj6XqbQO.js': 226_300,
      'assets/DtB7H7Os.js': 151_300,
      'assets/UppF5hJG.js': 120_600,
      'assets/aMxz46vl.js': 203_600,
      'assets/crs7boEq.js': 120_600,
      'assets/geometryBuildEngine-B9ymJKQG.js': 494_000,
      'assets/geometryBuildEngine-Bd1IL9v4.js': 494_000,
      'assets/geometryBuildEngine-D8VU_pSm.js': 502_400,
      'assets/geometryBuildEngine-DQgAE6de.js': 524_500,
      'assets/geometryBuildEngine-UvQVwM77.js': 494_000,
      'assets/mainSolid.worker-BWXqplXn.js': 119_600,
      'assets/mainSolid.worker-CVDl0vdA.js': 119_600,
      'assets/mainSolid.worker-CmSZMX_O.js': 119_600,
      'assets/mainSolid.worker-qmi3M90u.js': 119_600,
    }),
  }),
  // Runtime v218, built without IR outlining under the 24 MiB raw limit: raw
  // 23,936,579 bytes; packed JS 8,504,336 bytes with the operand filter.
  '691ae5b9cece98a5e10bee2dce4aa0ea3adecee960d475ec95569f72af4bb8b8': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 234,
    geometryChunkBytes: 8_510_000,
    totalAssetBytes: 16_890_000,
    rawGeometryBytes: 23_940_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v226: raw 24,133,013 bytes; assembly trees, group frames and occurrence colours of STEP.
  '209522d2733699c253b6899fa0136d91f781002da31e16bf87867e7c7378ca10': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 242,
    geometryChunkBytes: 8_580_000,
    totalAssetBytes: 17_055_000,
    rawGeometryBytes: 24_135_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v271: raw 25,163,978 bytes; smooth exact bodies from a mesh cage, loose STEP files
  // Raised over v270: geometry chunk +120,000 and total +130,000: the build is 18,909,496 bytes.
  // The kernel is at its raw limit, and the denser code packs worse.
  '5edf8f18b4a84aae73dd9ea7d142f805b98e93cd3a67f7ffc1ce18e8b6e02ea9': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 287,
    geometryChunkBytes: 9_880_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS. The closed body, texture and metrology
    // of the photo panel added 212,000 bytes: the build is 19,121,491 bytes.
    totalAssetBytes: 19_135_000,
    rawGeometryBytes: 25_165_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 523_000,
      index: 375_000,
    }),
  }),
  // Runtime v270: raw 25,164,768 bytes; check of a finished body, blends between surfaces, STEP requirements
  // Raised over v269: geometry chunk +92,000, DirectModeler +4,000 and total +127,000: the build
  // is 18,779,398 bytes. The kernel is at its raw limit, and the denser code packs worse.
  '305c549a56c27c0a58e9530e725571260c9a10c0657e50ed54e8cec30487577b': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 286,
    geometryChunkBytes: 9_760_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 18_790_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 523_000,
      index: 375_000,
    }),
  }),
  // Runtime v269: raw 25,164,822 bytes; one face over holes, and lofts along guides
  // Raised over v268: geometry chunk +278,000, DirectModeler +6,000 and total +303,000: the build
  // is 18,649,745 bytes. The kernel is at its raw limit, and the denser code packs worse.
  '71bf0ef842d5e3ff6c18fcb8802058ecfb9e722c9e16b13f9cb204f293b259ec': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 285,
    geometryChunkBytes: 9_668_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 18_663_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 519_000,
      index: 375_000,
    }),
  }),
  // Runtime v268: raw 25,165,131 bytes; lofts that divide, and cuts in imported parts
  // Raised over v267: geometry chunk +20,000 and total +20,000: the build is 18,337,238 bytes.
  ae7766b4a662874324ad4e661597675ce0236a4f776f1513931be000f6babe94: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 284,
    geometryChunkBytes: 9_390_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 18_360_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 375_000,
    }),
  }),
  // Runtime v267: raw 25,165,173 bytes; rounds, bevels and smooth transitions of any edge
  // Raised over v264: geometry chunk +80,000 and total +80,000: the build is 18,248,827 bytes.
  '55ae9083421a8c1ea8b7793bec28aed27bea427ec58e9c212eb6d01a91004522': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 283,
    geometryChunkBytes: 9_370_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 18_340_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 375_000,
    }),
  }),
  // Runtime v266: raw 25,165,159 bytes; bodies that touch, sphere and torus faces joined, sharing of imported bodies
  // Raised over v264: geometry chunk +80,000 and total +80,000: the build is 18,248,827 bytes.
  '438aeb08dc330ae99de2d6cae9959240611aebd808b5024511c093d345c62ec3': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 282,
    geometryChunkBytes: 9_330_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 18_300_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 375_000,
    }),
  }),
  // Runtime v265: raw 25,164,737 bytes; rounds and bevels of any edges, corners with balls and turned edges
  // Raised over v264: geometry chunk +80,000 and total +80,000: the build is 18,248,827 bytes.
  '0001ba42c79221d846ce87202f4ba76c20c48c207d44fb2f0a5a642b68a471ed': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 281,
    geometryChunkBytes: 9_310_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 18_260_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 375_000,
    }),
  }),
  // Runtime v264: raw 25,165,389 bytes; joined round faces, shared carriers, lighter shapes under loads
  // Raised over v263: geometry chunk +40,000 and total +50,000: the build is 18,168,904 bytes.
  '7f011e4cfb1b8188cc8c42caa3acacc215059b8c83980f3dd66ae747a92f2046': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 280,
    geometryChunkBytes: 9_230_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 18_180_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 375_000,
    }),
  }),
  // Runtime v263: raw 25,165,295 bytes; helpers with one result for x64 engines, faster numerics
  // Raised over v262: geometry chunk +165,000 and total +165,000: the build is 18,120,660 bytes.
  d4111e08d97b706c8793bf95bcc18c8ba32b4a959280e2eaf81c9d01789be5c8: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 279,
    geometryChunkBytes: 9_190_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 18_130_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 375_000,
    }),
  }),
  // Runtime v262: raw 25,165,552 bytes; cuts and joins of bodies of any shape, imported parts included
  // Raised over v261: geometry chunk +57,000, total +70,000 and index +500: the build is 17,955,325 bytes.
  '162c74b31141a496fa8af3313d8567b4d5ed205165dad795910e9450b5c56211': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 278,
    geometryChunkBytes: 9_025_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 17_965_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 375_000,
    }),
  }),
  // Runtime v261: raw 25,165,499 bytes; faces shifted with their neighbours, cuts through holes, tolerances in copies of large assemblies
  // Raised over v260: raw +24,824 to the whole 24 MiB, geometry chunk +25,000 and total +27,000: the build is 17,887,094 bytes.
  b4f4aadad7acf74aff46c78c9e0d38d0c03c211e007fa238096c74c1490fb954: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 277,
    geometryChunkBytes: 8_968_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 17_895_000,
    rawGeometryBytes: 25_165_824,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 374_500,
    }),
  }),
  // Runtime v260: raw 25,139,518 bytes; replacing faces by any surface, wide gaps, face regions of meshes, stops in solvers
  // Raised over v259: raw +27,000, geometry chunk +31,000 and total +68,000: the build is 17,859,905 bytes.
  a3ceeb724ea5283d8b408c76fb34e8f3a1853bc6dfa05e6974cb2c738dde17c8: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 276,
    geometryChunkBytes: 8_943_000,
    // Linux Node 20 packs about 5,600 bytes more than macOS.
    totalAssetBytes: 17_868_000,
    rawGeometryBytes: 25_141_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 374_500,
    }),
  }),
  // Runtime v259: raw 25,112,934 bytes; progress and cancelling of long exact work, hidden lines of drawings by surfaces, snapping in the kernel
  // Raised over v258: raw +69,000, geometry chunk +27,000, index +500 (the percentage of a long calculation) and total
  // +55,000: the build is 17,786,682 bytes.
  '36ce65f63e6597b7bd7058386b4b13bbb3b87ce86eebc45d7a3eb323e2c32c8d': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 275,
    geometryChunkBytes: 8_912_000,
    // Linux Node 20 packs 17,792,280 bytes where macOS packs 17,786,682.
    totalAssetBytes: 17_800_000,
    rawGeometryBytes: 25_114_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 374_500,
    }),
  }),
  // Runtime v258: raw 25,043,043 bytes; edges and control points of exact parts with their history, meshes of up to 250,000 triangles, sweeps with pauses
  // Raised over v257: raw +63,000, geometry chunk +15,000, index +7,000 (modes and commands of edges and control
  // points, Scene and Inspect side by side, one voice for screen readers) and total +65,000: the build is 17,726,328 bytes.
  '8a37d2bc69229b490f38dbd0c8d14682c4a48e067f1bf4b65e122f0e90c67409': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 274,
    geometryChunkBytes: 8_885_000,
    totalAssetBytes: 17_733_000,
    rawGeometryBytes: 25_045_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 374_000,
    }),
  }),
  // Runtime v257: raw 24,980,806 bytes; arrangement Booleans of dense and touching solids, pauses inside every kernel job, flat Minkowski sums of any outline
  // Raised over v256: raw +134,000, geometry chunk +42,000 and total +45,000.
  fd1f075615fcb8692f3fa564405cd8da4d283ce62ebb182ab0d9f3bdec5d6339: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 273,
    geometryChunkBytes: 8_870_000,
    totalAssetBytes: 17_668_000,
    rawGeometryBytes: 24_982_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 367_000,
    }),
  }),
  // Runtime v256: raw 24,846,679 bytes; screw motion with proven clearance, open shell meshes, ellipse arcs and large assembly tolerances
  // Raised over v255: raw +22,000, geometry chunk +8,000, total +61,000 and DirectModeler +4,000.
  b644864bf70c0ec327695f8c4c9255683d5ae96296abd7c7cc6a9b7985b43b89: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 272,
    geometryChunkBytes: 8_828_000,
    totalAssetBytes: 17_623_000,
    rawGeometryBytes: 24_848_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 513_000,
      index: 367_000,
    }),
  }),
  // Runtime v255: raw 24,824,160 bytes; dimensions of any curve profile, smooth offsets where parts disappear, robust self-crossing outlines
  // Raised over v254: raw +46,000, geometry chunk +10,000 and total +12,000.
  af1785ca993a0254113190246b19c4031aaa22b9a8627a86763320a5906c65b4: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 271,
    geometryChunkBytes: 8_820_000,
    totalAssetBytes: 17_562_000,
    rawGeometryBytes: 24_826_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 509_000,
      index: 367_000,
    }),
  }),
  // Runtime v254: raw 24,778,937 bytes; lofts between tilted planes and sections with different corners
  // Raised over v253: raw +14,000, geometry chunk +10,000 and total +10,000.
  e0e0d323bb768d64c2be9a72e80af1ca720f9cd90dc22edee4b6e30fed8160f6: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 270,
    geometryChunkBytes: 8_810_000,
    totalAssetBytes: 17_550_000,
    rawGeometryBytes: 24_780_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 509_000,
      index: 367_000,
    }),
  }),
  // Runtime v253: raw 24,764,261 bytes; revolve, loft, corner rounding and smooth offset of any curve profile, one shared answer for linked copies
  // Raised over v252: raw +80,000, geometry chunk +24,000, DirectModeler +1,000 and total +100,000,
  // of which 61,000 for the lens calibration of the photo reconstruction.
  '65091a015c05f1522c8d6efae9c7840c12086640e2ed669c6da8b7597d15d4e5': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 269,
    geometryChunkBytes: 8_800_000,
    totalAssetBytes: 17_540_000,
    rawGeometryBytes: 24_766_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 509_000,
      index: 367_000,
    }),
  }),
  // Runtime v252: raw 24,684,885 bytes; modeled threads with a countersink, a chamfer, a run-out and a plain part below them
  // Raised over v251: raw +37,000, geometry chunk +16,000, total +20,000.
  b6cf5440bc277ca2c9e9a6028d5bde1df8fa8ae989fe104afb9ec9ae2d21b16e: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 268,
    geometryChunkBytes: 8_776_000,
    totalAssetBytes: 17_440_000,
    rawGeometryBytes: 24_686_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 508_000,
      index: 367_000,
    }),
  }),
  // Runtime v251: raw 24,647,164 bytes; trim-hull distance bounds, models up to 4096 faces, shared assembly import
  // Raised over v250: raw +22,000, geometry chunk +10,000, total +12,000, index +500.
  '3fa103bdd2667aa1917d66a250af455305ee3039e55f69c309cb37db376fe581': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 267,
    geometryChunkBytes: 8_760_000,
    totalAssetBytes: 17_420_000,
    rawGeometryBytes: 24_649_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 508_000,
      index: 367_000,
    }),
  }),
  // Runtime v250: raw 24,625,920 bytes; proven mesh bounds for trimmed faces and creased cells
  // Raised over v249: raw +23,000, total +8,000.
  '2f52abc7c088115167079a5df1cc1f517f58fc8f0a1af9d60fa401abc25ff4e8': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 266,
    geometryChunkBytes: 8_750_000,
    totalAssetBytes: 17_408_000,
    rawGeometryBytes: 24_627_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 508_000,
      index: 366_500,
    }),
  }),
  // Runtime v249: raw 24,602,494 bytes; proven mass bounds for imported bodies
  // Raised over v248: raw +4,000, DirectModeler chunk +2,000.
  '2b4138ef51c0ce8e6597bac13f2d6cdff00ec37efa43663718ad75eacd4780d9': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 265,
    geometryChunkBytes: 8_750_000,
    totalAssetBytes: 17_400_000,
    rawGeometryBytes: 24_604_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 508_000,
      index: 366_500,
    }),
  }),
  // Runtime v248: raw 24,597,074 bytes; snaps, edge lines and mass of large foreign STEP bodies; their import repeats no finished proof.
  // Raised over v247: raw +11,000, total +10,000 (the Linux build is about 3 KB larger than the macOS one).
  '843851a94b1d7627b494462f0679336ae32c16786558b031ffa78294e60bb9ea': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 264,
    geometryChunkBytes: 8_750_000,
    totalAssetBytes: 17_400_000,
    rawGeometryBytes: 24_600_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 506_000,
      index: 366_500,
    }),
  }),
  // Runtime v247: raw 24,587,773 bytes; foreign STEP files with imprecise edges, missing seams and poles open with a list of repairs, and geometry comes with its scene from one build.
  // Raised over v246: raw +93,000, geometry chunk +40,000, total +35,000.
  '710348e908bdbfad290f3759c4226c5cde114ad4e4708861fe79ae656ce754ae': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 263,
    geometryChunkBytes: 8_750_000,
    totalAssetBytes: 17_390_000,
    rawGeometryBytes: 24_589_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 506_000,
      index: 366_500,
    }),
  }),
  // Runtime v246: raw 24,494,357 bytes; the NIST AP242 original opens again: rebuilt STEP trims are rechecked within the file tolerance, cone tips close in the general mesher.
  // Budgets are those of v245.
  '98096b2ec5580b0eca2618080b4a95a0ea4d191242238bd1d34dd58f9f4b6278': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 262,
    geometryChunkBytes: 8_710_000,
    totalAssetBytes: 17_355_000,
    rawGeometryBytes: 24_496_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 506_000,
      index: 366_500,
    }),
  }),
  // Runtime v245: raw 24,493,291 bytes; sketch parameters, retained STEP and IGES reading, associative drawings and pinned measurements.
  // Raised for the merged work: chunk 8,700,434 bytes (+30,000 to 8,710,000), total 17,341,485 bytes
  // (+110,000 to 17,355,000), main chunk 365,645 bytes (+2,000 to 366,500).
  c22d482af1dc01ffd9b61e98193a0d1706c0c7938768c6e7a6ecd5ef5045dd02: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 261,
    geometryChunkBytes: 8_710_000,
    totalAssetBytes: 17_355_000,
    rawGeometryBytes: 24_495_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 506_000,
      index: 366_500,
    }),
  }),
  // Runtime v244: raw 24,409,575 bytes; gears on drawings: edges of high degree as cubic spans with a proved distance.
  // Budgets are those of v243.
  '1e67189fc2ea2261fe182bb034d9524e3f4c737d9da280554fc978aeaad3f5c7': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 260,
    geometryChunkBytes: 8_680_000,
    totalAssetBytes: 17_245_000,
    rawGeometryBytes: 24_411_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 506_000,
    }),
  }),
  // Runtime v243: raw 24,399,800 bytes; display levels of a whole scene in one call; the finest level when no level is good enough.
  // Budgets are those of v242: the build is 17,235,978 bytes.
  c67ee8d4059f69164e0fedb0833f97b17221ecdbef1fe6b70b961686f2a95589: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 259,
    geometryChunkBytes: 8_680_000,
    totalAssetBytes: 17_245_000,
    rawGeometryBytes: 24_401_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 506_000,
    }),
  }),
  // Runtime v242: raw 24,397,612 bytes; a sweep faces a guide curve and names what is wrong with it.
  // Total assets raised by 10,000 bytes, the geometry chunk by 10,000 to 8,680,000: it is 8,670,978 bytes.
  '25fe2ca3684c4578b8050b69d18d7ac800351e07ad7fc50f5fe304a00e9986fa': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 258,
    geometryChunkBytes: 8_680_000,
    totalAssetBytes: 17_245_000,
    rawGeometryBytes: 24_399_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 506_000,
    }),
  }),
  // Runtime v241: raw 24,387,944 bytes; zebra lines, curvature combs and seam continuity while a control point moves.
  // Total assets raised by 15,000 bytes: the build is 17,210,665 bytes. DirectModeler raised by 3,000 to 519,000.
  // Then surface patterns and scene light: total +10,000 (the build is 17,221,847 bytes), DirectModeler lowered to 506,000
  // because the WebGPU layer is its own chunk.
  dbe3e632e104af6bcec9af380fd9f6d732f12fbb5b7763509cc40ed51032fffd: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 257,
    geometryChunkBytes: 8_670_000,
    totalAssetBytes: 17_235_000,
    rawGeometryBytes: 24_389_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 506_000,
    }),
  }),
  // Runtime v240: raw 24,373,253 bytes; outlines of curved faces and visibility by crossings in Solid drawings.
  // Total assets raised by 20,000 bytes: the build is 17,197,769 bytes.
  a024d1e8a5a8421b055007c42b489413d1d8fe97bdc5009ffa6e5d52cddde4cb: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 256,
    geometryChunkBytes: 8_670_000,
    totalAssetBytes: 17_210_000,
    rawGeometryBytes: 24_375_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 516_000,
    }),
  }),
  // Runtime v239: raw 24,338,241 bytes; walls and infill of a printed body in the strength analysis.
  // Total assets raised by 10,000 bytes: the build is 17,184,143 bytes.
  '189ef31c6513e19d446d384f2612cdcb4af7b00a8a127004949cebd6bd304876': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 255,
    geometryChunkBytes: 8_655_000,
    totalAssetBytes: 17_190_000,
    rawGeometryBytes: 24_340_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 516_000,
    }),
  }),
  // Runtime v238: raw 24,329,363 bytes; loss of stability of a printed body and solves that stay fast on slender ones.
  // Total assets raised by 10,000 bytes: the build is 17,175,512 bytes.
  '6768fae6abdc697badd81ffd637198a59710681549f7f83e5e3911851787f09a': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 254,
    geometryChunkBytes: 8_650_000,
    totalAssetBytes: 17_180_000,
    rawGeometryBytes: 24_331_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 516_000,
    }),
  }),
  // Runtime v237: raw 24,314,153 bytes; strength of a finished printed body on quadratic tetrahedra with layer limits.
  // Total assets raised by 30,000 bytes: the build is 17,165,146 bytes.
  '43f1eea1852c79734f5a51a5449b8014705365503bb2aab5d7097fda86a8c1ef': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 253,
    geometryChunkBytes: 8_645_000,
    totalAssetBytes: 17_170_000,
    rawGeometryBytes: 24_316_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 516_000,
    }),
  }),
  // Runtime v236: raw 24,273,716 bytes; one tolerance budget through sewing, healing and scaling; mesh files in the unit of the document; lattice rods keep their volume.
  // Total assets raised by 10,000 bytes: the build is 17,137,867 bytes.
  '64f4314714f5489af819c6bc2d6292fd6e3c0028d58235aecfd41fee2927adb5': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 252,
    geometryChunkBytes: 8_625_000,
    totalAssetBytes: 17_140_000,
    rawGeometryBytes: 24_275_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 516_000,
    }),
  }),
  // Runtime v235: raw 24,264,205 bytes; face colours in OBJ, PLY and 3MF, and through mesh repair.
  c1715dec7322e6d48e833cd6e024a64de09135da43d61821dbc6047bc91c8c7c: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 251,
    geometryChunkBytes: 8_625_000,
    totalAssetBytes: 17_130_000,
    rawGeometryBytes: 24_266_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 516_000,
    }),
  }),
  // Runtime v234: raw 24,256,320 bytes; reliefs joined with cylindrical walls.
  '0b7303b6ec224b29e61b4f9c8d86ad58277c68c69ef2637c55ebfaa8acbabd05': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 250,
    geometryChunkBytes: 8_625_000,
    totalAssetBytes: 17_125_000,
    rawGeometryBytes: 24_258_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 516_000,
    }),
  }),
  // Runtime v233: raw 24,221,736 bytes; face ids carried through mesh Booleans.
  a760b09dc923c0aaf6d58fb4935e9c8f85aeb91f5564df71ffeece5607ef7781: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 249,
    geometryChunkBytes: 8_615_000,
    totalAssetBytes: 17_125_000,
    rawGeometryBytes: 24_223_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v232: raw 24,218,077 bytes; a sketch wrapped on a cylinder and a wall rolled out; ruled faces meshed by their turn; STEP cones with a tip shown.
  bba94a3c8a3657cb5e7a3944bdcce70ad0c4b7e0cd17fc293bc340b92c1dc97c: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 248,
    geometryChunkBytes: 8_615_000,
    totalAssetBytes: 17_110_000,
    rawGeometryBytes: 24_220_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v231: raw 24,177,679 bytes; offsets of rational profiles with fewer exact products.
  '32692d8f2ef120899ee52a3244c3c1b0426a28b4508698bf1c3bdc3a545ac150': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 247,
    geometryChunkBytes: 8_600_000,
    totalAssetBytes: 17_110_000,
    rawGeometryBytes: 24_179_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v230: raw 24,177,458 bytes; attributes of faces read from STEP and designated external threads.
  '700c19a6a49e564f95e55f16c32508f4efec29b7a880f8267a776355036f370a': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 246,
    geometryChunkBytes: 8_600_000,
    totalAssetBytes: 17_085_000,
    rawGeometryBytes: 24_179_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v229: raw 24,170,070 bytes; external threads on cylindrical bosses and their drawings.
  c2e23a69b86ab2b50be99f9827854102c6e32d3cab46a571e47f0551be43891f: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 245,
    geometryChunkBytes: 8_600_000,
    totalAssetBytes: 17_085_000,
    rawGeometryBytes: 24_172_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v228: raw 24,160,583 bytes; attributes of faces in STEP and the walls of threads.
  '54cfc3b3b6d7b1682f5aed765019ff99a16375d48e10362fd76005175cafbf5b': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 244,
    geometryChunkBytes: 8_590_000,
    totalAssetBytes: 17_085_000,
    rawGeometryBytes: 24_162_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v227: raw 24,150,245 bytes; threads of drawings and their axes, without seams of smooth walls.
  '76fd700f87d34e7d85cf7074f42a451a663c98fac81808678f8cdd80370c1e35': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 243,
    geometryChunkBytes: 8_590_000,
    totalAssetBytes: 17_070_000,
    rawGeometryBytes: 24_152_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v225: raw 24,119,328 bytes; threads of several starts and of up to 50 coils.
  '3a44ea7caf157850592c3402799978fa8312971fe947fbfa51e25364aa75fc1d': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 241,
    geometryChunkBytes: 8_580_000,
    totalAssetBytes: 17_055_000,
    rawGeometryBytes: 24_120_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v224: raw 24,118,824 bytes; plane sections of drawings, strict Booleans and mesh split.
  '23673f4d1e798c7b29062de561d838fe0e52accfb40cf649934ff772aa46cb6f': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 240,
    geometryChunkBytes: 8_580_000,
    totalAssetBytes: 17_055_000,
    rawGeometryBytes: 24_120_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v223: raw 24,111,334 bytes; print supports and threads below a counterbore.
  f3720d226a522c6a1a3fd13ede734b900af6453f2b6a87281df64d61ada202c2: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 239,
    geometryChunkBytes: 8_570_000,
    totalAssetBytes: 17_000_000,
    rawGeometryBytes: 24_120_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v222: raw 24,100,416 bytes; designated and modeled threads of a hole.
  '54a74c1e046b4bfa4e1eb9c8b1576328030c86fc18e079d798528fe7e2d3d3e5': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 238,
    geometryChunkBytes: 8_570_000,
    totalAssetBytes: 17_000_000,
    rawGeometryBytes: 24_110_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v221: raw 24,090,282 bytes; drilled holes in the edit journal, the CAD panels and the new language kernel.
  '672b0cb7b238fb3f2b0f47bc17c530316c2a9225f17a7f5fb23634bedb62de29': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 237,
    geometryChunkBytes: 8_560_000,
    totalAssetBytes: 17_000_000,
    rawGeometryBytes: 24_100_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v220: raw 24,078,323 bytes; mesh tools, conical holes and thin walls.
  ce76248efaa4dc64f23641a5460d600b4d83588d654e0ab462c32cfad01c0f56: Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 236,
    geometryChunkBytes: 8_560_000,
    totalAssetBytes: 17_000_000,
    rawGeometryBytes: 24_080_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
    }),
  }),
  // Runtime v219: raw 23,956,807 bytes; packed JS 8,514,005 bytes.
  // The hole command brought the assets to 16,900,702 bytes, 702 over the first total.
  '008692737f1de45f0625f1f2ed04aeea2bb0c385a407a28e610f8e9fd3fd986a': Object.freeze({
    ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb,
    version: 235,
    geometryChunkBytes: 8_520_000,
    totalAssetBytes: 16_950_000,
    rawGeometryBytes: 23_960_000,
    namedJsChunkBytes: Object.freeze({
      ...profiles231.eeb1dd7c02cf6593712e327583036951bdc079f73e1b3cf1e001bc28b8082bfb.namedJsChunkBytes,
      DirectModeler: 515_000,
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
