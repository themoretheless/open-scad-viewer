import fs from 'node:fs'
import path from 'node:path'
import { randomUUID } from 'node:crypto'

export function disk(root) {
  const allowed = new Map()
  function scan(dir) {
    for (const item of fs.readdirSync(path.join(root, dir), { withFileTypes: true })) {
      const name = path.posix.join(dir, item.name)
      if (item.name.startsWith('.')) continue
      if (item.isDirectory()) scan(name)
      if (item.isFile() && /\.(ui|rs|json|svg|html)$/.test(name)) allowed.set(name, path.join(root, name))
    }
  }
  for (const name of ['project/shell/WorkbenchShell.ui', 'Cargo.toml', 'build.rs']) allowed.set(name, path.join(root, name))
  for (const dir of ['project', 'src']) scan(dir)
  const cache = new Map()
  function read(name) {
    const file = allowed.get(name)
    if (!file || fs.realpathSync(file) !== file || !fs.lstatSync(file).isFile())
      throw Error('Недоступный файл: ' + name)
    const s = fs.statSync(file)
    const key = [s.ino, s.ctimeMs, s.size].join(':')
    if (cache.get(name)?.key !== key) cache.set(name, { key, text: fs.readFileSync(file, 'utf8') })
    return cache.get(name).text
  }
  function save({ name, before, text }) {
    if (typeof text !== 'string' || typeof before !== 'string') throw Error('Неверные данные')
    const current = read(name)
    if (current === text) return
    if (current !== before) throw Error('Конфликт: ' + name)
    const file = allowed.get(name)
    const tmp = path.join(path.dirname(file), '.forma-' + randomUUID())
    fs.writeFileSync(tmp, text, { flag: 'wx', mode: fs.statSync(file).mode })
    try {
      if (read(name) !== before) throw Error('Конфликт: ' + name)
      fs.renameSync(tmp, file)
    } finally {
      fs.rmSync(tmp, { force: true })
    }
  }
  // Watch directories so an editor replacing a file by rename doesn't detach the watch.
  function watch(notify, onError) {
    const directories = new Set([...allowed.values()].map(file => path.dirname(file)))
    const watchers = []
    let pending
    function close() {
      clearTimeout(pending)
      for (const watcher of watchers) watcher.close()
    }
    try {
      for (const dir of directories) {
        const watcher = fs.watch(dir, (_, file) => {
          if (file && !allowed.has(path.relative(root, path.join(dir, file)).split(path.sep).join('/'))) return
          clearTimeout(pending)
          pending = setTimeout(notify, 35)
        })
        watchers.push(watcher)
        watcher.on('error', onError)
      }
    } catch (error) {
      close()
      throw error
    }
    return close
  }
  return { watch, save, snapshot: () => Object.fromEntries([...allowed.keys()].map(name => [name, read(name)])) }
}
