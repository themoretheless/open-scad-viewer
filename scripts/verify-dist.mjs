import { inflateRawSync } from 'node:zlib'
import { createHash } from 'node:crypto'
import { selectGeometryDeliveryBudget } from './geometry-delivery-budgets.mjs'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { extname, join, relative } from 'node:path'
import { createRequire } from 'node:module'
import { fileURLToPath } from 'node:url'
import { CACHE_VERSION_PLACEHOLDER, findInlineScripts } from './pwa-build.mjs'
import { verifyPackedWasmChunk, verifyUniquePackedWasm, verifyRawWasm } from './verify-packed-wasm.mjs'

const rootUrl = new URL('../dist/', import.meta.url)
const root = fileURLToPath(rootUrl)
const files = []
function walk(directory) {
  for (const name of readdirSync(directory)) {
    const path = join(directory, name)
    if (statSync(path).isDirectory()) walk(path)
    else
      files.push({
        path: relative(root, path).replaceAll('\\', '/'),
        bytes: statSync(path).size,
        extension: extname(path),
      })
  }
}
walk(root)
// The Content-Security-Policy forbids inline scripts, and the service worker must carry a build-derived version.
const builtIndex = readFileSync(join(root, 'index.html'), 'utf8')
const inlineScripts = findInlineScripts(builtIndex)
if (inlineScripts.length)
  throw new Error(`dist/index.html has inline scripts, which the CSP blocks: ${inlineScripts.join(' ')}`)
if (!/http-equiv="Content-Security-Policy"/.test(builtIndex))
  throw new Error('dist/index.html has no Content-Security-Policy meta tag')
if (readFileSync(join(root, 'sw.js'), 'utf8').includes(CACHE_VERSION_PLACEHOLDER))
  throw new Error('dist/sw.js CACHE_VERSION was not stamped')
const geometryDelivery = selectGeometryDeliveryBudget(
  createHash('sha256')
    .update(readFileSync(new URL('../src/generated/geometry-kernels/kernel_bg.wasm', import.meta.url)))
    .digest('hex'),
)

const limits = new Map([
  ['.html', 10_000],
  ['.css', 100_000],
])
// Static SVG adds usvg/resvg, shaping, raster decoders and bundled Noto Sans.
// CSS geometry and instance-correct non-scaling strokes bring the packed kernel
// to ~2.32 MB. Isolated size-profile trials saved only 4.7 kB for usvg/resvg
// or increased decoder size by 5.1 kB, with slower text. Retain the fast profile
// and bound this feature addition; the complete distribution stays below 4.7 MB.
// The native occurrence-production replay + $expansion/module-activation
// anchoring port (brep_production.rs, brep_identity.rs) adds ~16 kB packed
// (2365958 bytes measured). Newton one-sided C0-knot jets and half-open
// boundary ownership in brep-core intersections add ~4.8 kB packed
// (2401388 bytes measured). The analytic sphere/sphere SS cell (canonical
// sphere recognizer, outward classification, exact circle + UV lifts) adds
// ~6.6 kB packed (2407948 bytes measured). The axial analytic
// sphere/cylinder SS cell (canonical cylinder recognizer, band
// classification, side/cap circles + both UV lifts) adds ~7.4 kB packed
// (2415328 bytes measured). The analytic plane/sphere + plane/cylinder SS
// cells (canonical planar patch recognizer, certified angle classification,
// exact circle/ruling/ellipse + UV lifts, null oblique cylinder-side lift)
// add ~8.6 kB packed (2425233 bytes measured). The analytic plane/cone
// (frustum) SS cell (canonical frustum recognizer, certified angle
// classification, exact circle/ruling/ellipse/parabola/hyperbola + UV lifts,
// null cone-side lift for the oblique conics) adds ~12.5 kB packed (2437723
// bytes measured). The analytic plane/torus SS cell (canonical ring-torus
// recognizer, certified axial angle classification, exact parallel/meridian
// circle pairs + iso-u/iso-v torus lifts and plane-UV ellipse lifts, honest
// Cassini/Villarceau refusals) adds ~8.6 kB packed (2439918 -> 2448493 bytes
// measured).
// Release-qualified-v2 adds context-bound evidence, correspondence/sew/audit/
// naming, partial-contact Boolean, STEP identity, audited feature, tessellation,
// and mass certificates. The source-bound packed chunk measures 2651548 bytes;
// retain a bounded 18452-byte margin. Geometry Closure V3 adds proof-bound
// healing, finite graph-patch Boolean successors, and direct STEP topology;
// the final packed chunk is 2728218 bytes. Retain a bounded 21782-byte margin.
// The bounded multi-span Boolean certificate and exact branch/UV proof payload
// produce a 2759353-byte chunk. Retain a bounded 40647-byte margin.
// V11 direct IGES/STEP parsers produce a measured 2813833-byte packed chunk;
// retain a bounded 36167-byte margin without adding a second kernel payload.
// STEP /8 whole-domain regularity and coupled-sense certificates measure
// 2862093 bytes; retain a bounded 7907-byte margin.
// NURBS Foundation /2 adds stationary/root and 2D projection isolation,
// homogeneous normal cones and rollback-certified simplification. The shared
// packed kernel measures 2898818 bytes; retain a bounded 31182-byte margin.
// NURBS Foundation /4 adds Krawczyk uniqueness, recursive singularity
// localization, exact map materialization and cloud Hausdorff fitting. The
// shared packed kernel measures 2937483 bytes; retain a bounded 32517-byte margin.
// NURBS SS /1 adds certified general surface/surface intersection with 4D
// Bernstein/Krawczyk/continuation; GPU SDF view bridging added more bridge
// surface. The shared packed kernel measures 3060308 bytes; retain a bounded
// 39692-byte margin.
// Periodic rebuild and cyclic Greville collocation: measured 3,106,403 bytes.
// Certified curve endpoint matching: measured 3,144,213 bytes.
// Profile cycle assembly and exact orientation checks: measured 3,147,988 bytes.
// Retained arc assembly and common snap endpoints: measured 3,153,648 bytes.
// Analytic retained region offset: measured 3,156,133 bytes.
// Native display refinement, picking map and normals: measured 3,160,333 bytes.
// Point-driven rational curve trim: measured 3,162,248 packed bytes.
// Interval NURBS curve distance: measured packed geometry 3,172,373 bytes.
// Surface distance and interval tensor restriction: measured 3,180,728 bytes.
// Radial bounds and shell distance kernels: measured 3,200,233 bytes.
// Full-interval boundary diagnostics: measured 3,218,328 packed bytes.
// Face-contact diagnostics: measured packed kernel 3,226,638 bytes.
// Shared-edge plane criterion: measured packed kernel 3,230,813 bytes.
// Opposite-side shared-edge criterion: measured 3,234,683 packed bytes.
// Exact rational Bezier identity: measured 3,236,243 packed bytes.
// Prismatic cap Push/Pull: measured geometry chunk 3,240,213 bytes.
// Incidence-based cap identity preservation: measured 3,243,603 bytes.
// Guided/G2 loft: CI production chunk measured at 3,247,548 bytes.
// Authored tangents and direct original-tensor mapped-loft proofs: measured 3,301,916 bytes.
// Native exact strip jets and retained-family audits: observed Ubuntu CI chunk
// 3,321,602 bytes (run 37193131950, Node 22). Keep 8,398 bytes of headroom.
// Expanded native sweep/miter, retained decomposition and authored surface input:
// local c94f6fca artifact production chunk measured at 3,521,252 bytes.
// Combined sweep and CAD diagnostics: locally measured 3,647,400 packed bytes.
// G-code firmware state, configured jobs and laser dispatch: measured 3,659,108 bytes.
// Signed rational surface offsets and interval contact sections: measured 3,674,022 bytes.
// Complete contact-band admission on audited UV regions: measured 3,677,712 bytes.
// Original spatial coedge audit: measured 3,681,036 bytes.
// Full-band center tangent and periodic-start coverage: measured 3,685,512 bytes.
// Local analytic envelope and interval cell transport: measured 3,689,468 bytes.
// Finite rational envelope fit and partition serialization: measured 3,694,954 bytes.
// Full contact trim/tangent qualification and delivery: measured 3,708,032 bytes.
// Fresh source Body replay, exact root restrictions and volume admission: 3,871,336 bytes.
// Coherent native source boundary endpoints: measured 3,881,800 bytes, +5,362.
// Combined CAD, Laser CAM and native sweep kernel: 4,021,240 packed bytes.
// Retain 3,760 bytes of headroom.
// Native continuous profile bounds and exact cubic seam add ~16 KB packed.
// Combined main domain routers and separated native sweep modules: measured 4,055,798 bytes.
// Spatial Bishop/weighted periodic proof ownRust49: measured 4,063,364 packed bytes.
// Native lattice printability/strength screens and weak-spot markers: measured 4,113,186 bytes.
// Runtime v6 manual integration: measured 4,667,382 packed bytes on macOS arm64.
// Separate versioned delivery budget; frozen v5 evidence keeps its original budget.
const geometryChunkBudget = geometryDelivery.geometryChunkBytes
const jsChunkBudgets = [
  // Stable module names carry the size limits across changes to imported asset URLs.
  [/^assets\/parser-[^/]+\.js$/, 203_600],
  [/^assets\/geometryExecution-[^/]+\.js$/, 120_300],
  [/^assets\/rushGraphNurbsKernel-[^/]+\.js$/, 115_000],
  [/^assets\/worker-rushGraphNurbsKernel-[^/]+\.js$/, 120_600],
  [/^assets\/meshTopology-[^/]+\.js$/, 227_700],
  [/^assets\/worker-geometryBuildEngine-[^/]+\.js$/, 494_000],
  // Runtime v6 retained-source replay and native boundary diagnostics: measured 110,536 bytes.
  [/^assets\/mainSolidWorkerClient-[^/]+\.js$/, 111_000],
  // Native sweep Solid admission and boundary proof adapters: measured 150,489 bytes.
  [/^assets\/mainSolid\.worker-[^/]+\.js$/, 177_338], // Mixed wall transport measured 177,215; retain 123-byte margin. Owned pole transport measured 174,559; retain 123-byte margin.  Retained gap transport: measured 172,262 bytes; retain 123-byte margin. Previously regular refinement counters: measured 169,974 bytes; retain 123-byte margin.  Pole proof counters: measured 169,389 bytes; retain 123-byte margin. Previously: Factored-normal transport: measured 168817 bytes; retain 123-byte margin.
  // Native sweep/miter adapters and acknowledged preview lifecycle: measured 569,369 bytes.
  [/^assets\/geometry\.worker-[^/]+\.js$/, 590_000], // Edges and control points of exact parts, extrusion and revolution with pauses: measured 588,514 bytes (was 587,000).
  // Theme uniforms + default-material setters added ~0.8 kB; measured: 100,763 bytes.
  // Textured matcap (group-2 capture binding, texture loading, material alpha)
  // adds ~4 kB; measured: 107,981 bytes.
  // PBR environment maps (group-2 equirect binding, setEnvMap loading)
  // add ~6 kB; measured: 113,721 bytes.
  // Key-light contact shadows (depth-only pass, shadow-map bindings, UI
  // toggle) add ~13 kB; measured: 126,965 bytes.
  // Hardware-offloading port: zero-alloc camera/overlay/BSP hot paths and
  // the WBOIT/CSG/picker pass wiring (pass bodies and the CSG parser stay
  // in renderer-gpu-passes / csg-preview-parse) add ~12 kB over the
  // 124,140-byte pre-port build; measured: 135,764 bytes.
  [/^assets\/renderer-[^/]+\.js$/, 138_000],
  [/^assets\/svg\.worker-[^/]+\.js$/, 50_000],
  // Split OpenSCAD language kernel bytes with the retained CAD operations, assemblies and mechanisms of Rush, measured: 560,916 bytes (limit was 541,000).
  [/^assets\/language-kernel-bytes-[^/]+\.js$/, 567_000],
  // Shared synchronous Forma UI / Solid interaction kernel bytes, measured: 116,876 bytes.
  [/^assets\/forma-palette-bytes-[^/]+\.js$/, 118_000],
  // Both the original file and its packed delivery form have the same delivery limit.
  [/^assets\/forma-solid-[^/]+\.bin$/, 415_000],
  // Photogrammetry kernel bytes with the closed body, texture atlas and metrology, measured: 428,998 bytes (was 265,268).
  [/^assets\/photogrammetry-bytes-[^/]+\.js$/, 432_000],
  // Sweep preview and boundary proof status app shell, measured: 241,848 bytes.
  // Merge of origin/main UI changes: measured 250,058 bytes (was 245,473 for the integration batch).
  [/^assets\/index-[^/]+\.js$/, 250_600],
  // Packed HarfBuzz runtime, measured: 179,520 bytes.
  [/^assets\/harfbuzz-bytes-[^/]+\.js$/, 200_000],
  // Direct modeling panel with command guidance, inline dimensions, and isolation.
  // Workspace recovery and mesh diagnostics: measured 195,146 bytes.
  // Exact edge authoring adds the canonical capability registry and native wrappers (measured 220614 bytes).
  // Instance editing, draft recovery, exchange, diagnostics materials, SVG exchange and localized patch diagnostics and framed sweep controls: about 279 kB.
  // Profile region commands and target selection: measured 310,394 bytes.
  // Material path overlay: measured 405,355 bytes; retain 654-byte headroom.
  [/^assets\/DirectModeler-[^/]+\.js$/, 497_300], // Merge of origin/main (UI changes) with the invalid-outline fix: measured 496,713 bytes; ~0.6 KB headroom. Previously 495,400: Integration batch (kernel jobs, coded refusal fields/targets, drag residency): measured 494,825 bytes; ~0.6 KB headroom. Previously 492,600: Shared Apply/Cancel panel and selection states (C5), localized errors and preview retention (C4), input contract (C6) and large-scene paths (C14): measured 492,062 bytes; ~0.5 KB headroom. Previously 454,000: Composable extraction (src/features/directModeler/use*.ts): measured 453,441 bytes; option and return objects keep their property names unminified; 559-byte headroom. Previously: Unified workspace header, collapsible create strips and selection action bar: measured 438,621 bytes; 879-byte headroom. Previously: Adaptive self-wall counts: measured 437076 bytes; retain 511-byte margin. Whole-wall controls measured 436539 bytes; retain 511-byte margin. Automatic wall scan controls: measured 434313 bytes; retain 511-byte margin. Original wall witness overlay: measured 431890 bytes; retain 511-byte margin. Source wall UI: measured 429949 bytes; retain 511-byte margin. Selected seam UI: measured 423231 bytes; retain 511-byte margin. Native source face preview and outliner: measured 417289 bytes. Native source edge preview: measured 412806 bytes. Solid manufacturing entry: measured 407,522 bytes; 478-byte margin. Arc sweep range validation and corrective field message: measured 401,363 bytes, +803 bytes; previous 654-byte margin retained. Named profile inputs and two localized refusal cases: measured 400,560 bytes, +814 bytes; previous 654-byte margin retained. Numeric rectangle and retained-slot authoring: measured 399,746 bytes. Numeric arc authoring: measured 392,515 bytes. Numeric circle authoring: measured 390,417 bytes, total 7,208,418 bytes. Exact polyline point authoring: measured 388,518 bytes. Surface boundary validation and diagnostic retries: measured 386,547 bytes. Mesh clearance retry: measured 384,502 bytes. Measurement field validation, localized retries and edge keyboard selection: measured 383,412 bytes; 888-byte margin. Manual GPU reconnection and stale initialization cancellation: measured 381,431 bytes; 869-byte margin. Localized source-deletion dependency guard: measured 380,622 bytes; 778-byte margin. Profile intersection presentation loads asynchronously: measured 379,305 bytes; 795-byte margin. Retained profile revolution and exact-mode controls: 378,043 measured bytes. // Cancellable display collection: 377,171 bytes; approximately the prior 847-byte headroom. // Current UI with calculation retry/localized worker failures and VR controls: 376,153 bytes; 847-byte headroom. // Face-contact panel: measured 369,457 bytes. Distance kernels panel growth: measured 364,044 bytes. Radial bound diagnostics: measured 358,648 bytes. Trimmed face distance: measured 353,799 bytes. Full NURBS surface distance panel: measured 348,231 bytes. NURBS edge distance controls and witnesses: measured 344,995 bytes. All mesh contacts, completion and navigation: measured 340,273 bytes. Diagnostic input errors, retry and focus: measured 337,331 bytes. Screen point picking and focus: measured 334,107 bytes. Point trim preview and numeric inputs: measured 332,651 bytes. Retained NURBS targets in world coordinates: measured 328,305 bytes. Async body snap readiness: measured 327,041 bytes. Async authored edges: measured 326,006 bytes. Async topology selection: measured 325,581 bytes. Localized CV errors and accessible field association: measured 324,730 bytes. Cancellable retained profile display: measured 323,401 bytes. Cancellable surface display queue: measured 320,648 bytes. Worker startup recovery: measured 317,274 bytes. Cancellable JSON import: measured 316,313 bytes. Durable draft head and async restoration; previously async extrusion preview: measured 312,541 bytes.
  // Modeling tools with validated transferable G-code moves, measured: 100,285 bytes.
  [/^assets\/MainModelingTools-[^/]+\.js$/, 102_000],
  // Named lazy chunks (vite.config.ts runtimeChunkFileName); each measured with ~0.5 KB headroom.
  [/^assets\/codemirrorView-[^/]+\.js$/, 323_500], // CodeMirror 6 editor view with the name completion list: measured 322,817 bytes.
  [/^assets\/geometryBuildEngine-[^/]+\.js$/, 332_900], // Geometry build engine and semantic lowering: measured 332,379 bytes (was 330,732).
  [/^assets\/wasmStreaming-[^/]+\.js$/, 196_300], // Merge of origin/main (worker commit deltas against the published state): measured 195,710 bytes (was 195,195 with kernel jobs, worker protocol v13; 187,929 before).
  [/^assets\/workerHandlerRuntime-[^/]+\.js$/, 113_400], // Shared worker handler runtime and coded error validation, grown by origin/main worker code (main budgeted it as a hashed chunk at 111,500): measured 112,878 bytes (was 108,416).
  [/^assets\/profileIntersections-[^/]+\.js$/, 107_100], // Profile intersection presentation: measured 106,582 bytes.
  // WASM brotli unpacking helper chunk, measured: 122,900 bytes.
  [/^assets\/wasm-brotli-bytes-[^/]+\.js$/, 140_000],
  [/^assets\/vr-core-bytes-[^/]+\.js$/, 76_000], // Independent VR core, losslessly packed with the bounded DEFLATE bootstrap.
]
const namedJsBudgetThreshold = 100_000
// WASM is losslessly packed in JS chunks; validate its actual decoded module
// and source identity below instead of relying on an artifact's file suffix.
for (const required of ['.html', '.css', '.js']) {
  if (!files.some(file => file.extension === required)) throw new Error(`dist is missing a ${required} artifact`)
}
for (const file of files) {
  // Raw streaming WASM: the geometry kernel takes the rawGeometryBytes of its delivery profile
  // (7467ec, runtime v13 record: 18,558,145 bytes); other kernels keep 17,700,000.
  const streamingWasmLimit = /^wasm\/(geometry-kernel|language-kernel|photogrammetry)\.wasm$/.test(file.path)
    ? file.path === 'wasm/geometry-kernel.wasm'
      ? (geometryDelivery.rawGeometryBytes ?? 17_700_000)
      : 17_700_000
    : undefined
  const explicitJsLimit = jsChunkBudgets.find(([pattern]) => pattern.test(file.path))?.[1]
  const measuredName = /^assets\/(index|DirectModeler|geometryBuildEngine|wasmStreaming)-[^/]+\.js$/.exec(
    file.path,
  )?.[1]
  const measuredLimit = measuredName ? geometryDelivery.namedJsChunkBytes?.[measuredName] : undefined
  const limit =
    streamingWasmLimit ??
    geometryDelivery.exactJsChunkBytes?.[file.path] ??
    measuredLimit ??
    (/^assets\/geometry-kernel-bytes-[^/]+\.js$/.test(file.path) ? geometryChunkBudget : undefined) ??
    explicitJsLimit ??
    limits.get(file.extension)
  if (file.bytes <= 0) throw new Error(`dist artifact ${file.path} is empty`)
  if (file.extension === '.js' && file.bytes > namedJsBudgetThreshold && limit === undefined) {
    throw new Error(`dist artifact ${file.path} is ${file.bytes} bytes; add an explicit named JS budget`)
  }
  if (limit !== undefined && file.bytes > limit) {
    throw new Error(`dist artifact ${file.path} is ${file.bytes} bytes; budget is ${limit}`)
  }
}
const total = files
  .filter(file => !/^wasm\/(geometry-kernel|language-kernel|photogrammetry)\.wasm$/.test(file.path))
  .reduce((sum, file) => sum + file.bytes, 0)
verifyUniquePackedWasm(
  (function* () {
    for (const file of files) {
      if (file.extension === '.js') yield { path: file.path, source: readFileSync(join(root, file.path), 'utf8') }
    }
  })(),
)
// Own CAD adds ~96 kB to the shared Rust payload and must not ship a separate
// foreign CSG package. The complete distribution is smaller (~2.3 MB).
if (files.some(file => /manifold-3d/i.test(file.path))) throw new Error('Foreign manifold-3d artifact in dist')
// opt-level=3 for polygon-core measured 310 -> 240 ms warm on the own-cad
// benchmark (identical triangles) at +68 kB packed; sdf/nurbs/geometry-bridge
// at opt-level=3 added size without speed, so they keep the size profile.
const solidBytes = files.filter(file => /^assets\/forma-solid-[^/]+\.bin$/.test(file.path))
if (solidBytes.length !== 1 || files.some(file => /^assets\/solid_bg-[^/]+\.wasm$/.test(file.path))) {
  throw new Error('Expected one shared packed Forma Solid kernel')
}
const solidPayload = readFileSync(join(root, solidBytes[0].path))
const expectedSolid = readFileSync(new URL('../src/generated/forma-solid/solid_bg.wasm', import.meta.url))
if (solidPayload.readUInt32LE() !== expectedSolid.length) throw new Error('Forma Solid decoded length mismatch')
verifyRawWasm(
  inflateRawSync(solidPayload.subarray(4), { maxOutputLength: expectedSolid.length }),
  expectedSolid,
  'Forma Solid',
)
const geometryBytes = files.filter(file => /^assets\/geometry-kernel-bytes-[^/]+\.js$/.test(file.path))
if (geometryBytes.length !== 1 || geometryBytes[0].bytes > geometryChunkBudget) {
  throw new Error(`Expected one shared geometry kernel chunk within ${geometryChunkBudget} bytes`)
}
verifyPackedWasmChunk(
  readFileSync(new URL(geometryBytes[0].path, rootUrl), 'utf8'),
  readFileSync(new URL('../src/generated/geometry-kernels/kernel_bg.wasm', import.meta.url)),
  'Geometry kernel',
)
const languageBytes = files.filter(file => /^assets\/language-kernel-bytes-[^/]+\.js$/.test(file.path))
if (languageBytes.length !== 1) throw new Error('Expected one shared packed language kernel')
verifyPackedWasmChunk(
  readFileSync(new URL(languageBytes[0].path, rootUrl), 'utf8'),
  readFileSync(new URL('../src/generated/language-kernel/kernel_bg.wasm', import.meta.url)),
  'Language kernel',
)
let rawWasmBytes = 0
for (const [name, original] of [
  ['geometry-kernel', '../src/generated/geometry-kernels/kernel_bg.wasm'],
  ['language-kernel', '../src/generated/language-kernel/kernel_bg.wasm'],
  ['photogrammetry', '../src/generated/photogrammetry/kernel_bg.wasm'],
]) {
  rawWasmBytes += verifyRawWasm(
    readFileSync(new URL(`wasm/${name}.wasm`, rootUrl)),
    readFileSync(new URL(original, import.meta.url)),
    name,
  )
}
const harfBuzzBytes = files.filter(file => /^assets\/harfbuzz-bytes-[^/]+\.js$/.test(file.path))
if (harfBuzzBytes.length !== 1) throw new Error('Expected one shared packed HarfBuzz runtime')
verifyPackedWasmChunk(
  readFileSync(new URL(harfBuzzBytes[0].path, rootUrl), 'utf8'),
  readFileSync(createRequire(import.meta.url).resolve('harfbuzzjs/hb.wasm')),
  'HarfBuzz',
)
for (const [name, artifact, compression] of [
  ['photogrammetry-bytes', '../src/generated/photogrammetry/kernel_bg.wasm', 'brotli'],
  ['wasm-brotli-bytes', '../crates/target/wasm32-unknown-unknown/release/wasm_brotli.wasm', 'deflate'],
  ['vr-core-bytes', '../crates/target/wasm32-unknown-unknown/release/vr_core.wasm', 'deflate'],
]) {
  const packed = files.filter(file => new RegExp(`^assets/${name}-[^/]+\\.js$`).test(file.path))
  if (packed.length !== 1) throw new Error(`Expected one shared ${name} runtime`)
  verifyPackedWasmChunk(
    readFileSync(new URL(packed[0].path, rootUrl), 'utf8'),
    readFileSync(new URL(artifact, import.meta.url)),
    name,
    compression,
  )
}
// Integrated distribution: 3D lattice adds ~13 kB; the current photo worker
// adds ~26 kB independently. Field traits, record updates and ret functions add
// ~15 kB over the previous 2928506-byte build. Measured total: 2943117 bytes.
// Trait methods, defaults and associated types add ~18 kB (2960752 bytes total).
// Photogrammetry round-2 optimizations grow the kernel (~82 kB raw, +13 kB packed)
// but the worker no longer embeds the kernel: it loads lazily once per page
// (2976203 bytes total).
// Round-3 accuracy modes (joint refinement, outlier filter, depth priors,
// red-black propagation, fusion merge; opt-in, default path byte-identical)
// add ~22 kB packed (2998447 bytes total). Phase-3 browser WebGPU sweep adds
// the shared WGSL text and the worker/parse plumbing (3014297 bytes total).
// polygon-core opt-level=3 (measured -22.5% geometry time) adds ~68 kB
// packed (3082382 bytes total). The browser SDF WebGPU sweep adds the flat
// field payload ops and the runner (3098760 bytes total).
// Keep a bounded margin; individual chunk limits remain unchanged.
// The OpenSCAD language frontend (openscad-core lexer/parser/AST, migration
// stage 1) adds ~5 kB packed to the shared kernel (3115359 bytes total).
// The OpenSCAD value evaluator (openscad-core eval/builtins, migration stage
// 2) adds ~110 kB packed to the shared kernel chunk (1106620 bytes; chunk
// budget raised to 1200000) and ~110 kB to the total (3225631 bytes measured).
// SVG runtime, panel and complete font/dependency notices bring the measured
// distribution to ~4.5 MB. Keep the shared-code and per-artifact checks intact.
// The curve/ruled-surface intersection query (brep-core intersections.rs:
// 3x3 Newton (t,u,v) isolation, ruling/iso-v coincidence lifting) adds ~28 kB
// to the packed geometry chunk (2365958 -> 2393603 bytes; chunk budget
// unchanged at 2400000) and ~17 kB to the total (4695432 -> 4712137 bytes).
// The analytic sphere/sphere SS cell adds ~6.6 kB packed and the same to the
// total (4719922 -> 4726482 bytes measured), so both budgets move once.
// The axial analytic sphere/cylinder SS cell adds ~7.4 kB packed and the
// same to the total (4726482 -> 4733862 bytes measured).
// The parallel-axis analytic cylinder/cylinder SS cell adds ~1.3 kB packed
// and the same to the total (4733862 -> 4735172 bytes measured); both
// budgets unchanged.
// The analytic plane/sphere + plane/cylinder SS cells add ~8.6 kB packed and
// the same to the total (4735172 -> 4743767 bytes measured), so both
// budgets move once.
// The analytic plane/cone (frustum) SS cell adds ~12.5 kB packed and the
// same to the total (4743767 -> 4756257 bytes measured), so both budgets
// move once.
// The analytic plane/torus SS cell adds ~8.6 kB packed and the same to the
// total (4758452 -> 4767027 bytes measured), so both budgets move once.
// The coaxial analytic cone/torus SS cell adds ~5.7 kB packed and the same
// to the total (4771577 -> 4777287 bytes measured; chunk 2453043 ->
// 2458753 bytes), so both budgets move once.
// The coaxial analytic torus/torus SS cell (the last canonical-primitive
// analytic SS cell) adds ~0.6 kB packed and the same to the total
// (4777287 -> 4777922 bytes measured; chunk 2458753 -> 2459388 bytes);
// both budgets unchanged.
// Release-qualified-v2 measures 5137553 bytes across 68 artifacts. Geometry
// Closure V3 measures 5215998 bytes across the same 68 artifacts. Retain a
// bounded distribution margin alongside the chunk-specific gate. The bounded
// multi-span Boolean successor remains capped by the stricter chunk gate above.
// Mesh import/convert (STL/OBJ/PLY/OFF/AMF/3MF → any export format) adds a
// lazily loaded ~42 kB converter chunk that reuses the OpenSCAD import()
// decoders outside the geometry worker (5261863 -> 5308461 bytes measured;
// the eager index chunk and the geometry chunk are unchanged), so the total
// budget moves once.
// The workspace redesign (single top bar with an export dialog, dock tabs, per-mode command palettes,
// icon toolbars and the Solid WebGPU display layer) adds ~57 kB to the eager index chunk
// (5308461 -> 5406747 bytes measured; the geometry chunk is unchanged), so the total budget moves once.
// Splitting the OpenSCAD and RushGraph frontends into their own kernel (language-kernel-bytes)
// trades ~150 kB of total distribution for a geometry kernel that drops from 8811985 to 6591424
// bytes unpacked: it instantiates on the main thread again, and a session that never compiles
// source never fetches the 445 kB language chunk (5406202 -> 5557245 bytes measured).
// NURBS SS /1 adds general surface/surface to the packed kernel; the budget above already covers it.
// Raw streaming modules remain separately bounded above. Removing three inlined
// geometry payload copies reduces the JS/assets total to 5,776,741 bytes.
// Direct modeling grid, snapping, solid geometry, and extrusion controls add
// 254,082 bytes to the measured distribution; scene theming/material controls
// and the GPU SDF bridge grew it further (6,342,515 total). Retain a bounded
// margin for this feature family without removing the total-size gate.
// Textured matcap support adds four 256×256 capture PNGs (~89 kB) plus ~4 kB
// of renderer code (6,449,885 bytes measured); the budget moves once.
// PBR environment maps add three 512×256 equirect PNGs (~63 kB) plus ~6 kB of
// renderer code (6,519,598 bytes measured); the budget moves once.
// Current editor/tool bundle: 6.58 MB; retain a bounded 22 kB margin.
// Sketch slot kernel, validated dimension UI and constraint status: measured 6,602,602 bytes.
// Qualified exact edge authoring with capability checks: measured 6,639,504 bytes.
// Variable-radius and three-edge blend controls: bounded additional 10 kB.
// Curve/surface rebuild UI; updated native kernel remains within this bounded increment.
// IndexedDB fallback for large Solid drafts adds a bounded storage/recovery path.
// Patch gap markers and bilingual rational-boundary guidance: measured 6,720,201 bytes.
// Framed sweep native payload and UI: measured 6,728,937 bytes.
// Certified surface jets, regularity and preview: measured 6,764,071 asset bytes.
// Open/periodic seam preparation and UI: measured 6,776,051 asset bytes.
// Explicit periodic unlinking: measured 6,778,259 asset bytes.
// Curve G1 native proof, command preview and endpoint guides: measured 6,787,376 asset bytes.
// Profile preparation with gap markers and command panel: measured 6,797,062 asset bytes.
// Retained profile document/render/transform/extrusion bridge: measured 6,805,989 asset bytes including GPU loss fallback.
// Arc profile preparation in the existing command: measured 6,812,553 asset bytes including repeat after undo.
// Retained profile difference/intersection and role controls: measured 6,815,572 bytes after command panel layout.
// Round offset with holes and complete preview loops: measured 6,820,375 asset bytes.
// Worker extrusion imports and cancellation state: measured 6,835,576 asset bytes.
// Body edit worker dependencies and cancellation state: measured 6,856,284 bytes.
// Profile preparation report validation: measured 6,858,268 bytes.
// Surface construction worker and refinement report validation: measured 6,860,202 bytes.
// Matching and seam preparation worker reports: measured 6,862,039 bytes.
// Worker display preparation and cancellation: measured 6,889,592 asset bytes.
// Worker RushGraph import: measured 6,894,083 asset bytes.
// Cancellable surface-boundary report and protocol: measured 6,896,876 asset bytes.
// Worker surface display queue and retry controls: measured 6,900,283 asset bytes.
// Retained profile display queue and protocol add about 3 kB of UI/worker code.
// Topology worker protocol validates face/edge indices: measured 6,906,147 bytes.
// Authored edge worker protocol and UI: measured 6,908,108 bytes.
// Body snap worker preparation and descriptor validation add about 4 kB.
// Sketch snap worker and bounded protocol: measured 6,916,660 asset bytes.
// Retained NURBS snap intervals and world placement: measured 6,918,347 bytes.
// Point trim Rust/WASM operation and preview UI: measured 6,924,791 bytes.
// NURBS curve distance kernel, worker protocol and edge UI: measured 6,949,848 bytes.
// Complete NURBS surface distance: measured 6,962,603 asset bytes.
// Explicit audit completeness fields: measured 7,000,039 bytes after production build.
// Distance kernel bundles growth: measured 7,008,135 asset bytes after production build.
// Boundary diagnostics, protocol and panel: measured 7,023,018 asset bytes.
// Face-contact kernel, worker validation and panel: measured 7,039,890 asset bytes.
// Shared-edge report, protocol and panel: measured 7,045,011 asset bytes.
// Two shared-edge certificate variants: measured 7,049,056 asset bytes.
// Keyboard face selection adds 937 bytes; measured assets 7,057,203.
// Explicit quantity labels and linked errors: measured assets 7,062,786 bytes.
// WebXR stereo viewer and controls across all workspaces: measured 7,072,458 bytes.
// Separate VR core payload plus current CAD retry/error UI: measured 7,149,470 bytes.
// Loft operations, language schema and mobile menu: Linux CI measured 7,209,826 asset bytes.
// Mapped Rush/cap integration with main UI: Linux CI measured 7,288,439 asset bytes.
// Registration of the observed Linux identity adds 190 local asset bytes.
// Expanded kernel, Rush operations, preview lifecycle and proof status UI:
// local c94f6fca production assets measured at 7,663,736 bytes.
// Combined CAD and sweep build: measured 7,858,043 asset bytes.
// Solid manufacturing panel and updated kernel: measured 7,889,516 asset bytes.
// Signed rational surface offsets and interval contact sections: measured 7,906,737 asset bytes.
// Contact-band trim admission and worker validation: measured 7,914,653 asset bytes.
// Original spatial coedge audit and worker validation: measured 7,921,097 asset bytes.
// Full-band center tangent and worker admission: measured 7,927,322 asset bytes.
// Local envelope adapter and worker validation: measured 7,933,678 asset bytes.
// Finite patch adapter and linear partition validation: measured 7,944,599 asset bytes.
// Contact qualification worker adapter and report validation: measured 7,963,849 asset bytes.
// Source Body restoration, exhaustive CAD job registry and request binding: 8,130,274 asset bytes.
// Native source Body archive, document reload and explicit exchange refusal: 8,136,343 asset bytes.
// Native source edge preview: measured total 8145420 asset bytes.
// Native source face preview: measured 8154777 total asset bytes; kernel 3876438, worker 156077.
// Coherent boundary display and worker validation: measured 8,160,939 bytes.
// Exact normalized UV chart equations: measured 8,166,531 asset bytes.
// Rational main chart identity: measured 8,168,151 asset bytes.
// Fresh inverse shear admission and recipe binding: measured 8,178,675 asset bytes.
// Rebuilt original annular proofs and seam UI: measured 8,243,477 bytes; retain 761-byte margin.
// Source wall native, transport and UI: measured 8265356 asset bytes; retain 761-byte margin.
// Exact-frame ownRust48: local 8,348,171; Node 22 CI 8,350,241 asset bytes.
// Keep a 9,759-byte delivery margin for the measured cross-host packaging variation.
// ownRust50 source-cell proofs: measured 8,379,122 local asset bytes.
// Keep a bounded margin for the existing Node 20/22 build variation.
// Runtime v6 manual integration: measured 9,071,527 asset bytes.
// This changes packaging limits only; native geometry, tolerance and work limits are unchanged.
const totalBudget = geometryDelivery.totalAssetBytes
if (total > totalBudget) throw new Error(`dist totals ${total} bytes; budget is ${totalBudget}`)
console.log(
  `Verified ${files.length} dist artifacts (${total} asset bytes + ${rawWasmBytes} raw WASM bytes = ${total + rawWasmBytes} total bytes)`,
)

// Source STEP UI: DirectModeler measured 419618 bytes (+2329); asset total
// 8199738 bytes (+2375, including 46 CSS bytes). Previous bounded margins remain unchanged.
