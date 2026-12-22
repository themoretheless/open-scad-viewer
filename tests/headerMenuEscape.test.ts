import { expect, it, vi } from 'vitest'
import { closeMenuOnEscape } from '../src/appHelpers'

const press = (key: string, menu: { open: boolean; querySelector: () => { focus: () => void } } | null) => {
  const event = {
    key,
    defaultPrevented: false,
    target: { closest: () => menu },
    preventDefault: vi.fn(),
    stopPropagation: vi.fn(),
  }
  closeMenuOnEscape(event as unknown as KeyboardEvent)
  return event
}

it('closes the focused header menu with Escape and returns focus to its button', () => {
  const focus = vi.fn()
  const menu = { open: true, querySelector: () => ({ focus }) }
  expect(press('ArrowDown', menu).preventDefault).not.toHaveBeenCalled()
  expect(menu.open).toBe(true)
  expect(press('Escape', menu).stopPropagation).toHaveBeenCalledOnce()
  expect(menu.open).toBe(false)
  expect(focus).toHaveBeenCalledOnce()
})

it('leaves Escape to the workbench when no header menu is open', () => {
  expect(press('Escape', null).preventDefault).not.toHaveBeenCalled()
})
