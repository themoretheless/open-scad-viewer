import { watch, type Ref } from 'svet'
import type { DirectDocument } from '../../app/directModeling'

/**
 * A command puts a new body in place of the selected one, which is only hidden. Undo takes the
 * new body away and shows the old one again, redo hides it again.
 */
export function useReplacedBodies(
  document: Readonly<Ref<DirectDocument>>,
  selection: Readonly<Ref<string>>,
  hiddenIds: Ref<string[]>,
) {
  const replaced = new Map<string, string>()
  const hide = (id: string, hidden: boolean) => {
    const others = hiddenIds.value.filter(value => value !== id)
    hiddenIds.value = hidden ? [...others, id] : others
  }
  watch(
    document,
    (now, before) => {
      for (const [made, old] of replaced) {
        const [here, was] = [now, before].map(d => d.bodies.some(body => body.id === made))
        if (here !== was) hide(old, here!)
      }
    },
    { flush: 'sync' },
  )
  /** `add` selects the body that it adds. */
  return async function inPlaceOfSelected(add: () => Promise<boolean>) {
    const old = selection.value
    const done = await add()
    if (done) {
      replaced.set(selection.value, old)
      hide(old, true)
    }
    return done
  }
}
