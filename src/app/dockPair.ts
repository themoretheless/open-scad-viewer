/** One panel at a time, or Scene and Inspect together: side by side, or one above the other. */
export type DockArrangement = 'single' | 'columns' | 'rows'

/** Width of the panel that holds both side by side; `--dock-w` of `.dock-columns` in `app-shell.css`. */
const PAIR_WIDTH = 600
/** What the model keeps beside them, and the height that two stacked panels need. */
const VIEW_MIN_WIDTH = 560
const ROWS_MIN_HEIGHT = 440

export const isPairedTab = (tab: string) => tab === 'scene' || tab === 'inspect'

/** How the panel shows its tabs in a viewport of this size; a small viewport keeps one panel at a time. */
export function dockArrangement(together: boolean, tab: string, width: number, height: number): DockArrangement {
  if (!together || !isPairedTab(tab)) return 'single'
  if (width >= PAIR_WIDTH + VIEW_MIN_WIDTH) return 'columns'
  return height >= ROWS_MIN_HEIGHT ? 'rows' : 'single'
}
