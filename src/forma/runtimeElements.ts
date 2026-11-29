import { h, vModelSelect, withDirectives, type VNode, type VNodeChild } from 'svet'
import type { FormaAstNode, FormaElementNode } from './parser'
import {
  buildAriaAndDomAttrs,
  evalCompiledAst,
  evalProp,
  getCompiledActionArgs,
  type FormaRenderContext,
} from './runtime'

type KeyWrapper = (attrs: Record<string, unknown>) => Record<string, unknown>

function renderOptionButton(
  el: FormaElementNode,
  ctx: FormaRenderContext,
  withKey: KeyWrapper,
  content: VNodeChild[],
): VNode {
  const attrs = withKey(buildAriaAndDomAttrs(el, ctx))
  for (const [prop, attr] of [
    ['ariaDisabled', 'aria-disabled'],
    ['ariaPosinset', 'aria-posinset'],
    ['ariaSetsize', 'aria-setsize'],
    ['paletteIndex', 'data-palette-index'],
  ] as const) {
    attrs[attr] = evalProp(el, prop, ctx)
  }
  const hover = el.actions.hovered
  if (hover) {
    attrs.onPointermove = (event: Event) =>
      ctx.onAction?.(
        hover.name,
        getCompiledActionArgs(hover).map(arg => evalCompiledAst(arg, ctx)),
        event,
      )
  }
  return h('button', { ...attrs, type: 'button' }, content)
}

function renderLayoutOrDisplayElement(
  el: FormaElementNode,
  ctx: FormaRenderContext,
  withKey: KeyWrapper,
  children: VNodeChild[],
  content: VNodeChild[],
): VNodeChild | undefined {
  switch (el.type) {
    case 'Grid': {
      const raw = el.props.columns?.trim()
      const columns = raw?.startsWith('[') ? raw.slice(1, -1).split(',') : evalProp(el, 'columns', ctx)
      const tracks = Array.isArray(columns)
        ? columns.map(track => {
            const value = String(track).trim()
            if (value === '*') return 'minmax(0, 1fr)'
            if (value === 'auto') return 'auto'
            if (/^\d+(?:\.\d+)?$/.test(value)) return value + 'px'
            throw new Error('Unsupported Forma grid track ' + value)
          })
        : undefined
      const attrs = buildAriaAndDomAttrs(el, ctx, String(evalProp(el, 'key', ctx) ?? ''))
      return h(
        'div',
        withKey({
          ...attrs,
          style: { ...(attrs.style as object), display: 'grid', gridTemplateColumns: tracks?.join(' ') },
        }),
        content,
      )
    }
    case 'Slot':
      return ctx.slots?.[String(evalProp(el, 'name', ctx) ?? 'default')]?.() ?? children
    case 'Nav':
      return h('nav', withKey(buildAriaAndDomAttrs(el, ctx, 'forma-nav')), content)
    case 'Footer':
      return h('footer', withKey(buildAriaAndDomAttrs(el, ctx, 'forma-footer')), content)
    case 'Section':
      return h('section', withKey(buildAriaAndDomAttrs(el, ctx, 'forma-section')), content)
    case 'Row': {
      if (evalProp(el, 'tag', ctx) === 'fragment') return children
      if (evalProp(el, 'role', ctx) === 'button' || evalProp(el, 'role', ctx) === 'tab') {
        return h(
          'button',
          withKey({ ...buildAriaAndDomAttrs(el, ctx), type: 'button', 'data-roving': evalProp(el, 'roving', ctx) }),
          content,
        )
      }
      if (evalProp(el, 'tag', ctx) === 'checkbox') {
        const attrs = buildAriaAndDomAttrs(el, ctx, 'auto-check forma-checkbox')
        delete attrs.onClick
        const value = evalProp(el, 'value', ctx)
        const checked = Boolean(evalProp(el, 'checked', ctx))
        const update = (model: unknown, ev?: Event) => {
          const next = Array.isArray(model) ? model.includes(value) : Boolean(model)
          if (attrs.disabled || checked === next) return
          const path = el.bindings.checked
          if (path) {
            ctx.onBinding?.(path, next)
            return
          }
          const click = el.actions.clicked
          if (click)
            ctx.onAction?.(click.name, [...getCompiledActionArgs(click).map(a => evalCompiledAst(a, ctx)), next], ev)
        }
        return h('label', withKey(attrs), [
          h('input', {
            type: 'checkbox',
            value,
            checked,
            disabled: Boolean(attrs.disabled),
            'onUpdate:modelValue': update,
            onChange: (ev: Event) => update((ev.target as HTMLInputElement).checked, ev),
          }),
          ...children,
        ])
      }
      if (evalProp(el, 'role', ctx) === 'option') return renderOptionButton(el, ctx, withKey, content)
      return h('div', withKey(buildAriaAndDomAttrs(el, ctx, 'forma-row')), content)
    }
    case 'Column': {
      if (evalProp(el, 'tag', ctx) === 'label') return h('label', withKey(buildAriaAndDomAttrs(el, ctx)), content)
      if (evalProp(el, 'tag', ctx) === 'fragment') return children
      if (evalProp(el, 'tag', ctx) === 'fieldset') return h('fieldset', withKey(buildAriaAndDomAttrs(el, ctx)), content)
      if (evalProp(el, 'tag', ctx) === 'radio-card') {
        const attrs = buildAriaAndDomAttrs(el, ctx)
        const onChange = attrs.onClick
        delete attrs.onClick
        return h('label', withKey(attrs), [
          h('input', {
            type: 'radio',
            name: evalProp(el, 'name', ctx),
            value: evalProp(el, 'value', ctx),
            checked: Boolean(evalProp(el, 'checked', ctx)),
            onChange,
          }),
          ...children,
        ])
      }
      return h('div', withKey(buildAriaAndDomAttrs(el, ctx, 'forma-col')), content)
    }
    case 'Frame':
    case 'Stack':
    case 'Surface':
      return evalProp(el, 'tag', ctx) === 'fragment'
        ? children
        : h('div', withKey(buildAriaAndDomAttrs(el, ctx, 'forma-surface')), content)
    case 'SurfaceBox':
      return null
    case 'Spacer':
      return h('span', withKey(buildAriaAndDomAttrs(el, ctx, 'toolbar-spacer')), [])
    case 'Divider':
      return h('span', withKey(buildAriaAndDomAttrs(el, ctx, 'vt-sep')), [])
    case 'CommandText': {
      const tag = evalProp(el, 'tag', ctx)
      return h(
        tag === 'small' || tag === 'strong' || tag === 'legend' || tag === 'kbd' || tag === 'p' ? tag : 'span',
        withKey(buildAriaAndDomAttrs(el, ctx)),
        content,
      )
    }
    case 'Text':
    case 'Span':
      return h('span', withKey(buildAriaAndDomAttrs(el, ctx)), content)
    case 'Strong':
      return h('strong', withKey(buildAriaAndDomAttrs(el, ctx)), content)
    case 'Paragraph':
      return h('p', withKey(buildAriaAndDomAttrs(el, ctx)), content)
    case 'Keycap':
      return h('kbd', withKey(buildAriaAndDomAttrs(el, ctx, 'forma-kbd')), content)
    case 'Badge':
      return h('span', withKey(buildAriaAndDomAttrs(el, ctx, 'forma-badge')), content)
    case 'StatusDot':
      return h('i', withKey(buildAriaAndDomAttrs(el, ctx, 'status-dot')), [])
    case 'Scroll':
      return evalProp(el, 'tag', ctx) === 'fragment'
        ? children
        : h('div', withKey(buildAriaAndDomAttrs(el, ctx)), content)
    case 'Listbox':
      return h('div', withKey(buildAriaAndDomAttrs(el, ctx)), content)
    default:
      return undefined
  }
}

function renderIconOrButtonElement(
  el: FormaElementNode,
  ctx: FormaRenderContext,
  withKey: KeyWrapper,
  children: VNodeChild[],
  content: VNodeChild[],
): VNodeChild | undefined {
  switch (el.type) {
    case 'ToolButton': {
      const attrs = withKey({
        ...buildAriaAndDomAttrs(el, ctx),
        type: 'button',
        'data-roving': evalProp(el, 'roving', ctx),
      })
      const webUrl = evalProp(el, 'webSource', ctx)
      const icon = webUrl
        ? h('span', {
            'aria-hidden': 'true',
            style: {
              display: 'inline-block',
              width: '16px',
              height: '16px',
              backgroundColor: 'currentColor',
              mask: 'url("' + String(webUrl) + '") center / contain no-repeat',
            },
          })
        : h(
            'svg',
            {
              width: Number(evalProp(el, 'size', ctx) ?? 16),
              height: Number(evalProp(el, 'size', ctx) ?? 16),
              viewBox: '0 0 24 24',
              fill: 'none',
              stroke: 'currentColor',
              'stroke-width': Number(evalProp(el, 'strokeWidth', ctx) ?? 1.8),
              'stroke-linecap': 'round',
              'stroke-linejoin': 'round',
              'aria-hidden': 'true',
            },
            evalProp(el, 'path', ctx) ? [h('path', { d: String(evalProp(el, 'path', ctx)) })] : [],
          )
      return h('button', attrs, [icon, ...content])
    }
    case 'PickIcon': {
      const url = String(evalProp(el, 'webSource', ctx))
      return h(
        'span',
        withKey({
          'aria-hidden': 'true',
          style: {
            display: 'inline-block',
            width: '16px',
            height: '16px',
            backgroundColor: 'currentColor',
            mask: 'url("' + url + '") center / contain no-repeat',
          },
        }),
      )
    }
    case 'SketchIcon':
    case 'SvgIcon': {
      const size = Number(evalProp(el, 'size', ctx) ?? 15)
      const strokeWidth = Number(evalProp(el, 'strokeWidth', ctx) ?? 2)
      const fill = String(evalProp(el, 'fill', ctx) ?? 'none')
      const pathD = evalProp(el, 'path', ctx)
      const path2D = evalProp(el, 'path2', ctx)
      const svgChildren: VNode[] = []
      if (pathD) svgChildren.push(h('path', { d: String(pathD) }))
      if (path2D) svgChildren.push(h('path', { d: String(path2D) }))
      return h(
        'svg',
        withKey({
          ...buildAriaAndDomAttrs(el, ctx),
          width: size,
          height: size,
          viewBox: '0 0 24 24',
          fill,
          stroke: fill === 'currentColor' ? 'none' : 'currentColor',
          'stroke-width': strokeWidth,
          'stroke-linecap': 'round',
          'stroke-linejoin': 'round',
          'aria-hidden': 'true',
        }),
        [...svgChildren, ...children],
      )
    }
    case 'SolidButton':
    case 'Button':
    case 'PrimaryButton':
    case 'GhostButton':
    case 'SegmentButton':
    case 'IconButton':
    case 'QuietIconButton': {
      const defaultCls =
        el.type === 'SolidButton'
          ? ''
          : el.type === 'PrimaryButton'
            ? 'btn btn-primary forma-btn'
            : el.type === 'IconButton' || el.type === 'QuietIconButton'
              ? 'icon-btn forma-icon-btn'
              : el.type === 'SegmentButton'
                ? 'forma-seg-btn'
                : 'btn forma-btn'
      const attrs = withKey(buildAriaAndDomAttrs(el, ctx, defaultCls))
      attrs.type = String(evalProp(el, 'buttonType', ctx) ?? 'button')
      if ('detail' in el.props) {
        return h('button', attrs, [
          h('span', null, String(evalProp(el, 'caption', ctx))),
          h('small', null, String(evalProp(el, 'detail', ctx))),
        ])
      }
      return h('button', attrs, content)
    }
    case 'Option':
      return renderOptionButton(el, ctx, withKey, content)
    default:
      return undefined
  }
}

function renderFormInputElement(
  el: FormaElementNode,
  ctx: FormaRenderContext,
  withKey: KeyWrapper,
  children: VNodeChild[],
  content: VNodeChild[],
): VNodeChild {
  switch (el.type) {
    case 'Fieldset':
      return h('fieldset', withKey(buildAriaAndDomAttrs(el, ctx)), content)
    case 'Legend':
      return h('legend', withKey(buildAriaAndDomAttrs(el, ctx)), content)
    case 'SolidHint':
    case 'Small':
      return h('small', withKey(buildAriaAndDomAttrs(el, ctx)), content)
    case 'RadioCard': {
      const action = el.actions.changed
      return h('label', withKey(buildAriaAndDomAttrs(el, ctx)), [
        h('input', {
          type: 'radio',
          name: evalProp(el, 'name', ctx),
          value: evalProp(el, 'value', ctx),
          checked: Boolean(evalProp(el, 'checked', ctx)),
          onChange: (event: Event) => {
            if (action && (event.target as HTMLInputElement).checked)
              ctx.onAction?.(
                action.name,
                getCompiledActionArgs(action).map(a => evalCompiledAst(a, ctx)),
                event,
              )
          },
        }),
        ...children,
      ])
    }
    case 'SelectOption':
      return h('option', withKey({ value: evalProp(el, 'value', ctx) }), content)
    case 'SelectField': {
      const changed = el.actions.changed
      const update = (value: string) => {
        if (changed) ctx.onAction?.(changed.name, [value])
      }
      return withDirectives(
        h('select', withKey({ ...buildAriaAndDomAttrs(el, ctx), 'onUpdate:modelValue': update }), children),
        [[vModelSelect, evalProp(el, 'value', ctx)]],
      )
    }
    case 'Label':
      return h('label', withKey({ ...buildAriaAndDomAttrs(el, ctx), for: evalProp(el, 'labelFor', ctx) }), content)
    case 'Slider':
    case 'Range':
      return h(
        'input',
        withKey({
          ...buildAriaAndDomAttrs(el, ctx),
          id: evalProp(el, 'id', ctx) ?? evalProp(el, 'key', ctx),
          type: 'range',
          step: 1,
          min: evalProp(el, 'min', ctx),
          max: evalProp(el, 'max', ctx),
          value: evalProp(el, 'value', ctx),
          'aria-valuetext': evalProp(el, 'ariaValueText', ctx) ?? ctx.state.valueText,
          onInput: (ev: Event) => {
            if (el.actions.changed)
              ctx.onAction?.(el.actions.changed.name, [(ev.target as HTMLInputElement).valueAsNumber], ev)
          },
        }),
      )
    case 'Checkbox': {
      const checked = Boolean(evalProp(el, 'checked', ctx))
      const bindPath = el.bindings.checked
      const labelText = evalProp(el, 'label', ctx)
      return h('label', withKey(buildAriaAndDomAttrs(el, ctx, 'auto-check forma-checkbox')), [
        h('input', {
          type: 'checkbox',
          disabled: Boolean(evalProp(el, 'disabled', ctx)),
          checked,
          onChange: (ev: Event) => {
            const next = (ev.target as HTMLInputElement).checked
            if (bindPath) ctx.onBinding?.(bindPath, next)
            if (el.actions.changed) ctx.onAction?.(el.actions.changed.name, [next], ev)
          },
        }),
        labelText ? ` ${String(labelText)}` : null,
        ...children,
      ])
    }
    case 'TextField': {
      const val = String(evalProp(el, 'value', ctx) ?? '')
      const bindPath = el.bindings.value
      const attrs = withKey(buildAriaAndDomAttrs(el, ctx, 'forma-input'))
      attrs.type = String(evalProp(el, 'inputType', ctx) ?? 'text')
      attrs.value = val
      const placeholder = evalProp(el, 'placeholder', ctx)
      if (placeholder) attrs.placeholder = String(placeholder)
      const maxlength = evalProp(el, 'maxlength', ctx)
      if (maxlength) attrs.maxlength = Number(maxlength)
      attrs.onInput = (ev: Event) => {
        const next = (ev.target as HTMLInputElement).value
        if (bindPath) ctx.onBinding?.(bindPath, next)
        if (el.actions.changed) ctx.onAction?.(el.actions.changed.name, [next], ev)
      }
      return h('input', attrs)
    }
    case 'ProgressBar':
      return h(
        'progress',
        withKey({
          ...buildAriaAndDomAttrs(el, ctx),
          max: Number(evalProp(el, 'max', ctx) ?? 100),
          value: Number(evalProp(el, 'value', ctx) ?? 0),
        }),
      )
    default:
      return h('div', withKey(buildAriaAndDomAttrs(el, ctx)), content)
  }
}

export function renderElement(
  el: FormaElementNode,
  ctx: FormaRenderContext,
  renderNodes: (nodes: FormaAstNode[], ctx: FormaRenderContext) => VNodeChild[],
  key?: unknown,
): VNodeChild {
  if (el.type === 'Frame') {
    const frameKey = evalProp(el, 'key', ctx)
    const name = evalProp(el, 'slot', ctx) ?? frameKey
    if (typeof name === 'string' && ctx.slots?.[name]) return ctx.slots[name]({ key: frameKey })
  }
  const children = renderNodes(el.children, ctx)
  const textProp = evalProp(el, 'text', ctx) ?? evalProp(el, 'label', ctx)
  const content: VNodeChild[] =
    textProp !== undefined && textProp !== null && textProp !== '' ? [String(textProp), ...children] : children
  const withKey = (attrs: Record<string, unknown>) => (key !== undefined ? { ...attrs, key } : attrs)

  return (
    renderLayoutOrDisplayElement(el, ctx, withKey, children, content) ??
    renderIconOrButtonElement(el, ctx, withKey, children, content) ??
    renderFormInputElement(el, ctx, withKey, children, content)
  )
}
