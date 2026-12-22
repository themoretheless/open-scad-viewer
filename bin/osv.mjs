#!/usr/bin/env node
import { spawn } from 'node:child_process'
import { existsSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const scriptDir = dirname(fileURLToPath(import.meta.url))
const root = process.env.RUSH_GRAPH_PROJECT_ROOT
  ? resolve(process.env.RUSH_GRAPH_PROJECT_ROOT)
  : resolve(scriptDir, '..')

const entryPath = resolve(root, 'src/mcp/openCli/entry.ts')
// `--import` takes a module specifier; an absolute Windows path is not one.
const rawLoader = pathToFileURL(resolve(root, 'src/mcp/registerRawSourceImports.mjs')).href

if (!existsSync(entryPath) || !existsSync(resolve(root, 'node_modules/tsx/package.json'))) {
  console.error(
    `osv requires an installed open-scad-viewer checkout (missing tsx or ${entryPath}). Run "npm ci" in ${root}.`,
  )
  process.exit(1)
}

const child = spawn(process.execPath, ['--import', 'tsx', '--import', rawLoader, entryPath, ...process.argv.slice(2)], {
  cwd: process.cwd(),
  env: process.env,
  stdio: 'inherit',
  shell: false,
})

for (const sig of ['SIGINT', 'SIGTERM']) {
  process.on(sig, () => child.kill(sig))
}
child.on('error', err => {
  console.error('osv launcher failed:', err.message)
  process.exitCode = 1
})
child.on('exit', code => {
  process.exitCode = code ?? 1
})
