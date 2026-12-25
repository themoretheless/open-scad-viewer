/* global SESSION_TOKEN, WEB_PREVIEW_URL, sceneFor */
// Keep Studio's editable artboard alive when the composited window is selected.
export function mountWindow() {
  const canvas = document.querySelector('#canvas')
  const group = canvas.parentElement
  const style = document.createElement('style')
  style.textContent = `
  #solid-bar {display:flex; align-items:center; gap:4px; padding:5px 9px; flex-wrap:wrap; background:#201f1d; border-block:1px solid #393733}
  #solid-bar button {font:12px system-ui; background:transparent; color:#ccc6bc; padding:5px 9px; border:1px solid transparent; border-radius:6px; cursor:pointer}
  #solid-bar button:hover {background:#38342f}
  #solid-bar button[aria-pressed=true] {background:#423226; color:#ffb06d; border-color:#785032}
  #solid-bar output {margin-left:auto;color:#c9c1b5;font:12px system-ui}
  #solid-view {flex:1; min-height:0; overflow:auto; display:flex; padding:18px; background:radial-gradient(#454039 1px,transparent 1px) 0 0/18px 18px; position:relative}
  #solid-view iframe {width:1280px;height:800px;border:0;transform-origin:top left;display:block}
  #solid-view .web-frame, #solid-view img {margin:auto; flex:none; max-width:none; box-shadow:0 8px 30px #0005; outline:1px solid #524e46}
  #solid-view small {position:absolute;top:4px;left:12px;max-width:95%;background:#211f1c;color:#ffc38c;white-space:pre-wrap}
  #solid-view[hidden], .solid-active #canvas, .solid-active>.canvas-corner {display:none!important}
  #canvas {align-items:safe center!important;justify-content:safe center!important}
  #canvas #preview {max-width:none!important}
  `
  document.head.append(style)
  const bar = document.createElement('div')
  bar.id = 'solid-bar'
  bar.innerHTML =
    '<button data-mode="window">Всё окно</button><button data-mode="native">Нативное окно</button><button data-mode="crop" hidden>Компонент</button><button data-mode="part">Макет</button><output></output><button data-size="out" aria-label="Уменьшить">−</button><button data-size="reset" title="Масштаб 100%">100%</button><button data-size="in" aria-label="Увеличить">+</button><button data-size="fit">Вписать</button>'
  const view = document.createElement('div')
  view.id = 'solid-view'
  const img = new Image()
  img.alt = 'OpenSCAD · Solid'
  img.hidden = true
  const note = document.createElement('small')
  const frame = document.createElement('div')
  frame.className = 'web-frame'
  const web = document.createElement('iframe')
  web.title = 'OpenSCAD · Web'
  web.src = WEB_PREVIEW_URL
  frame.append(web)
  view.append(frame, img, note)
  canvas.before(bar, view)
  let auto = true,
    scale = 1,
    full = true,
    native = false,
    version = 0,
    url
  const cropButton = bar.querySelector('[data-mode="crop"]')
  let region,
    cropped = false,
    manual = false
  const output = bar.querySelector('output')
  function resize(next = scale) {
    if (!full || !view.clientWidth) return
    const { x, y, width, height } = cropped && region ? region : { x: 0, y: 0, width: 1280, height: 800 }
    const fit = Math.min(1, (view.clientWidth - 40) / width, (view.clientHeight - 40) / height)
    scale = auto ? Math.max(0.01, fit) : Math.max(0.1, Math.min(4, next))
    web.style.transform = `scale(${scale}) translate(${-x}px,${-y}px)`
    frame.style.overflow = 'hidden'
    frame.style.width = img.style.width = width * scale + 'px'
    frame.style.height = img.style.height = height * scale + 'px'
    view.scrollLeft = (view.scrollWidth - view.clientWidth) / 2
    view.scrollTop = (view.scrollHeight - view.clientHeight) / 2
    output.textContent = Math.round(scale * 100) + '%'
  }
  function mode(choice) {
    cropped = choice === 'crop'
    full = choice !== 'part'
    native = choice === 'native'
    frame.hidden = native
    img.hidden = !native || !url
    note.hidden = !native
    if (native) render()
    group.classList.toggle('solid-active', full)
    view.hidden = !full
    for (const b of bar.querySelectorAll('[data-mode]'))
      b.setAttribute('aria-pressed', String(b.dataset.mode === choice))
    output.hidden = !full
    if (full) resize()
    else
      requestAnimationFrame(() => {
        if (!full) document.querySelector('.canvas-tools [data-fit]')?.click()
      })
  }
  const origin = new URL(WEB_PREVIEW_URL).origin
  let selectedRegion = '',
    selectedFile = '',
    requestId = 0
  function focusRegion() {
    web.contentWindow?.postMessage({ type: 'forma-focus', name: selectedRegion, id: ++requestId }, origin)
  }
  function onRegion(event) {
    if (event.origin !== origin || event.source !== web.contentWindow || event.data?.type !== 'forma-focused') return
    if (event.data.id !== requestId || !selectedRegion) return
    region = event.data.bounds
    cropButton.hidden = !region
    bar.querySelector('[data-mode="part"]').textContent = region ? 'Макет' : 'Компонент'
    if (!manual || cropped) mode(region ? (cropped ? 'crop' : 'window') : sceneFor(selectedFile) ? 'native' : 'part')
  }
  window.addEventListener('message', onRegion)
  web.addEventListener('load', focusRegion)
  bar.onclick = e => {
    const { mode: choice, size } = e.target.dataset
    if (choice) {
      manual = true
      if (choice === 'window' && !cropped) {
        selectedRegion = ''
        cropButton.hidden = true
        focusRegion()
      }
      return mode(choice)
    }
    if (!size) return
    if (!full)
      return document
        .querySelector(size === 'fit' ? '.canvas-tools [data-fit]' : '.canvas-tools [data-zoom="' + size + '"]')
        ?.click()
    auto = size === 'fit'
    resize(size === 'reset' ? 1 : scale * (size === 'in' ? 1.2 : 1 / 1.2))
  }
  view.addEventListener(
    'wheel',
    e => {
      if (!e.ctrlKey && !e.metaKey) return
      e.preventDefault()
      auto = false
      resize(scale * Math.exp(-e.deltaY * 0.005))
    },
    { passive: false },
  )
  const observer = new ResizeObserver(() => resize())
  observer.observe(view)
  mode('window')
  async function render() {
    if (!native) return
    const id = ++version
    img.hidden = true
    note.textContent = 'Обновление…'
    try {
      const res = await fetch('/__solid_files', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', 'X-Forma-Session': SESSION_TOKEN },
        body: JSON.stringify({ render: true, scene: sceneFor(selectedFile) }),
      })
      if (!res.ok) throw Error((await res.json()).error)
      const blob = await res.blob()
      if (id !== version) return
      if (url) URL.revokeObjectURL(url)
      img.src = url = URL.createObjectURL(blob)
      img.hidden = !native
      note.textContent = ''
      resize()
    } catch (err) {
      if (id === version) note.textContent = 'Ошибка предпросмотра · ' + err.message
    }
  }
  import.meta.hot?.dispose(() => {
    window.removeEventListener('message', onRegion)
    observer.disconnect()
    if (url) URL.revokeObjectURL(url)
    style.remove()
    bar.remove()
    view.remove()
  })
  function selectFile(path) {
    manual = false
    ++version
    cropButton.hidden = true
    selectedFile = path.split('/').at(-1)
    selectedRegion = path.endsWith('.ui') ? path.split('/').at(-1).split('.')[0] : ''
    if (['SolidHint', 'CommandText'].includes(selectedRegion)) selectedRegion = 'ExportFormats'
    bar.querySelector('[data-mode="part"]').textContent = sceneFor(selectedFile) ? 'Компонент' : 'Макет'
    if (selectedRegion || path.endsWith('.html')) mode('window')
    focusRegion()
  }
  function update(changedFiles) {
    if (changedFiles.some(name => name.endsWith('.html'))) {
      web.src = WEB_PREVIEW_URL + '?template=' + Date.now()
    }
    if (native) render()
    else if (selectedRegion && changedFiles.some(name => name.endsWith('.ui'))) focusRegion()
  }
  return {
    selectFile,
    update,
    followSelection() {
      if (selectedRegion) focusRegion()
    },
  }
}
