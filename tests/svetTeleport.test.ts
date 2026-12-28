import { expect, it } from 'vitest'
import { Teleport, createRenderer, h, nextTick, ref } from 'svet'

/** A bare tree of nodes: enough to see where the renderer puts things. */
class Item {
  parent: Item | null = null
  children: Item[] = []
  constructor(
    public tag: string,
    public text = '',
  ) {}
  read(): string {
    return this.text + this.children.map(c => c.read()).join('')
  }
  find(tag: string): Item | undefined {
    return this.tag === tag ? this : this.children.map(c => c.find(tag)).find(Boolean)
  }
}
const slot = new Item('slot')
const detach = (item: Item) => {
  if (item.parent) item.parent.children = item.parent.children.filter(c => c !== item)
  item.parent = null
}
const { createApp } = createRenderer<Item, Item>({
  createElement: tag => new Item(tag),
  createText: text => new Item('text', text),
  createComment: () => new Item('comment'),
  setText: (item, text) => void (item.text = text),
  setElementText: (item, text) => void (item.children = [Object.assign(new Item('text', text), { parent: item })]),
  insert(item, parent, before) {
    detach(item)
    item.parent = parent
    parent.children.splice(before ? parent.children.indexOf(before) : parent.children.length, 0, item)
  },
  remove: detach,
  parentNode: item => item.parent,
  nextSibling: item => item.parent?.children[item.parent.children.indexOf(item) + 1] ?? null,
  patchProp: () => {},
  querySelector: () => slot,
})

it('moves the content of a teleport when it is switched on and off', async () => {
  const main = new Item('main')
  const off = ref(true),
    count = ref(1)
  const app = createApp({
    setup: () => () =>
      h('div', null, [
        h('i', null, 'before'),
        h(Teleport, { to: '#slot', disabled: off.value }, [h('b', null, `n${count.value}`), h('u', null, 'x')]),
        h('i', null, 'after'),
      ]),
  })
  app.mount(main)
  expect([main.read(), slot.read()]).toEqual(['beforen1xafter', ''])
  const bold = main.find('b')
  off.value = false
  await nextTick()
  expect([main.read(), slot.read()]).toEqual(['beforeafter', 'n1x'])
  expect(slot.find('b')).toBe(bold)
  count.value = 2
  await nextTick()
  expect(slot.read()).toBe('n2x')
  off.value = true
  count.value = 3
  await nextTick()
  expect([main.read(), slot.read()]).toEqual(['beforen3xafter', ''])
  app.unmount()
  expect(slot.read()).toBe('')
})
