import { describe, expect, it } from 'vitest'
import { completeAt, type CompletionProject } from '../src/language/editorCompletion'

/** The offset is written as `|`. */
function at(marked: string, project: CompletionProject | null = null, explicit = false) {
  const offset = marked.indexOf('|')
  return completeAt(marked.replace('|', ''), offset, project, explicit)
}
const labels = (marked: string, project: CompletionProject | null = null, explicit = false) =>
  at(marked, project, explicit)?.items.map(item => item.label) ?? []

const project: CompletionProject = {
  path: 'main.scad',
  libraryPaths: ['libs'],
  files: [
    { path: 'parts/gear.scad', source: 'include <teeth.scad>\ngear_size = 4;\nmodule gear_wheel(teeth, bore = 3) {}' },
    { path: 'parts/teeth.scad', source: 'gear_tooth = 1;\nfunction gear_pitch(m) = m;' },
    { path: 'libs/screws.scad', source: 'gear_secret = 1;\nmodule gear_screw(d) {}' },
    { path: 'alone.scad', source: 'module gear_unused() {}' },
  ],
}

describe('completion in the source editor', () => {
  it('offers calls, own names and keywords', () => {
    expect(labels('tran|')).toEqual(['translate'])
    expect(labels('mink|')).toEqual(['minkowski'])
    expect(labels('wall = 2;\nwidth = 3;\ncube(wi|);')).toContain('width')
    expect(labels('module peg(height, top) { cylinder(h = hei|); }')).toEqual(['height'])
    expect(labels('for (index = [0:3]) translate([ind|])')).toEqual(['index'])
    expect(at('module peg(height, top = [1, 2]) {}\npe|')?.items[0]).toMatchObject({ detail: 'peg(height, top)' })
  })

  it('keeps quiet in comments, strings, numbers, complete names and short words', () => {
    for (const text of ['// cub|', '/* cub|', 'echo("cub|")', 'echo("cub|', 'c|', 'cube|', 'cu|be', '1e|', 'a.sph|'])
      expect(labels(text), text).toEqual([])
    expect(labels('/* a */ cub|')).toEqual(['cube'])
    expect(labels('echo("a", cub|')).toEqual(['cube'])
    expect(labels('cube|', null, true)).toEqual(['cube'])
  })

  it('offers the arguments that are not given yet', () => {
    expect(at('cylinder(h = 4, ce|);')?.items[0]).toEqual({ label: 'center', kind: 'argument', insert: 'center = ' })
    expect(labels('module peg(height, top) {}\npeg(top = 1, |);', null, true).slice(0, 2)).toEqual(['height', 'peg'])
    expect(labels('module peg(height) { cube(height); }\nhei|')).toEqual([])
    expect(at('cylinder(ce| = true);')?.items[0]?.insert).toBe('center')
    expect(labels('cube([ce|')).toEqual(['ceil'])
  })

  it('sees what include and use bring in, and nothing else', () => {
    expect(labels('include <parts/gear.scad>\nuse <screws.scad>\ngear|', project)).toEqual([
      'gear_wheel',
      'gear_size',
      'gear_pitch',
      'gear_tooth',
      'gear_screw',
    ])
    expect(labels('// include <parts/gear.scad>\ngear|', project)).toEqual([])
    expect(labels('include <parts/gear.scad>\ngear_wheel(bo|)', project)).toEqual(['bore'])
  })

  it('completes paths of project files', () => {
    expect(at('include <ge|', project)).toEqual({
      from: 9,
      items: [{ label: 'parts/gear.scad', kind: 'file', insert: 'parts/gear.scad>' }],
    })
    expect(at('use <scr|>', project)?.items).toEqual([{ label: 'screws.scad', kind: 'file', insert: 'screws.scad' }])
    expect(labels('include <|', { ...project, path: 'parts/gear.scad' })).toEqual([
      'teeth.scad',
      'screws.scad',
      '../alone.scad',
    ])
    expect(labels('include <ge|')).toEqual([])
  })

  it('knows Rush calls and methods', () => {
    const rush = '// @rush/1\nlet plate = box(1, 2, 3)\nfn widen part: Geometry ret part\n'
    expect(labels(`${rush}show pla|`)).toEqual(['plate'])
    expect(labels(`${rush}show wid|`)).toEqual(['widen'])
    expect(labels(`${rush}show plate.s|`)).toEqual(['scale', 'subtract', 'select', 'sum'])
    expect(labels(`${rush}show ext|`)).toEqual([])
    expect(labels(`${rush}let list = 1..co|`)).toEqual(['count'])
  })
})
