import { FUNCTION_REFERENCE, type ReferenceLanguage } from '../data/functionReference'
import type { ReferenceText } from '../data/functionReference'
import { extractOpenScadDependencies, resolveOpenScadProjectPath } from './openScadProject'
import { isRushFrontend } from './rushFrontendDetect'

export type CompletionKind = 'argument' | 'variable' | 'definition' | 'builtin' | 'keyword' | 'file'
export interface EditorCompletion {
  readonly label: string
  readonly kind: CompletionKind
  /** Text put in place of the typed part; the label when absent. */
  readonly insert?: string
  /** Signature, or the file that defines the name. */
  readonly detail?: string
  readonly summary?: ReferenceText
}
export interface CompletionProject {
  /** Path of the edited document. */
  readonly path: string
  readonly files: readonly { readonly path: string; readonly source: string }[]
  readonly libraryPaths: readonly string[]
}
export interface CompletionResult {
  readonly from: number
  readonly items: readonly EditorCompletion[]
}

const MAX_ITEMS = 40

/** Supported OpenSCAD calls that the function reference does not describe. */
const OTHER_OPENSCAD = [
  'polyhedron(points, faces, convexity = 1)',
  'text(text, size = 10, font, halign = "left", valign = "baseline", spacing = 1, direction = "ltr")',
  'import(file, convexity = 1, layer)',
  'surface(file, center = false, invert = false, convexity = 1)',
  'resize(newsize, auto = false)',
  'multmatrix(m)',
  'color(c, alpha = 1)',
  'minkowski()',
  'projection(cut = false)',
  'render(convexity = 1)',
  'intersection_for(i = [start : step : end])',
  'children(index)',
  'echo(values)',
  'tan(angle)',
  'asin(value)',
  'acos(value)',
  'atan(value)',
  'atan2(y, x)',
  'sign(value)',
  'exp(value)',
  'ln(value)',
  'log(value)',
  'norm(vector)',
  'cross(a, b)',
  'rands(min, max, count, seed)',
  'lookup(key, table)',
  'search(match, values)',
  'str(values)',
  'chr(codes)',
  'ord(character)',
  'parent_module(index)',
  'is_undef(value)',
  'is_bool(value)',
  'is_num(value)',
  'is_string(value)',
  'is_list(value)',
  'is_function(value)',
]
const KEYWORDS: Record<ReferenceLanguage, readonly string[]> = {
  openscad: [
    'module',
    'function',
    'include',
    'use',
    'let',
    'each',
    'if',
    'else',
    'for',
    'true',
    'false',
    'undef',
  ].concat(['$fn', '$fa', '$fs', '$children', '$t', '$preview', 'PI']),
  rush: [
    'let',
    'fn',
    'ret',
    'struct',
    'trait',
    'impl',
    'type',
    'match',
    'foreach',
    'if',
    'else',
    'param',
    'range',
  ].concat(['show', 'validate', 'assert', 'with', 'in', 'by', 'count', 'where', 'true', 'false']),
}

interface Builtin extends EditorCompletion {
  /** Called on a value: `profile.extrude(...)`. */
  readonly method: boolean
}
const builtins = new Map<ReferenceLanguage, readonly Builtin[]>()
function builtinsOf(language: ReferenceLanguage): readonly Builtin[] {
  const known = builtins.get(language)
  if (known) return known
  const found = new Map<string, Builtin>()
  const add = (signature: string, summary?: ReferenceText) => {
    const call = /^(?:[\w$]+(\.))?([A-Za-z_]\w*)\(/.exec(signature)
    if (!call) return
    const method = call[1] !== undefined
    const key = `${method}${call[2]}`
    if (!found.has(key))
      found.set(key, { label: call[2]!, kind: 'builtin', detail: signature, method, ...(summary ? { summary } : {}) })
  }
  for (const entry of FUNCTION_REFERENCE)
    for (const signature of entry.variants[language]?.signature.split(' / ') ?? []) add(signature, entry.summary)
  if (language === 'openscad') OTHER_OPENSCAD.forEach(signature => add(signature))
  const list = [...found.values()]
  builtins.set(language, list)
  return list
}

/** Comments and strings blanked with every offset kept; `inside` tells that the offset lies in one of them. */
function blankText(source: string, offset = -1) {
  let inside = false
  const text = source.replace(/\/\/[^\n]*|\/\*[\s\S]*?(?:\*\/|$)|"(?:\\[\s\S]|[^"\\])*(?:"|$)/g, (part, at: number) => {
    const end = at + part.length
    const closed = part.startsWith('/*') ? part.length > 3 && part.endsWith('*/') : /^".*"$/s.test(part)
    if (offset > at && (closed ? offset < end : offset <= end)) inside = true
    return part.replace(/[^\n]/g, ' ')
  })
  return { text, inside }
}

/** Top-level parts of the list opened at `open`, up to its closing bracket. */
function listParts(text: string, open: number): string[] {
  const parts = ['']
  let depth = 0
  for (let at = open + 1; at < text.length; at++) {
    const letter = text[at]!
    if (depth === 0 && letter === ')') break
    if ('([{'.includes(letter)) depth++
    else if (')]}'.includes(letter)) depth--
    if (depth === 0 && letter === ',') parts.push('')
    else parts[parts.length - 1] += letter
  }
  return parts.map(part => part.trim()).filter(Boolean)
}
/** End of the statement or block that follows the list opened at `open`. */
function scopeEnd(text: string, open: number): number {
  let depth = 0
  for (let at = open; at < text.length; at++) {
    const letter = text[at]!
    if ('([{'.includes(letter)) depth++
    else if (')]}'.includes(letter)) {
      depth--
      if (depth < 0 || (depth === 0 && letter === '}')) return at
    } else if (letter === ';' && depth === 0) return at
  }
  return text.length
}
const nameOf = (part: string) => /^[$A-Za-z_][\w$]*/.exec(part)?.[0]

interface Definitions {
  readonly calls: readonly (EditorCompletion & { readonly parameters: readonly string[] })[]
  readonly variables: readonly string[]
  /** Names that exist only inside a definition, a loop or a `let`. */
  readonly locals: readonly { readonly label: string; readonly from: number; readonly to: number }[]
}
function definitionsOf(source: string, language: ReferenceLanguage): Definitions {
  const { text } = blankText(source)
  const calls: (EditorCompletion & { parameters: string[] })[] = []
  const variables: string[] = []
  const locals: { label: string; from: number; to: number }[] = []
  const addLocals = (labels: readonly string[], from: number, to: number) =>
    locals.push(...labels.map(label => ({ label, from, to })))
  if (language === 'rush') {
    for (const match of text.matchAll(/\bfn[ \t]+([A-Za-z_]\w*)([^\n{]*)/g)) {
      const parameters = [...match[2]!.matchAll(/([A-Za-z_]\w*)\s*:/g)].map(found => found[1]!)
      calls.push({ label: match[1]!, kind: 'definition', detail: match[0].trim(), parameters })
      addLocals(parameters, match.index, text.length)
    }
    for (const match of text.matchAll(/\b(?:let|param|struct|trait|type)[ \t]+([A-Za-z_]\w*)/g))
      variables.push(match[1]!)
    for (const match of text.matchAll(/^[ \t]*([A-Za-z_]\w*)\s*=(?![=>])/gm)) variables.push(match[1]!)
    return { calls, variables, locals }
  }
  for (const match of text.matchAll(/\b(?:module|function)\s+([A-Za-z_]\w*)\s*\(/g)) {
    const open = match.index + match[0].length - 1
    // The blanked text finds the brackets; the default values are shown as written.
    const parameters = listParts(text, open).flatMap(part => nameOf(part) ?? [])
    calls.push({ label: match[1]!, kind: 'definition', detail: `${match[1]}(${parameters.join(', ')})`, parameters })
    addLocals(parameters, open, scopeEnd(text, open))
  }
  for (const match of text.matchAll(/\b(?:for|intersection_for|let)\s*\(/g)) {
    const open = match.index + match[0].length - 1
    const bound = listParts(text, open).filter(part => /^[$\w]+\s*=(?!=)/.test(part))
    addLocals(
      bound.flatMap(part => nameOf(part) ?? []),
      open,
      scopeEnd(text, open),
    )
  }
  for (const match of text.matchAll(/(?:^|[;{}>])\s*([$A-Za-z_][\w$]*)\s*=(?!=)/g)) variables.push(match[1]!)
  return { calls, variables, locals }
}

const libraryDefinitions = new Map<string, { source: string; definitions: Definitions }>()
function definitionsOfFile(path: string, source: string): Definitions {
  const known = libraryDefinitions.get(path)
  if (known?.source === source) return known.definitions
  if (libraryDefinitions.size > 128) libraryDefinitions.clear()
  const definitions = definitionsOf(source, 'openscad')
  libraryDefinitions.set(path, { source, definitions })
  return definitions
}

function resolveFile(project: CompletionProject, importer: string, specifier: string) {
  for (const from of [importer, ...project.libraryPaths.map(library => `${library}/_`)]) {
    try {
      const path = resolveOpenScadProjectPath(from, specifier)
      const file = project.files.find(candidate => candidate.path === path)
      if (file) return file
    } catch {
      /* A path being typed may be invalid. */
    }
  }
  return undefined
}

/** Names that `include` and `use` bring into the document; `use` brings no variables. */
function importedNames(
  project: CompletionProject,
  source: string,
): (EditorCompletion & { parameters?: readonly string[] })[] {
  const names: (EditorCompletion & { parameters?: readonly string[] })[] = []
  const visited = new Set<string>()
  const visit = (importer: string, text: string, own: boolean, withVariables: boolean) => {
    const { includes, uses } = extractOpenScadDependencies(text)
    const follow = (specifier: string, variables: boolean) => {
      const file = resolveFile(project, importer, specifier)
      if (!file || file.path === project.path || visited.has(`${file.path}\n${variables}`)) return
      visited.add(`${file.path}\n${variables}`)
      const found = definitionsOfFile(file.path, file.source)
      names.push(...found.calls.map(call => ({ ...call, detail: `${call.detail} · ${file.path}` })))
      if (variables)
        names.push(...found.variables.map(label => ({ label, kind: 'variable' as const, detail: file.path })))
      visit(file.path, file.source, false, variables)
    }
    for (const specifier of includes) follow(specifier, withVariables)
    // What a used file uses itself stays inside it.
    if (own) for (const specifier of uses) follow(specifier, false)
  }
  visit(project.path, source, true, true)
  return names
}

function relativePath(from: string, to: string): string {
  const folder = from.split('/').slice(0, -1)
  const target = to.split('/')
  let shared = 0
  while (shared < folder.length && shared < target.length - 1 && folder[shared] === target[shared]) shared++
  return [...folder.slice(shared).map(() => '..'), ...target.slice(shared)].join('/')
}

/** Name of the call whose argument list holds the offset, when a new argument starts at the offset. */
function argumentOf(text: string, from: number): { name: string; given: readonly string[] } | null {
  if (!/[(,]\s*$/.test(text.slice(Math.max(0, from - 200), from))) return null
  let depth = 0
  for (let at = from - 1; at >= 0; at--) {
    const letter = text[at]!
    if (')]}'.includes(letter)) depth++
    else if (letter === ';' && depth === 0) return null
    else if ('([{'.includes(letter) && depth-- === 0) {
      const call =
        letter === '('
          ? /(\bmodule\s+|\bfunction\s+)?([A-Za-z_]\w*)\s*$/.exec(text.slice(Math.max(0, at - 200), at))
          : null
      if (!call || call[1]) return null
      const given = listParts(text, at).flatMap(part => (/^[$\w]+\s*=(?!=)/.test(part) ? nameOf(part)! : []))
      return { name: call[2]!, given }
    }
  }
  return null
}

/** What can be typed at the offset. Without `explicit` only an already started word gets an answer. */
export function completeAt(
  source: string,
  offset: number,
  project: CompletionProject | null = null,
  explicit = false,
): CompletionResult | null {
  const language: ReferenceLanguage = isRushFrontend(source) ? 'rush' : 'openscad'
  const { text, inside } = blankText(source, offset)
  if (inside) return null
  const line = source.slice(source.lastIndexOf('\n', offset - 1) + 1, offset)

  const directive = language === 'openscad' ? /\b(?:include|use)\s*<([^<>]*)$/.exec(line) : null
  if (directive) {
    if (!project) return null
    const typed = directive[1]!
    const paths = project.files
      .filter(file => file.path !== project.path)
      .map(file => {
        const library = project.libraryPaths.find(folder => file.path.startsWith(`${folder}/`))
        return library ? file.path.slice(library.length + 1) : relativePath(project.path, file.path)
      })
    const items = [...new Set(paths)]
      .filter(path => path !== typed && path.toLowerCase().includes(typed.toLowerCase()))
      .map(label => ({ label, kind: 'file' as const, insert: source[offset] === '>' ? label : `${label}>` }))
    return items.length ? { from: offset - typed.length, items: items.slice(0, MAX_ITEMS) } : null
  }

  const word = /[$A-Za-z_][\w$]*$/.exec(line)?.[0] ?? ''
  const from = offset - word.length
  if (/[\w$]/.test(source[offset] ?? '') || /\d/.test(source[from - 1] ?? '')) return null
  const member = source[from - 1] === '.' && source[from - 2] !== '.'
  if (!explicit && word.length < 2 && !(member && language === 'rush' && word)) return null
  const known = builtinsOf(language)
  const items: EditorCompletion[] = []
  if (member) {
    if (language !== 'rush') return null
    items.push(...known.filter(item => item.method))
  } else {
    const own = definitionsOf(source, language)
    const imported = project && language === 'openscad' ? importedNames(project, source) : []
    const call = argumentOf(text, from)
    if (call && language === 'openscad') {
      const parameters =
        [...own.calls, ...imported].find(item => item.label === call.name && 'parameters' in item)?.parameters ??
        parametersOf(known.find(item => item.label === call.name)?.detail)
      const next = /^\s*=/.test(text.slice(offset, offset + 20)) ? '' : ' = '
      for (const label of parameters)
        if (!call.given.includes(label)) items.push({ label, kind: 'argument', insert: label + next })
    }
    const names = (labels: readonly string[]) => labels.map(label => ({ label, kind: 'variable' as const }))
    const visible = own.locals.filter(local => local.from < from && from <= local.to).map(local => local.label)
    items.push(...names([...visible, ...own.variables]), ...own.calls, ...imported)
    items.push(...known.filter(item => !item.method))
    items.push(...KEYWORDS[language].map(label => ({ label, kind: 'keyword' as const })))
  }
  const typed = word.toLowerCase()
  const seen = new Set<string>()
  const matching = items.filter(item => {
    const key = `${item.kind === 'argument'}${item.label}`
    if (seen.has(key) || !item.label.toLowerCase().startsWith(typed)) return false
    seen.add(key)
    return true
  })
  // A complete name needs no list: Enter must then start a new line.
  if (!explicit && matching.some(item => item.label === word && item.kind !== 'argument')) return null
  return matching.length ? { from, items: matching.slice(0, MAX_ITEMS) } : null
}

function parametersOf(signature: string | undefined): readonly string[] {
  if (!signature) return []
  return listParts(signature, signature.indexOf('(')).flatMap(part =>
    /^[$A-Za-z_][\w$]*(?:\s*=.*)?$/s.test(part) ? nameOf(part)! : [],
  )
}
