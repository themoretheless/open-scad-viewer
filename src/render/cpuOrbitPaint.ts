import type { CpuOrbitFrame } from './cpuOrbitScene'
/** Uses the already ordered/projected scene, including its transparency splits. */
export function paintCpuOrbit(
  ctx: CanvasRenderingContext2D,
  { count, points, colors, opacities, strokes }: CpuOrbitFrame,
  width: number,
  height: number,
  size: number,
  left: number,
  top: number,
  cssWidth: number,
) {
  ctx.setTransform(1, 0, 0, 1, 0, 0)
  ctx.clearRect(0, 0, width, height)
  ctx.setTransform(width / size, 0, 0, height / size, (-left * width) / size, (-top * height) / size)
  ctx.lineWidth = size / cssWidth
  ctx.lineJoin = 'round'
  // Setting a colour parses its text, so it is set only when it changes.
  let color = '',
    opacity = -1
  for (let i = 0, o = 0; i < count; i++, o += 6) {
    if (opacities[i] !== opacity) ctx.globalAlpha = opacity = opacities[i]!
    if (colors[i] !== color) ctx.fillStyle = ctx.strokeStyle = color = colors[i]!
    ctx.beginPath()
    ctx.moveTo(points[o]!, points[o + 1]!)
    ctx.lineTo(points[o + 2]!, points[o + 3]!)
    ctx.lineTo(points[o + 4]!, points[o + 5]!)
    ctx.closePath()
    ctx.fill()
    if (strokes[i]) ctx.stroke()
  }
  ctx.globalAlpha = 1
}
