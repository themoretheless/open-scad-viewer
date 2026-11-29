import type { SvetVNode } from './svet-vnode'

export const isSameVNodeType = (n1: SvetVNode, n2: SvetVNode): boolean => n1.type === n2.type && n1.key === n2.key

export function patchKeyedVNodeChildren<HostNode = unknown, HostElement = HostNode>(
  c1: SvetVNode[],
  c2: SvetVNode[],
  container: HostElement,
  parentAnchor: HostNode | null,
  namespace: string | undefined,
  patch: (
    n1: SvetVNode | null,
    n2: SvetVNode,
    container: HostElement,
    anchor: HostNode | null,
    namespace?: string,
  ) => void,
  unmount: (vnode: SvetVNode) => void,
  moveVNode: (vnode: SvetVNode, container: HostElement, anchor: HostNode | null) => void,
  getFirstHostNode: (vnode: SvetVNode | null) => HostNode | null,
): void {
  let i = 0
  const l2 = c2.length
  let e1 = c1.length - 1
  let e2 = l2 - 1

  while (i <= e1 && i <= e2) {
    if (isSameVNodeType(c1[i]!, c2[i]!)) patch(c1[i]!, c2[i]!, container, parentAnchor, namespace)
    else break
    i++
  }

  while (i <= e1 && i <= e2) {
    if (isSameVNodeType(c1[e1]!, c2[e2]!)) patch(c1[e1]!, c2[e2]!, container, parentAnchor, namespace)
    else break
    e1--
    e2--
  }

  if (i > e1) {
    if (i <= e2) {
      const nextPos = e2 + 1
      const anchor = nextPos < l2 ? getFirstHostNode(c2[nextPos]!) : parentAnchor
      while (i <= e2) patch(null, c2[i++]!, container, anchor, namespace)
    }
  } else if (i > e2) {
    while (i <= e1) unmount(c1[i++]!)
  } else {
    const s1 = i,
      s2 = i
    const keyToNewIndexMap = new Map<SvetVNode['key'], number>()
    for (i = s2; i <= e2; i++) {
      if (c2[i]!.key != null) keyToNewIndexMap.set(c2[i]!.key, i)
    }

    let patched = 0,
      moved = false,
      maxNewIndexSoFar = 0
    const toBePatched = e2 - s2 + 1
    const newIndexToOldIndexMap = new Int32Array(toBePatched)

    for (i = s1; i <= e1; i++) {
      const prevChild = c1[i]!
      if (patched >= toBePatched) {
        unmount(prevChild)
        continue
      }
      let newIndex: number | undefined
      if (prevChild.key != null) {
        newIndex = keyToNewIndexMap.get(prevChild.key)
      } else {
        for (let j = s2; j <= e2; j++) {
          if (newIndexToOldIndexMap[j - s2] === 0 && isSameVNodeType(prevChild, c2[j]!)) {
            newIndex = j
            break
          }
        }
      }
      if (newIndex === undefined) {
        unmount(prevChild)
      } else {
        newIndexToOldIndexMap[newIndex - s2] = i + 1
        if (newIndex >= maxNewIndexSoFar) maxNewIndexSoFar = newIndex
        else moved = true
        patch(prevChild, c2[newIndex]!, container, null, namespace)
        patched++
      }
    }

    const increasingNewIndexSequence = moved ? getSequence(newIndexToOldIndexMap) : []
    let j = increasingNewIndexSequence.length - 1

    for (i = toBePatched - 1; i >= 0; i--) {
      const nextIndex = s2 + i
      const nextChild = c2[nextIndex]!
      const anchor = nextIndex + 1 < l2 ? getFirstHostNode(c2[nextIndex + 1]!) : parentAnchor
      if (newIndexToOldIndexMap[i] === 0) {
        patch(null, nextChild, container, anchor, namespace)
      } else if (moved) {
        if (j < 0 || i !== increasingNewIndexSequence[j]) moveVNode(nextChild, container, anchor)
        else j--
      }
    }
  }
}

function getSequence(arr: Int32Array): number[] {
  const p = arr.slice()
  const result = [0]
  let i: number, j: number, u: number, v: number, c: number
  const len = arr.length
  for (i = 0; i < len; i++) {
    const arrI = arr[i]!
    if (arrI !== 0) {
      j = result[result.length - 1]!
      if (arr[j]! < arrI) {
        p[i] = j
        result.push(i)
        continue
      }
      u = 0
      v = result.length - 1
      while (u < v) {
        c = (u + v) >> 1
        if (arr[result[c]!]! < arrI) u = c + 1
        else v = c
      }
      if (arrI < arr[result[u]!]!) {
        if (u > 0) p[i] = result[u - 1]!
        result[u] = i
      }
    }
  }
  u = result.length
  v = result[u - 1]!
  while (u-- > 0) {
    result[u] = v
    v = p[v]!
  }
  return result
}
