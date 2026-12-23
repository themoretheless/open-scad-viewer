import { Prec, StateEffect, StateField, type EditorState, type Extension } from '@codemirror/state'
import { EditorView, keymap, showTooltip, type Tooltip } from '@codemirror/view'
import type { CompletionResult, EditorCompletion } from '../language/editorCompletion'
import { isProgrammatic } from './codemirrorCore'

export interface CompletionSource {
  complete(source: string, offset: number, explicit: boolean): CompletionResult | null
  /** Name of the list for a screen reader. */
  label(): string
  describe(item: EditorCompletion): string
}
export interface CompletionState extends CompletionResult {
  readonly to: number
  readonly selected: number
}

export const setCompletion = StateEffect.define<CompletionState | null>()
export const selectCompletion = StateEffect.define<number>()
let lists = 0

/**
 * List of names under the cursor. Written on `showTooltip` of `@codemirror/view`:
 * the app has no `@codemirror/autocomplete`, and needs neither its snippets nor its async sources.
 */
export function codeCompletion(source: CompletionSource): Extension {
  const id = `code-completion-${++lists}`
  const query = (state: EditorState, explicit: boolean): CompletionState | null => {
    const { main, ranges } = state.selection
    if (!main.empty || ranges.length > 1) return null
    const found = source.complete(state.doc.toString(), main.head, explicit)
    return found && { ...found, to: main.head, selected: 0 }
  }
  const field = StateField.define<CompletionState | null>({
    create: () => null,
    update(value, tr) {
      for (const effect of tr.effects) {
        if (effect.is(setCompletion)) return effect.value
        if (effect.is(selectCompletion) && value) return { ...value, selected: effect.value }
      }
      if (tr.docChanged) {
        const typed = tr.isUserEvent('input.type') && !tr.isUserEvent('input.type.compose')
        const edited = typed || (value !== null && tr.isUserEvent('delete.backward'))
        return edited && !isProgrammatic(tr) ? query(tr.state, false) : null
      }
      return tr.selection ? null : value
    },
    provide: self => [
      showTooltip.from(self, value => value && tooltip(value.from)),
      EditorView.contentAttributes.compute([self], (state): Record<string, string> => {
        const value = state.field(self)
        return value
          ? {
              'aria-autocomplete': 'list',
              'aria-controls': id,
              'aria-expanded': 'true',
              'aria-activedescendant': `${id}-${value.selected}`,
            }
          : { 'aria-autocomplete': 'list' }
      }),
    ],
  })

  const accept = (view: EditorView, index?: number) => {
    const value = view.state.field(field)
    const item = value?.items[index ?? value.selected]
    if (!value || !item) return false
    const insert = item.insert ?? item.label
    view.dispatch({
      changes: { from: value.from, to: value.to, insert },
      selection: { anchor: value.from + insert.length },
      effects: setCompletion.of(null),
      scrollIntoView: true,
      userEvent: 'input.complete',
    })
    return true
  }
  const move = (step: number) => (view: EditorView) => {
    const value = view.state.field(field)
    if (!value) return false
    const count = value.items.length
    view.dispatch({ effects: selectCompletion.of((value.selected + step + count) % count) })
    return true
  }
  const open = (view: EditorView) => {
    view.dispatch({ effects: setCompletion.of(query(view.state, true)) })
    return true
  }

  const render = (view: EditorView, list: HTMLElement, note: HTMLElement) => {
    const value = view.state.field(field)
    if (!value) return
    list.replaceChildren(
      ...value.items.map((item, index) => {
        const row = document.createElement('li')
        row.id = `${id}-${index}`
        row.setAttribute('role', 'option')
        row.setAttribute('aria-selected', String(index === value.selected))
        row.dataset.index = String(index)
        row.className = `cm-completion-${item.kind}`
        row.textContent = item.label
        return row
      }),
    )
    mark(value, list, note)
  }
  const mark = (value: CompletionState, list: HTMLElement, note: HTMLElement) => {
    ;[...list.children].forEach((row, index) => row.setAttribute('aria-selected', String(index === value.selected)))
    const row = list.children[value.selected] as HTMLElement | undefined
    if (row) {
      if (row.offsetTop < list.scrollTop) list.scrollTop = row.offsetTop
      else if (row.offsetTop + row.offsetHeight > list.scrollTop + list.clientHeight)
        list.scrollTop = row.offsetTop + row.offsetHeight - list.clientHeight
    }
    const item = value.items[value.selected]!
    note.textContent = [item.detail, source.describe(item)].filter(Boolean).join('\n')
    note.hidden = !note.textContent
  }
  const create = (view: EditorView) => {
    const dom = document.createElement('div')
    dom.className = 'cm-completion'
    const list = document.createElement('ul')
    list.id = id
    list.setAttribute('role', 'listbox')
    list.setAttribute('aria-label', source.label())
    const note = document.createElement('div')
    note.className = 'cm-completion-note'
    dom.append(list, note)
    // The editor keeps the focus: a press must not move it to the list.
    dom.addEventListener('mousedown', event => {
      event.preventDefault()
      const row = (event.target as HTMLElement).closest('li')
      if (row) accept(view, Number(row.dataset.index))
    })
    render(view, list, note)
    return {
      dom,
      mount: () => {
        const value = view.state.field(field)
        if (value) mark(value, list, note)
      },
      update: (update: { startState: EditorState; state: EditorState }) => {
        const [before, after] = [update.startState.field(field), update.state.field(field)]
        if (!after || before === after) return
        if (before?.items === after.items) mark(after, list, note)
        else render(view, list, note)
      },
    }
  }
  // One `create` for every state, so typing updates the open list instead of building a new one.
  const tooltip = (pos: number): Tooltip => ({ pos, create })

  return [
    field,
    Prec.highest(
      keymap.of([
        { key: 'ArrowDown', run: move(1) },
        { key: 'ArrowUp', run: move(-1) },
        { key: 'Enter', run: view => accept(view) },
        { key: 'Tab', run: view => accept(view) },
        {
          key: 'Escape',
          run: view => {
            if (!view.state.field(field)) return false
            view.dispatch({ effects: setCompletion.of(null) })
            return true
          },
        },
        { key: 'Ctrl-Space', run: open },
        // macOS takes Ctrl-Space for the input source.
        { mac: 'Alt-`', run: open },
      ]),
    ),
    EditorView.domEventHandlers({
      blur: (_event, view) => {
        if (view.state.field(field)) view.dispatch({ effects: setCompletion.of(null) })
      },
    }),
    EditorView.baseTheme({
      '.cm-tooltip.cm-completion': {
        border: '1px solid var(--border)',
        backgroundColor: 'var(--surface)',
        color: 'var(--text)',
        fontSize: '12px',
        maxWidth: 'min(420px, 90vw)',
        zIndex: '60',
      },
      '.cm-completion ul': {
        position: 'relative',
        listStyle: 'none',
        margin: '0',
        padding: '2px',
        maxHeight: '190px',
        overflowY: 'auto',
        fontFamily: 'var(--font-mono)',
      },
      '.cm-completion li': { padding: '2px 8px', cursor: 'pointer' },
      '.cm-completion li[aria-selected="true"]': {
        backgroundColor: 'color-mix(in srgb, var(--accent) 22%, transparent)',
        outline: '1px solid var(--accent)',
        outlineOffset: '-1px',
      },
      '.cm-completion .cm-completion-keyword': { color: 'var(--text-dim)' },
      '.cm-completion-note': {
        borderTop: '1px solid var(--border)',
        padding: '4px 8px',
        whiteSpace: 'pre-line',
        color: 'var(--text-dim)',
      },
    }),
  ]
}
