import type { LiveAnnouncer } from './liveAnnouncer'

/** `data-live` marks a region whose own voice is off, so that it is still found. */
const REGION = '[role="status"],[aria-live="polite"],[data-live]'
/** The voice itself, and what speaks on its own: open dialogs, behind which the page is silent, and the code editor. */
const OWN_VOICE = '[data-live-voice],dialog,[aria-modal="true"],.cm-editor'
const UNSPOKEN = 'button,select,input,textarea,progress,svg,[aria-hidden="true"]'

const isElement = (node: Node | null): node is Element => node?.nodeType === 1

/** Words of a region without its buttons and pictures, and without the regions inside, which speak for themselves. */
export function regionText(node: Node, root = true): string {
  if (node.nodeType === 3) return node.nodeValue ?? ''
  if (!isElement(node) || (!root && (node.matches(UNSPOKEN) || node.matches(REGION)))) return ''
  return Array.from(node.childNodes, child => regionText(child, false)).join(' ')
}

/** Whether a region is on the screen and can be reached: not in a hidden workspace or behind an open surface. */
export const isRegionShown = (region: Element) =>
  region.isConnected && region.checkVisibility() && !region.closest('[inert]')

/**
 * Routes every status region under `root` through one announcer, so that together they cannot flood a screen reader.
 *
 * Alerts keep their own voice: they are rare refusals and interrupt on purpose. A region that came with a larger part
 * of the page is part of what the user has just opened; only its later changes are news.
 */
export function watchLiveRegions(root: Element, announcer: Pick<LiveAnnouncer<Element>, 'report'>): () => void {
  const texts = new WeakMap<Element, string>()
  const read = (region: Element, isNews: boolean) => {
    if (region.closest(OWN_VOICE)) return
    region.setAttribute('aria-live', 'off')
    region.setAttribute('data-live', '')
    const text = regionText(region)
    if (texts.get(region) === text) return
    const known = texts.has(region)
    texts.set(region, text)
    if (known || isNews) announcer.report(region, text)
  }
  for (const region of root.querySelectorAll(REGION)) read(region, false)
  const observer = new MutationObserver(records => {
    const changed = new Map<Element, boolean>()
    for (const { target, addedNodes } of records) {
      const region = (isElement(target) ? target : target.parentElement)?.closest(REGION)
      if (region) changed.set(region, true)
      for (const node of addedNodes) {
        if (!isElement(node)) continue
        if (node.matches(REGION)) changed.set(node, true)
        for (const inner of node.querySelectorAll(REGION)) if (!changed.has(inner)) changed.set(inner, false)
      }
    }
    for (const [region, isNews] of changed) read(region, isNews)
  })
  observer.observe(root, { subtree: true, childList: true, characterData: true })
  return () => observer.disconnect()
}
