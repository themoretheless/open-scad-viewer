/* global STUDIO_ORIGIN */
// Executed only in the embedded web preview. Outlines do not affect layout.
const focusStyle = document.createElement('style')
document.head.append(focusStyle)
let latest
window.addEventListener('message', async event => {
  if (event.source !== parent || event.origin !== STUDIO_ORIGIN || event.data?.type !== 'forma-focus') return
  const { name, id } = event.data
  focusStyle.textContent = ''
  latest = id
  window.__studioFile = name
  window.dispatchEvent(new Event('studio-select'))
  if (!name) return
  await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
  if (latest !== id) return
  // Measure after the dock, drawer and dialog finish opening.
  const transitions = document
    .getAnimations()
    .filter(animation => animation.playState === 'running' && animation.effect?.getComputedTiming().endTime <= 450)
  if (transitions.length) {
    await Promise.race([
      Promise.allSettled(transitions.map(animation => animation.finished)),
      new Promise(resolve => setTimeout(resolve, 460)),
    ])
    if (latest !== id) return
  }
  // Fragment roots hand all markup to named slots. Focus their actual host.
  const hosts = {
    MaterialInspector:
      '.side-dock .dock-props label:has(input[type=color]), .side-dock .dock-props [data-studio-region="MaterialInspector"]',
    SourcePanel: '.editor-panel',
    SolidDockBody: '.side-dock .dock-body',
    ScenePanel: '.side-dock .dock-heading',
    SceneObjects: '.side-dock [data-scene-key]',
    ProfileOperation: '.operation-card:has([data-studio-region="ExtrusionModes"])',
    SweepOrientation: '.operation-card:has([data-studio-region="LoftPanel"])',
    GroupParent: '.side-dock details[open] select',
  }
  const selector = hosts[name] ?? '[data-studio-region="' + CSS.escape(name) + '"]'
  if (['SlotDimensions', 'MaterialInspector', 'GroupParent', 'TransformInspector'].includes(name))
    document.querySelector(selector)?.scrollIntoView({ block: 'nearest' })
  const elements = [...document.querySelectorAll(selector)].filter(el => {
    const r = el.getBoundingClientRect()
    return (
      r.width &&
      r.height &&
      r.right > 0 &&
      r.bottom > 0 &&
      r.left < innerWidth &&
      r.top < innerHeight &&
      getComputedStyle(el).visibility === 'visible'
    )
  })
  const visible = elements.length > 0
  let bounds
  if (visible) {
    const rects = elements.map(el => el.getBoundingClientRect())
    const x = Math.max(0, Math.floor(Math.min(...rects.map(r => r.left))))
    const y = Math.max(0, Math.floor(Math.min(...rects.map(r => r.top))))
    bounds = {
      x,
      y,
      width: Math.min(innerWidth, Math.ceil(Math.max(...rects.map(r => r.right)))) - x,
      height: Math.min(innerHeight, Math.ceil(Math.max(...rects.map(r => r.bottom)))) - y,
    }
    focusStyle.textContent =
      ':is(' +
      selector +
      '):not(:is(' +
      selector +
      ') *) { outline: 2px solid #ff994d !important; outline-offset: -2px; }'
  }
  parent.postMessage({ type: 'forma-focused', id, visible, bounds }, event.origin)
})
