import { execFileSync } from 'node:child_process'
import { cpSync, mkdirSync, writeFileSync, existsSync } from 'node:fs'
import { resolve, dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const project = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const destination = resolve(process.argv[2] ?? join(project, '.local-integrations'))
const target = join(destination, 'rush')
if (existsSync(target)) throw new Error(`Destination already exists: ${target}. Choose a new output directory.`)

mkdirSync(destination, { recursive: true })
cpSync(join(project, 'integrations/rush'), target, { recursive: true })

const references = join(target, 'skills/rush/references')
mkdirSync(references, { recursive: true })
for (const name of [
  'rush-1-prompt.md',
  'rush-1.schema.json',
  'rush-1.example.json',
  'rush-1.functional.example.json',
  'rush-1.units.example.json',
  'rush-1.sketch.example.json',
  'rush-1.assembly.example.json',
  'rush-1.loft.example.json',
  'rush-nurbs-1-prompt.md',
  'rush-nurbs-1.schema.json',
  'rush-nurbs-1.example.json',
  'rush-nurbs-1.surface.example.json',
]) {
  cpSync(join(project, 'docs/languages', name), join(references, name))
}

const mcpLauncher = join(target, 'launch.mjs')
const codeModeLauncher = join(target, 'launch-codemode.mjs')
const skillsDir = join(target, 'skills')

const mcpEntry = {
  command: process.execPath,
  args: [mcpLauncher],
  env: { RUSH_GRAPH_PROJECT_ROOT: project },
}

const codeModeEntry = {
  command: process.execPath,
  args: [codeModeLauncher, 'serve', '--memory'],
  env: { RUSH_GRAPH_PROJECT_ROOT: project },
}

const json = (name, value) => writeFileSync(join(destination, name), JSON.stringify(value, null, 2) + '\n')

// 1. Standalone full MCP configurations
json('rush/.mcp.json', { mcpServers: { rush: mcpEntry } })
for (const client of ['claude-desktop', 'claude-code', 'cursor']) {
  json(`${client}.json`, { mcpServers: { rush: mcpEntry } })
}
json('vscode.json', { servers: { rush: { type: 'stdio', ...mcpEntry } } })
writeFileSync(
  join(destination, 'codex.toml'),
  `[mcp_servers.rush]\ncommand = ${JSON.stringify(mcpEntry.command)}\nargs = ${JSON.stringify(mcpEntry.args)}\n\n[mcp_servers.rush.env]\nRUSH_GRAPH_PROJECT_ROOT = ${JSON.stringify(project)}\n`,
)
json('opencode.json', {
  $schema: 'https://opencode.ai/config.json',
  skills: { paths: [skillsDir] },
  mcp: {
    rush: {
      type: 'local',
      command: [mcpEntry.command, ...mcpEntry.args],
      environment: { RUSH_GRAPH_PROJECT_ROOT: project },
      enabled: true,
    },
  },
})

// 2. Standalone Code Mode configurations (2 compact meta-tools: cad_code_search + cad_code_execute)
for (const client of ['claude-desktop', 'claude-code', 'cursor']) {
  json(`${client}-codemode.json`, { mcpServers: { 'rush-codemode': codeModeEntry } })
}
json('vscode-codemode.json', { servers: { 'rush-codemode': { type: 'stdio', ...codeModeEntry } } })
writeFileSync(
  join(destination, 'codex-codemode.toml'),
  `[mcp_servers.rush_codemode]\ncommand = ${JSON.stringify(codeModeEntry.command)}\nargs = ${JSON.stringify(codeModeEntry.args)}\n\n[mcp_servers.rush_codemode.env]\nRUSH_GRAPH_PROJECT_ROOT = ${JSON.stringify(project)}\n`,
)
json('opencode-codemode.json', {
  $schema: 'https://opencode.ai/config.json',
  skills: { paths: [skillsDir] },
  mcp: {
    'rush-codemode': {
      type: 'local',
      command: [codeModeEntry.command, ...codeModeEntry.args],
      environment: { RUSH_GRAPH_PROJECT_ROOT: project },
      enabled: true,
    },
  },
})

// 3. OpenCLI integration pack (@jackwener/opencli adapters + OpenCLI Specification manifest)
const openCliTarget = join(destination, 'opencli')
cpSync(join(project, 'integrations/opencli'), openCliTarget, { recursive: true })
writeFileSync(
  join(openCliTarget, 'clis/openscad-viewer/project-root.json'),
  JSON.stringify({ projectRoot: project }, null, 2) + '\n',
)
execFileSync(process.execPath, [join(project, 'bin/osv.mjs'), 'spec', '-o', join(openCliTarget, 'opencli.json')], {
  cwd: project,
  env: { ...process.env, RUSH_GRAPH_PROJECT_ROOT: project },
  stdio: 'ignore',
})

console.log(`RushGraph local MCP + Code Mode + OpenCLI client snippets: ${destination}`)
