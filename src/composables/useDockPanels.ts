import { computed, onMounted, onUnmounted, ref, watch } from 'svet'
import { dockArrangement, isPairedTab } from '../app/dockPair'
import { dockTabs, type DockTab } from '../appHelpers'
import { storageGet, storageSet } from '../core/safeStorage'

/** The right panel of the Source workspace: its tab, whether it is open, and Scene with Inspect shown together. */
export function useDockPanels(viewport: () => HTMLElement | null) {
  const savedTab = storageGet('scad-dock-tab') as DockTab
  const dockTab = ref<DockTab>(dockTabs.includes(savedTab) ? savedTab : 'scene')
  // On a phone the open dock would cover the model, so it starts closed until the user opens it once.
  const narrow = window.matchMedia('(max-width: 640px)').matches
  const dockOpen = ref((storageGet('scad-dock-open') ?? String(!narrow)) !== 'false')
  const dockTogether = ref(storageGet('scad-dock-together') === 'true')
  watch(dockTab, tab => storageSet('scad-dock-tab', tab))
  watch(dockOpen, open => storageSet('scad-dock-open', String(open)))
  watch(dockTogether, together => storageSet('scad-dock-together', String(together)))

  const size = ref({ width: window.innerWidth, height: window.innerHeight })
  let observer: ResizeObserver | null = null
  onMounted(() => {
    const element = viewport()
    if (!element) return
    const sync = () => (size.value = { width: element.clientWidth, height: element.clientHeight })
    sync()
    observer = new ResizeObserver(sync)
    observer.observe(element)
  })
  onUnmounted(() => observer?.disconnect())

  const arrange = (together: boolean, tab: DockTab) =>
    dockArrangement(together, tab, size.value.width, size.value.height)
  const dockLayout = computed(() => arrange(dockTogether.value, dockTab.value))
  const canPairDock = computed(() => arrange(true, 'scene') !== 'single')
  const dockShows = (tab: DockTab) => (dockLayout.value === 'single' ? dockTab.value === tab : isPairedTab(tab))

  /** Shows both panels; when they are already in view, goes back to one at a time. */
  function toggleDockPair() {
    if (dockOpen.value && dockLayout.value !== 'single') {
      dockTogether.value = false
      return
    }
    dockTogether.value = true
    if (!isPairedTab(dockTab.value)) dockTab.value = 'scene'
    dockOpen.value = true
  }

  return { dockTab, dockOpen, dockLayout, canPairDock, dockShows, toggleDockPair }
}
