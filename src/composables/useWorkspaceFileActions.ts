import { computed, onUnmounted, ref, type ComputedRef, type Ref, type ShallowRef } from 'svet'
import { useMainSolidTask } from '../features/useMainSolidTask'
import { createSolidPreviewWorker } from '../kernel/solidPreviewWorker'
import { downloadBlob, sanitizeFileName } from '../appHelpers'
import type { MeshData } from '../core/mesh'
import type { BuildPerformanceSample } from '../app/buildPerformance'
import { detectMeshImportFormat, type MeshExportFormat } from '../exchange/meshFormats'
import type { ExportMeshQualityPreset } from '../exchange/meshConvert'
import { deriveExportPartMetadataForDisplay } from '../exchange/meshExportAdapter'
import { buildZipArchive, type ZipArchiveEntry } from '../exchange/zipArchive'
import type { ExportScenePartTrace } from '../parser/types'
import { SOURCE_FILE_EXTENSION, withSourceExtension } from '../language/rushFrontendDetect'
import { MAX_WORKSPACE_FILE_NAME_LENGTH, MAX_WORKSPACE_SOURCE_LENGTH } from '../app/workspaceDocument'
import { encodeWorkspaceShare } from '../app/workspaceShare'

export interface UseWorkspaceFileActionsOptions {
  code: Ref<string>
  fileName: Ref<string>
  error: Ref<string>
  canExport: ComputedRef<boolean>
  sceneMeshes: ComputedRef<MeshData[]>
  /** Meshes shown in the viewport (hidden and non-isolated bodies removed); defaults to every scene mesh. */
  visibleMeshes?: () => readonly MeshData[]
  buildCounters: ShallowRef<{
    builds: number
    superseded: number
    workerStarts: number
    hardRestarts: number
  }>
  performanceSamples: ShallowRef<BuildPerformanceSample[]>
  markFitNextRender: () => void
  showNotice: (message: string) => void
  translate: (key: string) => string
}

export function useWorkspaceFileActions(options: UseWorkspaceFileActionsOptions) {
  const {
    code,
    fileName,
    error,
    canExport,
    sceneMeshes,
    buildCounters,
    performanceSamples,
    markFitNextRender,
    showNotice,
    translate,
  } = options

  const fileInputRef = ref<HTMLInputElement | null>(null)
  const convertInputRef = ref<HTMLInputElement | null>(null)
  const exportDialogOpen = ref(false)
  const additionalExportFormat = ref<MeshExportFormat>('stl_binary')
  const exportMeshQuality = ref<ExportMeshQualityPreset>('high')
  const exportSplitByGroups = ref(false)
  const exportAsZip = ref(true)
  const exportPartTraces = ref<ExportScenePartTrace[]>([])
  const exportElementCount = computed(() => sceneMeshes.value.filter(m => m.indices.length > 0).length)
  function resolveSplitGroup(
    entry: { name?: string | undefined; groupKey?: string | undefined; groupName?: string | undefined } | undefined,
    idx: number,
  ) {
    const elementName = entry?.name || `part_${idx + 1}`
    if (!entry?.groupKey && /hook/i.test(elementName)) {
      return { key: 'skadis_hooks', label: 'skadis_hooks', elementName }
    }
    const key = entry?.groupKey || elementName
    const label = entry?.groupName || elementName
    return { key, label, elementName }
  }

  const exportGroups = computed(() => {
    const nonEmpty = sceneMeshes.value.filter(m => m.indices.length > 0)
    if (nonEmpty.length === 0) return [] as Array<{ key: string; label: string; elements: string[] }>
    const meta = deriveExportPartMetadataForDisplay(nonEmpty, exportPartTraces.value)
    const groups = new Map<string, { key: string; label: string; elements: string[] }>()
    for (let i = 0; i < nonEmpty.length; i++) {
      const { key, label, elementName } = resolveSplitGroup(meta[i], i)
      let bucket = groups.get(key)
      if (!bucket) {
        bucket = { key, label, elements: [] }
        groups.set(key, bucket)
      }
      bucket.elements.push(elementName)
    }
    return [...groups.values()]
  })
  const exportGroupCount = computed(() => exportGroups.value.length)
  const conversionTask = useMainSolidTask(createSolidPreviewWorker())
  const conversionOperation = ref<'convert' | 'export'>('convert')
  const batchExportProgress = ref<{ completed: number; total: number } | null>(null)
  let batchExportCancelled = false
  const conversionPending = computed(() => conversionTask.pending.value || batchExportProgress.value !== null)
  const conversionProgress = computed(() => batchExportProgress.value ?? conversionTask.progress.value)
  let disposed = false
  onUnmounted(() => {
    disposed = true
    conversionTask.dispose()
  })

  /** Initial focus, the Tab trap and focus restore belong to the shared `Modal`. */
  function openExportDialog() {
    exportDialogOpen.value = true
    const src = code.value.trim()
    if (!src) {
      exportPartTraces.value = []
      return
    }
    void import('../kernel/geometryBuildEngine')
      .then(({ traceExportSceneParts }) => traceExportSceneParts(src))
      .then(traces => {
        if (!disposed) exportPartTraces.value = traces
      })
      .catch(() => {
        if (!disposed) exportPartTraces.value = []
      })
  }

  async function confirmExport() {
    exportDialogOpen.value = false
    await exportAdditionalMesh()
  }

  function triggerOpen() {
    fileInputRef.value?.click()
  }

  async function openSelectedFile(event: Event) {
    const input = event.target as HTMLInputElement
    const file = input.files?.[0]
    input.value = ''
    if (file) await openFile(file)
  }

  async function handleDrop(event: DragEvent) {
    const file = event.dataTransfer?.files?.[0]
    if (!file) return
    if (detectMeshImportFormat(file.name)) await convertFile(file)
    else await openFile(file)
  }

  function triggerConvert() {
    if (!conversionPending.value) convertInputRef.value?.click()
  }

  async function convertSelectedFile(event: Event) {
    const input = event.target as HTMLInputElement
    const file = input.files?.[0]
    input.value = ''
    if (file) await convertFile(file)
  }

  /** The whole conversion runs off the UI thread; only the current task may download. */
  async function convertFile(file: File) {
    if (disposed || conversionPending.value) return
    const target = additionalExportFormat.value
    try {
      const input = new Uint8Array(await file.arrayBuffer())
      if (disposed) return
      conversionOperation.value = 'convert'
      await conversionTask.run(
        { kind: 'meshConvert', fileName: file.name, input, target, options: {} },
        result => {
          downloadBlob(
            new Blob([result.data.slice().buffer as ArrayBuffer], { type: result.mimeType }),
            result.fileName,
          )
          showNotice(
            `${translate('converted')}: ${result.source.format.toUpperCase()} → ${result.format.toUpperCase()}`,
          )
        },
        caught => showNotice(caught instanceof Error ? caught.message : 'Conversion failed'),
      )
    } catch (caught) {
      if (!disposed) showNotice(caught instanceof Error ? caught.message : 'Conversion failed')
    }
  }

  function cancelConversion() {
    batchExportCancelled = true
    batchExportProgress.value = null
    conversionTask.cancel()
  }

  async function openFile(file: File) {
    if (file.size > MAX_WORKSPACE_SOURCE_LENGTH) {
      error.value = translate('fileTooLarge')
      return
    }
    const source = await file.text()
    if (source.length > MAX_WORKSPACE_SOURCE_LENGTH) {
      error.value = translate('fileTooLarge')
      return
    }
    code.value = source
    const requestedName = withSourceExtension(file.name, source)
    fileName.value = requestedName.slice(0, MAX_WORKSPACE_FILE_NAME_LENGTH)
    markFitNextRender()
    showNotice(translate('opened'))
  }

  function saveSource() {
    const blob = new Blob([code.value], { type: 'text/plain;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const link = document.createElement('a')
    link.href = url
    link.download = sanitizeFileName(fileName.value)
    link.click()
    URL.revokeObjectURL(url)
    showNotice(translate('saved'))
  }

  async function exportScene(target: MeshExportFormat, sourceExtension: RegExp) {
    if (disposed || conversionPending.value || !canExport.value) return
    const mesh = sceneMeshes.value,
      sourceName = fileName.value,
      stem = sanitizeFileName(sourceName).replace(sourceExtension, '') || 'model'
    conversionOperation.value = 'export'
    if (exportSplitByGroups.value) {
      const nonEmpty = mesh.filter(m => m.indices.length > 0)
      const traces =
        exportPartTraces.value.length > 0
          ? exportPartTraces.value
          : await (await import('../kernel/geometryBuildEngine')).traceExportSceneParts(code.value).catch(() => [])
      const meta = deriveExportPartMetadataForDisplay(nonEmpty, traces)
      const groups = new Map<string, { label: string; meshes: MeshData[] }>()
      for (let i = 0; i < nonEmpty.length; i++) {
        const { key, label: rawLabel } = resolveSplitGroup(meta[i], i)
        const label = sanitizeFileName(rawLabel).replace(/\.[^.]+$/, '') || `part_${i + 1}`
        let bucket = groups.get(key)
        if (!bucket) {
          bucket = { label, meshes: [] }
          groups.set(key, bucket)
        }
        bucket.meshes.push(nonEmpty[i]!)
      }
      if (groups.size > 1) {
        batchExportCancelled = false
        const packAsZip = exportAsZip.value
        const total = groups.size
        let exportedCount = 0
        const archiveEntries: ZipArchiveEntry[] = []
        batchExportProgress.value = { completed: 0, total }
        try {
          for (const group of groups.values()) {
            if (disposed || batchExportCancelled) break
            const groupStem = `${stem}-${group.label}`
            await conversionTask.run(
              {
                kind: 'meshExport',
                mesh: group.meshes,
                target,
                options: {
                  quality: 'viewport',
                  title: groupStem,
                },
              },
              artifact => {
                if (batchExportCancelled) return
                const entryName = `${groupStem}.${artifact.extension}`
                if (packAsZip) {
                  archiveEntries.push({
                    name: entryName,
                    data: artifact.data.slice(),
                  })
                } else {
                  downloadBlob(
                    new Blob([artifact.data.slice().buffer as ArrayBuffer], { type: artifact.mimeType }),
                    entryName,
                  )
                }
                exportedCount++
                batchExportProgress.value = { completed: exportedCount, total }
              },
              caught => showNotice(caught instanceof Error ? caught.message : 'Export failed'),
            )
          }
          if (packAsZip && !batchExportCancelled && archiveEntries.length > 0) {
            const zipBytes = buildZipArchive(archiveEntries)
            downloadBlob(new Blob([zipBytes.buffer as ArrayBuffer], { type: 'application/zip' }), `${stem}.zip`)
          }
        } finally {
          batchExportProgress.value = null
        }
        if (exportedCount > 0 && !batchExportCancelled) {
          showNotice(
            packAsZip ? `${translate('exported')} (${stem}.zip)` : `${translate('exported')} (${exportedCount})`,
          )
        }
        return
      }
    }
    await conversionTask.run(
      {
        kind: 'meshExport',
        mesh,
        target,
        options: {
          quality: exportMeshQuality.value,
          source: code.value,
          title: stem,
        },
      },
      artifact => {
        downloadBlob(
          new Blob([artifact.data.slice().buffer as ArrayBuffer], { type: artifact.mimeType }),
          `${stem}.${artifact.extension}`,
        )
        showNotice(translate('exported'))
      },
      caught => showNotice(caught instanceof Error ? caught.message : 'Export failed'),
    )
  }

  function exportAdditionalMesh() {
    return exportScene(additionalExportFormat.value, SOURCE_FILE_EXTENSION)
  }

  function exportStl() {
    return exportScene('stl_binary', SOURCE_FILE_EXTENSION)
  }

  function exportPerformance() {
    downloadBlob(
      new Blob(
        [
          JSON.stringify(
            {
              schemaVersion: 1,
              recordedAt: new Date().toISOString(),
              frameBoundary: 'GPU queue submission, not display presentation or GPU completion',
              counters: buildCounters.value,
              samples: performanceSamples.value,
            },
            null,
            2,
          ),
        ],
        { type: 'application/json' },
      ),
      'build-performance.json',
    )
  }

  function exportObj() {
    return exportScene('obj', SOURCE_FILE_EXTENSION)
  }

  /** Binary glTF of the visible bodies with their colours and materials. */
  async function exportGlb() {
    if (disposed || !canExport.value) return
    const meshes = options.visibleMeshes?.() ?? sceneMeshes.value
    if (!meshes.length) return
    const currentCode = code.value
    const stem = sanitizeFileName(fileName.value).replace(SOURCE_FILE_EXTENSION, '') || 'model'
    // The encoder serves only this command, so it loads on first use instead of at startup.
    const [{ encodeGlb }, { traceExportSceneParts }, { deriveExportPartMetadataForDisplay }] = await Promise.all([
      import('../exchange/glbExport'),
      import('../kernel/geometryBuildEngine'),
      import('../exchange/meshExportAdapter'),
    ])
    if (disposed) return
    const traces = currentCode.trim() ? await traceExportSceneParts(currentCode) : []
    const partMeta = deriveExportPartMetadataForDisplay(meshes, traces)
    const names = partMeta.map(m =>
      !m.groupKey && m.groupName && m.groupName !== m.name ? `${m.groupName}/${m.name}` : m.name,
    )
    const groups = partMeta.map(m => (m.groupKey ? { key: m.groupKey, name: m.groupName ?? 'assembly' } : undefined))
    const data = encodeGlb(meshes, { names, groups })
    downloadBlob(new Blob([data.buffer as ArrayBuffer], { type: 'model/gltf-binary' }), `${stem}.glb`)
  }

  async function shareSource() {
    const url = new URL(window.location.href)
    url.hash = `code=${encodeWorkspaceShare(code.value)}`
    history.replaceState(null, '', url)
    try {
      await navigator.clipboard.writeText(url.toString())
      showNotice(translate('copied'))
    } catch {
      showNotice(translate('copyFailed'))
    }
  }

  return {
    fileInputRef,
    convertInputRef,
    exportDialogOpen,
    additionalExportFormat,
    exportMeshQuality,
    exportSplitByGroups,
    exportAsZip,
    exportElementCount,
    exportGroups,
    exportGroupCount,
    conversionPending,
    conversionProgress,
    conversionOperation,
    cancelConversion,
    openExportDialog,
    confirmExport,
    triggerOpen,
    openSelectedFile,
    handleDrop,
    triggerConvert,
    convertSelectedFile,
    convertFile,
    openFile,
    saveSource,
    exportAdditionalMesh,
    exportStl,
    exportPerformance,
    exportObj,
    exportGlb,
    shareSource,
  }
}
