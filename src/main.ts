import { createApp, markRaw } from 'svet'
import { sourceFileExtension } from './language/rushFrontendDetect'
import App from './App.svt'
import { DEFAULT_EXAMPLE_SOURCE } from './data/examples'
import { storageGet, storageGetEnum, storageKeys, storageRemove, storageSet } from './core/safeStorage'
import { resolveTheme, THEME_SELECTIONS, type ThemeSelection } from './app/themePreferences'
import { IndexedDbWorkspaceRepository } from './app/workspaceIndexedDb'
import { BrowserWorkspacePersistence } from './app/workspacePersistence'
import { readWorkspaceShareHash } from './app/workspaceShare'
import { setOptionalWasmCompiler } from './kernel/wasmCompilation'
import { compileStreamingWasm } from './kernel/wasmStreaming'
import { loadSolidActions } from './forma/solidActions.mjs'
import { installTestSeamHooks } from './dev/testSeam'

if (import.meta.env.DEV && new URLSearchParams(location.search).get('xrEmulator') === '1') {
  const { installVrEmulator } = await import('./dev/vrEmulator')
  installVrEmulator()
}

setOptionalWasmCompiler(compileStreamingWasm)
installTestSeamHooks()
const solidActionsReady = loadSolidActions()

// Apply the bounded built-in palette before the asynchronous workspace bootstrap.
const legacyThemeRaw = storageGet('scad-theme')
const legacyTheme: ThemeSelection = legacyThemeRaw === 'dark' || legacyThemeRaw === 'light' ? legacyThemeRaw : 'system'
const preVersionedTheme = storageGetEnum<ThemeSelection>('scad-theme-selection', THEME_SELECTIONS, legacyTheme)
const initialThemeSelection = storageGetEnum<ThemeSelection>('scad-theme-v1', THEME_SELECTIONS, preVersionedTheme)
const initialTheme = resolveTheme(initialThemeSelection, matchMedia('(prefers-color-scheme: dark)').matches)
document.documentElement.dataset.theme = initialTheme.scheme
document.documentElement.dataset.themePreset = initialThemeSelection
document.documentElement.style.colorScheme = initialTheme.scheme
for (const [token, value] of Object.entries(initialTheme.tokens)) {
  document.documentElement.style.setProperty(token, value)
}

const legacyStorage = {
  getItem: storageGet,
  setItem(key: string, value: string) {
    if (!storageSet(key, value)) throw new Error(`Could not persist ${key}`)
  },
  removeItem(key: string) {
    if (!storageRemove(key)) throw new Error(`Could not remove ${key}`)
  },
  keys: storageKeys,
}
const workspacePersistence = new BrowserWorkspacePersistence(new IndexedDbWorkspaceRepository(), legacyStorage)
const importedSource = readWorkspaceShareHash(location.hash)
const [bootstrap] = await Promise.all([
  workspacePersistence.initialize({
    fallbackSource: DEFAULT_EXAMPLE_SOURCE,
    importedSource,
    importedFileName: `shared-model${sourceFileExtension(importedSource ?? '')}`,
  }),
  solidActionsReady,
])

// A valid shared source remains recoverable in the URL until IndexedDB has
// committed it. localStorage-only fallback keeps the URL as a second copy.
const importedCommittedToIndexedDb = bootstrap.imported && bootstrap.durable && bootstrap.backend === 'indexeddb'
if (importedCommittedToIndexedDb) {
  history.replaceState(null, '', location.pathname + location.search)
}

createApp(App, {
  initialWorkspace: bootstrap.document,
  initialWorkspaceDurable: bootstrap.durable,
  initialSharedImportPending: bootstrap.imported && !importedCommittedToIndexedDb,
  workspacePersistence: markRaw(workspacePersistence),
}).mount('#app')
