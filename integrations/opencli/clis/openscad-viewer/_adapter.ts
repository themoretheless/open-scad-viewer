import { execFile } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'

const execFileAsync = promisify(execFile)

export interface OpenCliArgDef {
  readonly name: string
  readonly type?: 'string' | 'int' | 'boolean'
  readonly required?: boolean
  readonly default?: string | number | boolean
  readonly help: string
}

export interface OpenCliRunContext {
  readonly args: Record<string, unknown>
  readonly browser?: {
    newPage?: () => Promise<{
      goto: (url: string) => Promise<unknown>
      evaluate: <T>(fn: () => T) => Promise<T>
    }>
  }
}

export interface OpenCliAdapterDefinition<T = unknown> {
  readonly site: 'openscad-viewer'
  readonly name: string
  readonly description: string
  readonly domain?: string
  readonly strategy: 'public' | 'cookie' | 'header' | 'ui'
  readonly browser?: boolean
  readonly args?: readonly OpenCliArgDef[]
  readonly columns?: readonly string[]
  run(ctx: OpenCliRunContext): Promise<T>
}

export function defineOpenCliAdapter<T>(def: OpenCliAdapterDefinition<T>): OpenCliAdapterDefinition<T> {
  return def
}

export function resolveProjectRoot(): string {
  if (process.env.RUSH_GRAPH_PROJECT_ROOT) {
    return resolve(process.env.RUSH_GRAPH_PROJECT_ROOT)
  }
  const here = dirname(fileURLToPath(import.meta.url))
  const pinnedPath = resolve(here, 'project-root.json')
  if (existsSync(pinnedPath)) {
    const parsed = JSON.parse(readFileSync(pinnedPath, 'utf8')) as { projectRoot?: string }
    if (parsed.projectRoot && existsSync(resolve(parsed.projectRoot, 'bin/osv.mjs'))) {
      return resolve(parsed.projectRoot)
    }
  }
  const candidate = resolve(here, '../../../..')
  if (existsSync(resolve(candidate, 'bin/osv.mjs'))) return candidate
  throw new Error(
    'Set RUSH_GRAPH_PROJECT_ROOT to your open-scad-viewer directory (or generate adapters via scripts/package-rush-plugin.mjs).',
  )
}

export async function runOsvJson<T = Record<string, unknown>>(osvArgs: readonly string[]): Promise<T> {
  const root = resolveProjectRoot()
  const binPath = resolve(root, 'bin/osv.mjs')
  try {
    const { stdout } = await execFileAsync(process.execPath, [binPath, ...osvArgs], {
      cwd: process.cwd(),
      env: { ...process.env, RUSH_GRAPH_PROJECT_ROOT: root },
      maxBuffer: 16 * 1024 * 1024,
    })
    return JSON.parse(stdout) as T
  } catch (error) {
    const stdout = (error as { stdout?: string })?.stdout
    if (typeof stdout === 'string' && stdout.trim().startsWith('{')) {
      const parsed = JSON.parse(stdout) as { error?: { message?: string }; message?: string }
      throw new Error(parsed.error?.message ?? parsed.message ?? 'osv command failed')
    }
    throw error
  }
}
