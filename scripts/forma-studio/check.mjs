import fs from 'node:fs'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import os from 'node:os'
import path from 'node:path'
import assert from 'node:assert/strict'
import test from 'node:test'
import { formatSource } from '../../../forma/src/compiler/language.js'
import { disk } from './disk.mjs'
import { previewFiles, previewState, setCatalog } from './preview.mjs'
import { createComponentCompiler } from '../../../forma/src/compiler/components.js'
import { materializeTheme } from '../../../forma/crates/forma/controls/tokens.js'
import init, { Runtime, text_metrics } from '../../../forma/public/vector-pkg/forma.js'
await init({
  module_or_path: fs.readFileSync(new URL('../../../forma/public/vector-pkg/forma_bg.wasm', import.meta.url)),
})
const files = disk(fs.realpathSync(new URL('../../forma-studio', import.meta.url))).snapshot()
const native = process.env.STUDIO_NATIVE === '1'
if (native) {
  const binary = fileURLToPath(new URL('../../forma-studio/target/debug/openscad-forma-studio', import.meta.url))
  const input = JSON.stringify(
    Object.fromEntries(
      Object.entries(files)
        .filter(([key]) => key.startsWith('project/') && /\.(ui|json)$/.test(key))
        .map(([key, value]) => [key.endsWith('.ui') ? path.basename(key) : key, value]),
    ),
  )
  const catalog = JSON.parse(execFileSync(binary, ['studio-states'], { input }))
  setCatalog(catalog)
  test('native scenes cover all native templates', () => {
    for (const name of Object.keys(files)
      .map(f => path.basename(f))
      .filter(f => /^Native.*\.ui$/.test(f)))
      assert.ok(catalog[name]?.scene, name)
    assert.equal(catalog['NativeExportModal.ui'].scene, 'openExportDialog')
    assert.equal(catalog['NativeSlotDimensions.ui'].scene, 'slot')
    assert.ok(catalog['EdgeChoices.ui'].state.items.length > 0)
  })
  for (const scene of new Set(
    Object.values(catalog)
      .map(e => e.scene)
      .filter(Boolean),
  ))
    test('window ' + scene, () => {
      const png = execFileSync(binary, ['studio-preview', scene], { input, maxBuffer: 10000000 })
      assert.equal(png.toString('ascii', 1, 4), 'PNG')
      assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [1280, 800])
    })
}
const compileComponents = createComponentCompiler()
const controls = new URL('../../../forma/crates/forma/controls/', import.meta.url)
for (const dir of ['components', 'assets'])
  for (const name of fs.readdirSync(new URL(dir, controls))) {
    const file = new URL(dir + '/' + name, controls)
    if (fs.statSync(file).isFile()) files[dir + '/' + name] = fs.readFileSync(file, 'utf8')
  }
Object.assign(
  files,
  materializeTheme(Object.fromEntries(Object.entries(files).filter(([k]) => k.startsWith('components/'))), 'dark'),
)
for (const entry of Object.keys(files).filter(p => p.startsWith('project/') && p.endsWith('.ui'))) {
  const name = entry.split('/').at(-1).slice(0, -3)
  test(name, () => {
    assert.equal(formatSource(files[entry]), files[entry])
    const linked = compileComponents(previewFiles(files, entry), entry, previewState(files, entry), {
      measureText: text_metrics,
    })
    const runtime = Runtime.from_component(linked.source, linked.template)
    try {
      const width = Math.ceil(runtime.render_width()),
        height = Math.ceil(runtime.render_height())
      assert.ok(width > 0 && height > 0)
      if (name === 'ShellActions') assert.deepEqual([width, height], [412, 28])
      if (name === 'HistoryTools') assert.deepEqual([width, height], [64, 28])
      const pixels = runtime.pixels(width, height, 1)
      assert.equal(pixels.length, width * height * 4)
      assert.ok(
        pixels.some((value, index) => value !== pixels[index % 4]),
        'Uniform preview: ' + entry,
      )
    } finally {
      runtime.free()
    }
    if (name === 'ExportFormats') {
      assert.match(linked.source, /width: 600; height: 156/)
      for (const id of ['stl', 'stl_binary', '3mf', 'obj', 'ply', 'off', 'amf'])
        assert.ok(linked.source.includes('/' + id + "'"))
    }
    if (name === 'WorkspaceOverlay') {
      if (native) {
        assert.match(linked.source, /width: 1280; height: 800/)
        assert.match(linked.source, /key: 'palette-background'; x: 78; y: 40/)
      } else {
        assert.match(linked.source, /width: 880; height: 500/)
        assert.match(linked.source, /key: 'palette-background'; x: 200; y: 110/)
        assert.match(linked.template, /background: #00000066/)
      }
      const plain = compileComponents(previewFiles(files, entry), entry, {
        ...previewState(files, entry),
        backdrop: false,
      })
      Runtime.from_component(plain.source, plain.template).free()
      assert.doesNotMatch(plain.source, /palette-dismiss/)
    }
    if (name === 'HistoryTools') assert.match(linked.source, /history-undo/)
  })
}
test('disk roundtrip and conflict protection', t => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'solid-test-')))
  t.after(() => fs.rmSync(root, { recursive: true, force: true }))
  for (const dir of ['project/shell', 'src']) fs.mkdirSync(path.join(root, dir), { recursive: true })
  const name = 'project/shell/WorkbenchShell.ui'
  for (const file of [name, 'Cargo.toml', 'build.rs']) fs.writeFileSync(path.join(root, file), 'before')
  const store = disk(root)
  store.save({ name, before: 'before', text: 'editor' })
  const file = path.join(root, name)
  assert.equal(fs.readFileSync(file, 'utf8'), 'editor')
  fs.writeFileSync(file, 'external')
  assert.equal(store.snapshot()[name], 'external')
  assert.throws(() => store.save({ name, before: 'editor', text: 'stale' }), /Конфликт/)
  assert.equal(fs.readFileSync(file, 'utf8'), 'external')
  assert.throws(() => store.save({ name: '../outside', before: '', text: 'x' }))
  fs.unlinkSync(file)
  fs.symlinkSync(path.join(root, 'build.rs'), file)
  assert.throws(() => store.save({ name, before: 'before', text: 'x' }))
})

test('watch nested UI, JSON and HTML edits including atomic saves', { timeout: 5000 }, async t => {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'solid-watch-')))
  t.after(() => fs.rmSync(root, { recursive: true, force: true }))
  for (const dir of ['project/shell', 'src']) fs.mkdirSync(path.join(root, dir), { recursive: true })
  const names = ['project/shell/WorkbenchShell.ui', 'project/shell/data.json', 'project/shell/view.html']
  for (const file of [...names, 'Cargo.toml', 'build.rs']) fs.writeFileSync(path.join(root, file), 'before')
  const store = disk(root)
  let notify, fail
  const stop = store.watch(
    () => notify(),
    error => fail(error),
  )
  t.after(stop)
  for (const name of names) {
    for (const text of ['external', 'atomic']) {
      const event = new Promise((resolve, reject) => {
        notify = resolve
        fail = reject
      })
      if (text === 'external') fs.writeFileSync(path.join(root, name), text)
      else store.save({ name, before: 'external', text })
      await event
      assert.equal(store.snapshot()[name], text)
    }
  }
})
