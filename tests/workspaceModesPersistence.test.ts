import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick, ref } from 'svet'
import { useWorkspaceModes } from '../src/composables/useWorkspaceModes'

describe('useWorkspaceModes persistence and mode switching', () => {
  const store = new Map<string, string>()

  beforeEach(() => {
    store.clear()
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => {
        store.set(key, String(value))
      },
      removeItem: (key: string) => {
        store.delete(key)
      },
      clear: () => {
        store.clear()
      },
      key: (index: number) => [...store.keys()][index] ?? null,
      get length() {
        return store.size
      },
    })
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  function createModes() {
    return useWorkspaceModes({
      code: ref('cube(10);'),
      fileName: ref('skadis-voronoi-2u-stack.scad'),
      lang: ref<'ru' | 'en'>('ru'),
      error: ref(''),
      sceneMeshes: () => [],
    })
  }

  it('defaults to Solid with the source drawer closed when storage is empty', () => {
    const modes = createModes()
    expect(modes.directModelerOpen.value).toBe(true)
    expect(modes.meshModelerOpen.value).toBe(false)
    expect(modes.editorOpen.value).toBe(false)
    expect(modes.workspaceMode.value).toBe('solid')
  })

  it('returns to Solid when the source of a group is left, built or not', () => {
    const modes = createModes()
    modes.openGroupEditor({ name: 'g', source: 'cube(1);', replaces: null })
    expect(modes.editorOpen.value).toBe(true)
    modes.groupEdit.value = null
    expect(modes.editorOpen.value).toBe(false)
    expect(modes.directModelerOpen.value).toBe(true)

    // A drawer that was open before the group stays open after it.
    modes.editorOpen.value = true
    modes.openGroupEditor({ name: 'g', source: 'cube(1);', replaces: null })
    modes.groupEdit.value = null
    expect(modes.editorOpen.value).toBe(true)
  })

  it('persists source drawer and workspace mode across page reloads, and closes the source drawer when switching to Solid or Mesh', async () => {
    const first = createModes()
    first.editorOpen.value = true
    await nextTick()
    expect(store.get('scad-editor-open')).toBe('true')

    const reloadedInCode = createModes()
    expect(reloadedInCode.editorOpen.value).toBe(true)
    expect(reloadedInCode.directModelerOpen.value).toBe(true)

    reloadedInCode.openWorkspaceMode('mesh')
    await nextTick()
    expect(reloadedInCode.editorOpen.value).toBe(false)
    expect(reloadedInCode.meshModelerOpen.value).toBe(true)
    expect(reloadedInCode.directModelerOpen.value).toBe(false)

    const reloadedInMesh = createModes()
    expect(reloadedInMesh.editorOpen.value).toBe(false)
    expect(reloadedInMesh.meshModelerOpen.value).toBe(true)
    expect(reloadedInMesh.directModelerOpen.value).toBe(false)

    reloadedInMesh.editorOpen.value = true
    await nextTick()
    reloadedInMesh.openWorkspaceMode('solid')
    await nextTick()
    expect(reloadedInMesh.editorOpen.value).toBe(false)
    expect(reloadedInMesh.directModelerOpen.value).toBe(true)
    expect(reloadedInMesh.meshModelerOpen.value).toBe(false)
  })

  it('does not persist temporary Solid group source editing as global source drawer state', async () => {
    const modes = createModes()
    expect(modes.editorOpen.value).toBe(false)
    modes.openGroupEditor({ name: 'Bracket', source: 'cube(5);', replaces: 'Bracket' })
    await nextTick()
    expect(modes.editorOpen.value).toBe(true)
    expect(modes.groupEdit.value?.name).toBe('Bracket')

    const reloaded = createModes()
    expect(reloaded.editorOpen.value).toBe(false)
  })
})
