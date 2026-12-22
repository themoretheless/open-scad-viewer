/* global SESSION_TOKEN, mountWindow */
/* eslint-disable-next-line @typescript-eslint/no-unused-vars -- referenced by window.mjs when serve.mjs concatenates window.mjs + client.mjs */
import { setCatalog, sceneFor } from 'virtual:solid-preview'
async function request(body) {
  const response = await fetch('/__solid_files', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-Forma-Session': SESSION_TOKEN },
    body: JSON.stringify(body),
  })
  const data = await response.json()
  if (!response.ok) throw Error(data.error)
  return data
}
const base = await request({})
export const initial = { ...base }

export function connect(state, coordinator, compile, status) {
  const { selectFile, followSelection, update: renderWindow } = mountWindow()
  let generation = 0
  async function refreshCatalog() {
    const id = ++generation
    const data = await request({ states: true })
    if (id !== generation || state.files !== files) return
    setCatalog(data)
    compile()
    followSelection()
  }
  const open = coordinator.open
  // Only explicit navigation follows the file. Disk refreshes preserve a manually selected window.
  coordinator.open = path => {
    const needsCompile = path.endsWith('.ui') && !path.endsWith('.design.ui') && state.entry !== path
    if (needsCompile) {
      state.entry = path
      state.scenario = 0
    }
    selectFile(path)
    open(path)
    if (needsCompile) compile()
  }
  function refresh(changed) {
    if (changed.includes(state.active)) open(state.active)
    compile()
  }
  const files = state.files
  refreshCatalog().catch(console.warn)
  let busy = false,
    queued = null
  const dirty = () => Object.keys(base).filter(name => files[name] !== base[name])
  async function sync(save = false) {
    if (state.files !== files) return
    if (busy) {
      queued = save || queued === true
      return
    }
    busy = true
    try {
      const edits = save ? dirty().map(name => ({ name, before: base[name], text: files[name] })) : []
      const changes = await request({ edits, revision })
      if (state.files !== files) return
      for (const { name, text } of edits) base[name] = text
      const updated = []
      let conflict
      for (const [name, text] of Object.entries(changes.files ?? {})) {
        if (text === base[name]) continue
        if (files[name] !== base[name] && files[name] !== text) {
          conflict = name
          continue
        }
        base[name] = files[name] = text
        updated.push(name)
      }
      revision = conflict ? undefined : changes.revision
      const changedFiles = [...updated, ...edits.map(e => e.name)]
      if (changedFiles.some(name => /\.(ui|json|html)$/.test(name))) renderWindow(changedFiles)
      if (changedFiles.some(name => name.endsWith('.json'))) refreshCatalog().catch(console.warn)
      if (updated.length) refresh(updated)
      if (conflict) throw Error('Конфликт: ' + conflict)
      if (Object.keys(files).some(name => !Object.hasOwn(base, name))) throw Error('Новые файлы только в браузере')
      if (!dirty().length) status('saved', 'На диске')
    } catch (error) {
      status('unsaved', 'Не записано · ' + error.message)
    } finally {
      busy = false
      if (queued !== null) {
        const next = queued
        queued = null
        sync(next)
      }
    }
  }
  let revision
  const changed = () => sync()
  const failed = () => status('unsaved', 'Наблюдение за диском прервано')
  const hot = import.meta.hot
  hot.on('solid:changed', changed)
  hot.on('solid:watch-error', failed)
  hot.on('vite:ws:connect', changed)
  // Close the gap between the initial snapshot and listener registration.
  changed()
  window.addEventListener('beforeunload', event => {
    if (state.files === files && dirty().length) {
      event.preventDefault()
      event.returnValue = ''
    }
  })
  hot.dispose(() => {
    hot.off('solid:changed', changed)
    hot.off('solid:watch-error', failed)
    hot.off('vite:ws:connect', changed)
  })
  return () => {
    if (state.files === files) {
      status('changed', 'Запись…')
      sync(true)
    }
  }
}
