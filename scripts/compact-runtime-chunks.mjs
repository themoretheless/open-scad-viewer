import { createHash, randomUUID } from 'node:crypto'
import { mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { availableParallelism } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { Worker } from 'node:worker_threads'
import { minify } from 'terser'

const CACHE_DIR = fileURLToPath(new URL('../node_modules/.cache/compact-runtime-chunks-v1', import.meta.url))
const WORKER_SCRIPT = `
import { parentPort } from 'node:worker_threads'
import { minify } from 'terser'
parentPort.on('message', async ({ id, code }) => {
  try {
    const res = await minify(code, { ecma: 2020, module: true, compress: { passes: 3 }, mangle: true, format: { comments: false } })
    parentPort.postMessage({ id, code: res.code })
  } catch (err) {
    parentPort.postMessage({ id, error: err instanceof Error ? err.message : String(err) })
  }
})
`

class TerserPool {
  constructor(size) {
    this.size = Math.max(1, size)
    this.workers = []
    this.idle = []
    this.queue = []
    this.pending = new Map()
    this.nextId = 1
  }
  spawn() {
    const worker = new Worker(WORKER_SCRIPT, { eval: true, inputType: 'module' })
    worker.unref()
    worker.on('message', ({ id, code, error }) => {
      const task = this.pending.get(id)
      this.pending.delete(id)
      if (this.queue.length > 0) {
        const next = this.queue.shift()
        this.pending.set(next.id, next)
        worker.postMessage({ id: next.id, code: next.code })
      } else {
        this.idle.push(worker)
      }
      if (!task) return
      if (error) task.reject(new Error(error))
      else task.resolve(code)
    })
    worker.on('error', err => {
      for (const [, task] of this.pending) task.reject(err)
      this.pending.clear()
    })
    this.workers.push(worker)
    return worker
  }
  run(code) {
    return new Promise((resolve, reject) => {
      const id = this.nextId++
      const worker = this.idle.pop() ?? (this.workers.length < this.size ? this.spawn() : null)
      if (worker) {
        this.pending.set(id, { id, code, resolve, reject })
        worker.postMessage({ id, code })
      } else {
        this.queue.push({ id, code, resolve, reject })
      }
    })
  }
  async close() {
    const workers = this.workers.splice(0)
    this.idle.length = 0
    await Promise.all(workers.map(w => w.terminate()))
  }
}

let sharedPool
let activeBuilds = 0

function sha256(text) {
  return createHash('sha256').update(text).digest('hex')
}

function readCached(key) {
  try {
    return readFileSync(join(CACHE_DIR, `${key}.js`), 'utf8')
  } catch {
    return null
  }
}

function writeCached(key, minified) {
  const target = join(CACHE_DIR, `${key}.js`)
  const tmp = `${target}.${process.pid}.${randomUUID()}.tmp`
  try {
    mkdirSync(CACHE_DIR, { recursive: true })
    writeFileSync(tmp, minified, { flag: 'wx' })
    renameSync(tmp, target)
  } catch {
    try {
      rmSync(tmp, { force: true })
    } catch {
      /* optional cache */
    }
  }
}

export function compactRuntimeChunks() {
  return {
    name: 'compact-runtime-chunks',
    apply: 'build',
    enforce: 'post',
    buildStart() {
      activeBuilds++
    },
    renderChunk: {
      order: 'post',
      async handler(code, chunk, outputOptions) {
        if (outputOptions?.sourcemap || code.length < 1000 || chunk.fileName.includes('bytes')) return null
        const key = sha256(code)
        let out = readCached(key)
        if (out === null) {
          if (code.length < 8_000) {
            out = (
              await minify(code, {
                ecma: 2020,
                module: true,
                compress: { passes: 3 },
                mangle: true,
                format: { comments: false },
              })
            ).code
          } else {
            sharedPool ??= new TerserPool(Math.min(8, Math.max(2, availableParallelism() - 1)))
            out = await sharedPool.run(code)
          }
          writeCached(key, out)
        }
        return Buffer.byteLength(out) < Buffer.byteLength(code) ? { code: out, map: null } : null
      },
    },
    async closeBundle() {
      if (--activeBuilds <= 0 && sharedPool) {
        activeBuilds = 0
        const pool = sharedPool
        sharedPool = undefined
        await pool.close()
      }
    },
  }
}
