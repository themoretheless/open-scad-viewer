import {compactRuntimeChunks} from './scripts/compact-runtime-chunks.mjs'
import { defineConfig } from 'vite'
import { svetPlugin } from './scripts/svet-vite-plugin.mjs'
import {compactWgslPlugin} from './scripts/compact-wgsl.mjs'
import { localEditorBridge } from './scripts/local-editor-bridge'
import { pwaBuildPlugin } from './scripts/pwa-build.mjs'

// Keep readable names for budgeted payloads and workers; content hashes identify
// smaller lazy chunks without repeating long module names in every import URL.
function runtimeChunkFileName(chunk: {name: string}) {
  return /bytes|\.worker$|^(index|renderer|DirectModeler|MainModelingTools|codemirrorView|geometryBuildEngine|profileIntersections|wasmStreaming|workerHandlerRuntime)$/.test(chunk.name)
    ? 'assets/[name]-[hash].js' : 'assets/[hash].js'
}

// Split the heavy, independent subsystems into their own chunks so the parser,
// renderer, and exporters aren't all forced into the main entry chunk.
// Native rolldown codeSplitting groups: matched modules are captured without
// their dependencies, so lazy groups never drag the geometry kernel into the
// entry preload list.
export default defineConfig({
  define: { __G1_SHARED_GEOMETRY_MODULE__: 'false' },
  plugins: [compactWgslPlugin(),svetPlugin(),compactRuntimeChunks(),pwaBuildPlugin(),localEditorBridge()],
  worker: { plugins:()=>[compactRuntimeChunks()], format: 'es', rollupOptions: { output: { chunkFileNames: runtimeChunkFileName, manualChunks(id) {
    // Share decoder code on disk; each worker still owns its runtime state.
    if (/src[\\/]kernel[\\/](wasmPacking|wasmBase91|wasmBrotliPacking)\.ts$/.test(id)) return 'worker-wasm-packing'
    if (/src[\\/]language[\\/]semantic[\\/](semanticProgramValidator(?:[\\/]|\.ts$)|semanticProgramV1\.ts$)/.test(id))
      return 'semantic-worker-validation'
    if (id.includes('/src/generated/geometry-kernels/bytes')) return 'geometry-kernel-bytes'
    if (id.includes('/src/generated/language-kernel/bytes')) return 'language-kernel-bytes'
    if (id.includes('/src/generated/harfbuzz/bytes')) return 'harfbuzz-bytes'
    if (id.includes('/src/generated/photogrammetry/bytes')) return 'photogrammetry-bytes'
    if (id.includes('/src/generated/wasm-brotli/bytes')) return 'wasm-brotli-bytes'
  } } } },
  build: {
    // The distribution verifier below owns explicit budgets for every large
    // chunk, including the packed geometry kernel.
    chunkSizeWarningLimit: 3_020,
    rollupOptions: {
      onwarn(warning, defaultWarn) {
        // Emscripten's browser bundle contains a dead Node.js fs branch. The
        // browser runtime supplies wasmBinary and never evaluates that path.
        if (warning.message.includes('Module "fs" has been externalized')
          && warning.message.includes('harfbuzzjs/hb.js')) return
        defaultWarn(warning)
      },
      output: {
        chunkFileNames: runtimeChunkFileName,
        codeSplitting: {
          groups: [
            // Shared shell translations and helpers have their own cacheable module.
            // Keep their dependencies in their existing groups.
            { name: 'app-shell', test: /src[\\/](appHelpers\.ts|i18n[\\/]appStrings\.ts)$/, includeDependenciesRecursively: false },
            { name: 'forma-ui', test: /src[\\/](forma[\\/].+\.ts|ui[\\/].+\.ui|components[\\/]FormaRegion\.svt)/, includeDependenciesRecursively: false },
            { name: 'geometry-kernel-bytes', test: /src[\\/]generated[\\/]geometry-kernels[\\/]bytes/ },
            { name: 'language-kernel-bytes', test: /src[\\/]generated[\\/]language-kernel[\\/]bytes/ },
            { name: 'harfbuzz-bytes', test: /src[\\/]generated[\\/]harfbuzz[\\/]bytes/ },
            { name: 'photogrammetry-bytes', test: /src[\\/]generated[\\/]photogrammetry[\\/]bytes/ },
            { name: 'wasm-brotli-bytes', test: /src[\\/]generated[\\/]wasm-brotli[\\/]bytes/ },
            { name: 'vr-core-bytes', test: /src[\\/]generated[\\/]vr-core[\\/]bytes/ },
            // Shared by the entry graph (photogrammetry loader) and lazy language
            // chunks; without its own chunk it drags the geometry kernel into
            // the entry preload list.
            { name: 'binary-codec', test: /(src[\\/]core[\\/](sha256|valueBinaryCodec)\.ts|src[\\/]kernel[\\/](wasmPacking|wasmBase91)\.ts)$/ },
            // The entry graph needs only this regex; keep it out of the lazy
            // compiler chunk so the geometry kernel is not preloaded.
            { name: 'detect', test: /src[\\/]language[\\/]rushFrontendDetect\.ts$/ },
            // WASM host plumbing is shared by every kernel. Grouped with the
            // compiler it would pull the language kernel into the entry preload.
            { name: 'wasm-host', test: /src[\\/]kernel[\\/](wasmHost|wasmBrotliPacking)\.ts$/ },
            // Keep the two worker result protocols as separate shared contracts.
            { name: 'cad-result-protocol', test: /src[\\/](?:services|kernel)[\\/](mainSolidProtocol(?:[\\/]|\.ts$)|mainSolidWorker(Client|Transport)\.ts$)/, includeDependenciesRecursively: false },
            { name: 'geometry-result-protocol', test: /src[\\/](?:services|kernel)[\\/]geometryWorkerProtocol(?:[\\/]|\.ts$)/, includeDependenciesRecursively: false },
            // Cache the viewport state owner and its pure helpers together.
            // Their dependencies keep their existing kernel/runtime groups.
            { name: 'direct-viewport', test: /src[\\/]features[\\/]directModeler[\\/](useViewportLayerAndPolygons(?:[\\/]|\.ts$)|helpers\.ts$)/, includeDependenciesRecursively: false },
            { name: 'direct-commands', test: /src[\\/]features[\\/]directModeler[\\/]use(CommandPalette|Primitives)\.ts$/, includeDependenciesRecursively: false },
            { name: 'direct-inspection', test: /src[\\/]features[\\/]directModeler[\\/]use(Measurements|Diagnostics|SourceBodyTools)\.ts$/, includeDependenciesRecursively: false },
            { name: 'direct-document', test: /src[\\/]features[\\/]directModeler[\\/]use(DraftPersistence|FileExchange|DisplayAndSnapQueues)\.ts$/, includeDependenciesRecursively: false },
            { name: 'sweep-viewport', test: /src[\\/](kernel[\\/]sweep[\\/]viewport[\\/]|components[\\/]SweepEvidenceStatus\.svt(?:\?|$))/, includeDependenciesRecursively: false },
            { name: 'runout-controls', test: /src[\\/]components[\\/]RunoutControls\.svt(?:\?|$)/, includeDependenciesRecursively: false },
            { name: 'round-solid-options', test: /src[\\/](components[\\/]RoundSolidOptions\.svt(?:\?|$)|app[\\/]primitiveCreationError\.ts$)/, includeDependenciesRecursively: false },
            { name: 'sweep-viewport-evidence', test: /src[\\/]kernel[\\/]sweepViewportEvidence\.ts$/, includeDependenciesRecursively: false },
            { name: 'rush-frontend', test: /src[\\/]language[\\/]rushFrontend\.ts$/ },
            // The declarative command inventory is shared by the entry and help panels.
            // Result validation is shared by the CAD client and worker adapters.
            // Keep its dependencies independently cacheable instead of merging
            // the full validator into the client lifecycle chunk.
            { name: 'main-solid-protocol', test: /src[\\/](?:services|kernel)[\\/]mainSolidProtocol\.ts$/, includeDependenciesRecursively: false },
            { name: 'main-solid-results', test: /src[\\/](?:services|kernel)[\\/]mainSolidProtocol[\\/]mainSolidResult\.ts$/, includeDependenciesRecursively: false },
            { name: 'cad-validators', test: /src[\\/]kernel[\\/](solid(Distance|SelfIntersection|FaceContacts|BoundaryAgreement|WholeWall|MaterialVolume|MaterialWall)|nurbs(OffsetContactQualification|OffsetEnvelopeFit|OffsetDeviation|ProfileBridgeChords)|expressionShell(Inspection)?|sourceBody(Archive)?)\.ts$/, includeDependenciesRecursively: false },
            { name: 'command-registry', test: /src[\\/]app[\\/]commandRegistry(?:[\\/]|\.ts$)/, includeDependenciesRecursively: false },
            { name: 'solid-draft-storage', test: /src[\\/]kernel[\\/]solidDraft(Head)?Store\.ts$/ },
            { name: 'directBodies', test: /src[\\/]app[\\/]directBodiesScad\.ts$/ },
            { name: 'editor-controls', test: /src[\\/](composables[\\/]useEditor(Formatting|Resize)|language[\\/](codeFormat|editorBlocks))\.ts$/ },
            // Keep the Vue facade and its script/template submodules together.
            // Splitting only the facade creates a cyclic, uninitialized export.
            { name: 'main-sketch-tools', test: /src[\\/]features[\\/]MainSketchTools\.svt(?:\?|$)/, includeDependenciesRecursively: false },
            {
              // Direct-modeling helpers are shared by lazy CAD panels; they must
              // not capture the geometry kernel they reference.
              name: 'direct-modeling',
              test: /src[\\/]app[\\/]direct(Modeling|SolidTools|ProfileTools|SketchGeometry|ModelingTools)\.ts$/,
              includeDependenciesRecursively: false,
            },
            { name: 'solid-gpu-view', test: /src[\\/]services[\\/]solidGpuView/ },
            { name: 'surface-selection', test: /src[\\/]services[\\/]meshSurfaceGroups/ },
            { name: 'parser', test: /src[\\/]services[\\/]openscadParser|src[\\/]parser[\\/]/ },
            // Live CSG preview lowering is loaded on first edit; keep it with its compiler, not in the renderer.
            { name: 'csg-preview-parse', test: /src[\\/]services[\\/](gpuCsgParse|openscadCompiler)\.ts$/ },
            // Keep independent GPU preview and compute passes out of renderer control code.
            { name: 'renderer-gpu-passes', test: /src[\\/]render[\\/](gpu[A-Z][A-Za-z]*\.ts$|framePassEncoder[\\/])|crates[\\/]compute-core[\\/]shaders[\\/]/, includeDependenciesRecursively: false },
            { name: 'renderer-resources', test: /src[\\/]render[\\/]((pipelineFactory|textureResources|uniformFill)\.ts$|shaders[\\/])/, includeDependenciesRecursively: false },
            { name: 'renderer', test: /src[\\/]render[\\/]webgpuRenderer\.ts$/, includeDependenciesRecursively: false },
            { name: 'zod', test: /node_modules[\\/]zod/ },
            { name: 'svet', test: /src[\\/]forma[\\/]svet/ },
          ],
        },
      },
    },
  },
})
