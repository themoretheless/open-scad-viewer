import { packFormaSolid } from './scripts/pack-forma-solid.mjs'
import { compactRuntimeChunks } from './scripts/compact-runtime-chunks.mjs'
import { defineConfig } from 'vite'
import { svetPlugin } from './scripts/svet-vite-plugin.mjs'
import { compactWgslPlugin } from './scripts/compact-wgsl.mjs'
import { localEditorBridge } from './scripts/local-editor-bridge.ts'
import { pwaBuildPlugin } from './scripts/pwa-build.mjs'

// The same node factories serve standalone Rush graphs and mixed mesh scenes.
// Keep them independent of the graph traversal and its per-document cache.
const nurbsNodes =
  /src[\\/]language[\\/]rushGraphNurbsKernel[\\/](directEdits|retainedEdits|approximateEdits|buildNativePrimitive|selectBrepEdges|buildDirectMiterNode|buildProgressiveSweepNode)\.ts$/

// Keep readable names for budgeted payloads and workers; content hashes identify
// smaller lazy chunks without repeating long module names in every import URL.
function runtimeChunkFileName(chunk: { name: string }) {
  return /bytes|\.worker$|^(index|renderer|DirectModeler|MainModelingTools|codemirrorView|geometryBuildEngine|profileIntersections|wasmStreaming|workerHandlerRuntime|parser|geometryExecution|rushGraphNurbsKernel|meshTopology)$/.test(
    chunk.name,
  )
    ? 'assets/[name]-[hash].js'
    : 'assets/[hash].js'
}

// Split the heavy, independent subsystems into their own chunks so the parser,
// renderer, and exporters aren't all forced into the main entry chunk.
// Native rolldown codeSplitting groups: matched modules are captured without
// their dependencies, so lazy groups never drag the geometry kernel into the
// entry preload list.
export default defineConfig({
  define: { __G1_SHARED_GEOMETRY_MODULE__: 'false' },
  plugins: [
    packFormaSolid(),
    compactWgslPlugin(),
    svetPlugin(),
    compactRuntimeChunks(),
    pwaBuildPlugin(),
    localEditorBridge(),
  ],
  worker: {
    plugins: () => [packFormaSolid(), compactRuntimeChunks()],
    format: 'es',
    rollupOptions: {
      output: {
        chunkFileNames(chunk) {
          if (/^(geometryBuildEngine|rushGraphNurbsKernel)$/.test(chunk.name)) return 'assets/worker-[name]-[hash].js'
          return runtimeChunkFileName(chunk)
        },
        manualChunks(id) {
          if (nurbsNodes.test(id)) return 'worker-nurbs-nodes'
          // The assembly exporter and the modeler worker use the same STEP
          // writer. Keep its unit conversion and record encoding together.
          if (/src[\\/]kernel[\\/]cadNurbsStep\.ts$/.test(id)) return 'worker-step-exchange'
          // Share decoder code on disk; each worker still owns its runtime state.
          if (/src[\\/]kernel[\\/](wasmPacking|wasmBase91|wasmBrotliPacking)\.ts$/.test(id))
            return 'worker-wasm-packing'
          if (id.includes('/src/forma/paletteKernelBytes.mjs')) return 'forma-palette-bytes'
          if (id.includes('/src/generated/geometry-kernels/bytes')) return 'geometry-kernel-bytes'
          if (id.includes('/src/generated/language-kernel/bytes')) return 'language-kernel-bytes'
          if (id.includes('/src/generated/harfbuzz/bytes')) return 'harfbuzz-bytes'
          if (id.includes('/src/generated/photogrammetry/bytes')) return 'photogrammetry-bytes'
          if (id.includes('/src/generated/wasm-brotli/bytes')) return 'wasm-brotli-bytes'
        },
      },
    },
  },
  build: {
    // The distribution verifier below owns explicit budgets for every large
    // chunk, including the packed geometry kernel.
    chunkSizeWarningLimit: 3_020,
    rollupOptions: {
      onwarn(warning, defaultWarn) {
        // Emscripten's browser bundle contains a dead Node.js fs branch. The
        // browser runtime supplies wasmBinary and never evaluates that path.
        if (
          warning.message.includes('Module "fs" has been externalized') &&
          warning.message.includes('harfbuzzjs/hb.js')
        )
          return
        defaultWarn(warning)
      },
      output: {
        chunkFileNames: runtimeChunkFileName,
        codeSplitting: {
          groups: [
            // Cache the runtime records separately from routing. The group must
            // hold every record the archive imports: one left in the routing chunk
            // makes the two chunks import each other and is undefined at startup.
            {
              name: 'geometryExecution',
              test: /src[\\/]core[\\/](?:geometryExecution[\\/]runtimeEvidenceByVersion|currentRuntimeGeometryEvidence|runtimeApiEvidence|runtimeGeometryEvidenceV\d+)\.ts$/,
              includeDependenciesRecursively: false,
            },
            { name: 'nurbs-nodes', test: nurbsNodes, includeDependenciesRecursively: false },
            // Shared project data must initialize before both the shell and lazy CAD panels.
            {
              name: 'solid-project',
              test: /forma-studio[\\/]project[\\/]/,
              includeDependenciesRecursively: false,
              priority: 50,
            },
            {
              name: 'forma-palette-bytes',
              test: /src[\\/]forma[\\/]paletteKernelBytes\.mjs$/,
              includeDependenciesRecursively: false,
              priority: 45,
            },
            // Shared shell translations and helpers have their own cacheable module.
            // Keep their dependencies in their existing groups.
            { name: 'app-shell', test: /src[\\/]appHelpers\.ts$/, includeDependenciesRecursively: false },
            // Keep the eager translation table and its dictionaries in one chunk.
            {
              name: 'app-translations',
              test: /src[\\/]i18n[\\/]appStrings(?:[\\/]|\.ts$)/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'forma-ui',
              test: /src[\\/](forma[\\/].+\.ts|ui[\\/].+\.ui|components[\\/]FormaRegion\.svt)/,
              includeDependenciesRecursively: false,
            },
            { name: 'geometry-kernel-bytes', test: /src[\\/]generated[\\/]geometry-kernels[\\/]bytes/ },
            { name: 'language-kernel-bytes', test: /src[\\/]generated[\\/]language-kernel[\\/]bytes/ },
            { name: 'harfbuzz-bytes', test: /src[\\/]generated[\\/]harfbuzz[\\/]bytes/ },
            { name: 'photogrammetry-bytes', test: /src[\\/]generated[\\/]photogrammetry[\\/]bytes/ },
            { name: 'wasm-brotli-bytes', test: /src[\\/]generated[\\/]wasm-brotli[\\/]bytes/ },
            { name: 'vr-core-bytes', test: /src[\\/]generated[\\/]vr-core[\\/]bytes/ },
            // Shared by the entry graph (photogrammetry loader) and lazy language
            // chunks; without its own chunk it drags the geometry kernel into
            // the entry preload list.
            {
              name: 'binary-codec',
              test: /(src[\\/]core[\\/](sha256|valueBinaryCodec)\.ts|src[\\/]kernel[\\/](wasmPacking|wasmBase91)\.ts)$/,
            },
            // The entry graph needs only this regex; keep it out of the lazy
            // compiler chunk so the geometry kernel is not preloaded.
            { name: 'detect', test: /src[\\/]services[\\/]rushFrontendDetect\.ts$/ },
            // WASM host plumbing is shared by every kernel. Grouped with the
            // compiler it would pull the language kernel into the entry preload.
            { name: 'wasm-host', test: /src[\\/]kernel[\\/](wasmHost|wasmBrotliPacking|readExactWasmResponse)\.ts$/ },
            // Keep the two worker result protocols as separate shared contracts.
            {
              name: 'cad-result-protocol',
              test: /src[\\/](?:services|kernel)[\\/](mainSolidProtocol(?:[\\/]|\.ts$)|mainSolidWorker(Client|Transport)\.ts$)/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'geometry-result-protocol',
              test: /src[\\/](?:services|kernel)[\\/]geometryWorkerProtocol(?:[\\/]|\.ts$)/,
              includeDependenciesRecursively: false,
            },
            // Reconstruction and implicit fields have independent entry
            // points and share the polygon transport with other consumers.
            {
              name: 'surface-reconstruction',
              test: /src[\\/]kernel[\\/]geometry[\\/](sdf|subdivision|reconstruction)\.ts$/,
              includeDependenciesRecursively: false,
            },
            // Cache the viewport state owner and its pure helpers together.
            // Their dependencies keep their existing kernel/runtime groups.
            {
              name: 'direct-viewport',
              test: /src[\\/]features[\\/]directModeler[\\/](useViewportLayerAndPolygons(?:[\\/]|\.ts$)|helpers\.ts$)/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'direct-step',
              test: /src[\\/]features[\\/]directModeler[\\/]use(SolidStepTools|StepImport)\.ts$/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'direct-commands',
              test: /src[\\/]features[\\/]directModeler[\\/]use(CommandPalette|Primitives)\.ts$/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'runout-controls',
              test: /src[\\/]components[\\/]RunoutControls\.svt(?:\?|$)/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'round-solid-options',
              test: /src[\\/](components[\\/]RoundSolidOptions\.svt(?:\?|$)|services[\\/]primitiveCreationError\.ts$)/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'sweep-viewport-evidence',
              test: /src[\\/]services[\\/]sweepViewportEvidence\.ts$/,
              includeDependenciesRecursively: false,
            },
            { name: 'rush-frontend', test: /src[\\/]services[\\/]rushFrontend\.ts$/ },
            // The declarative command inventory is shared by the entry and help panels.
            // Result validation is shared by the CAD client and worker adapters.
            // Keep its dependencies independently cacheable instead of merging
            // the full validator into the client lifecycle chunk.
            {
              name: 'main-solid-protocol',
              test: /src[\\/](?:services|kernel)[\\/]mainSolidProtocol\.ts$/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'main-solid-results',
              test: /src[\\/](?:services|kernel)[\\/]mainSolidProtocol[\\/]mainSolidResult\.ts$/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'cad-validators',
              test: /src[\\/]services[\\/](solid(Distance|SelfIntersection|FaceContacts|BoundaryAgreement|WholeWall|MaterialVolume|MaterialWall)|nurbs(OffsetContactQualification|OffsetEnvelopeFit|OffsetDeviation|ProfileBridgeChords)|expressionShell(Inspection)?|sourceBody(Archive)?)\.ts$/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'command-registry',
              test: /src[\\/]services[\\/]commandRegistry\.ts$/,
              includeDependenciesRecursively: false,
            },
            { name: 'solid-draft-storage', test: /src[\\/]services[\\/]solidDraft(Head)?Store\.ts$/ },
            { name: 'directBodies', test: /src[\\/]services[\\/]directBodiesScad\.ts$/ },
            {
              name: 'editor-controls',
              test: /src[\\/](composables[\\/]useEditor(Formatting|Resize)|services[\\/](codeFormat|editorBlocks))\.ts$/,
            },
            // Keep the Vue facade and its script/template submodules together.
            // Splitting only the facade creates a cyclic, uninitialized export.
            {
              name: 'main-sketch-tools',
              test: /src[\\/]features[\\/]MainSketchTools\.svt(?:\?|$)/,
              includeDependenciesRecursively: false,
            },
            {
              // Direct-modeling helpers are shared by lazy CAD panels; they must
              // not capture the geometry kernel they reference.
              name: 'direct-modeling',
              test: /src[\\/]services[\\/]direct(Modeling|SolidTools|ProfileTools|SketchGeometry|ModelingTools)\.ts$/,
              includeDependenciesRecursively: false,
            },
            { name: 'solid-gpu-view', test: /src[\\/]services[\\/]solidGpuView/ },
            { name: 'surface-selection', test: /src[\\/]services[\\/]meshSurfaceGroups/ },
            { name: 'parser', test: /src[\\/]services[\\/]openscadParser|src[\\/]parser[\\/]/ },
            // Live CSG preview lowering is loaded on first edit; keep it with its compiler, not in the renderer.
            { name: 'csg-preview-parse', test: /src[\\/]services[\\/](gpuCsgParse|openscadCompiler)\.ts$/ },
            // Shader sources and uniform layouts are read while the render modules load. They
            // import nothing else, so in a chunk of their own they are ready before any reader.
            {
              name: 'renderer-shaders',
              priority: 35,
              test: /src[\\/]render[\\/]shaders[\\/]/,
              includeDependenciesRecursively: false,
            },
            // Keep independent GPU preview and compute passes out of renderer control code.
            {
              name: 'renderer-gpu-passes',
              priority: 30,
              test: /src[\\/]render[\\/](gpu[A-Z][A-Za-z]*|webgpuRenderer[\\/]gpuPasses)\.ts$|crates[\\/]compute-core[\\/]shaders[\\/]/,
              includeDependenciesRecursively: false,
            },
            {
              name: 'renderer-resources',
              priority: 30,
              test: /src[\\/]render[\\/](pipelineFactory|textureResources|uniformFill)\.ts$/,
              includeDependenciesRecursively: false,
            },
            { name: 'renderer', test: /src[\\/]render[\\/]webgpuRenderer/, includeDependenciesRecursively: false },
            { name: 'zod', test: /node_modules[\\/]zod/ },
            { name: 'svet', test: /src[\\/]forma[\\/]svet/ },
          ],
        },
      },
    },
  },
})
