import { resolveModelingSnap, snapView, type SnapGeometry } from '../src/app/modelingSnaps'

type Case = { segments: number; runs: number }

const cases: Case[] = [
  { segments: 100, runs: 10_000 },
  { segments: 400, runs: 10_000 },
  { segments: 1_000, runs: 5_000 },
]

function geometryFor(segments: number): SnapGeometry {
  return {
    points: [],
    lines: Array.from({ length: segments }, (_, index) => {
      const x = index % 50
      const y = Math.floor(index / 50)
      return [
        [x, y, 0],
        [x + 0.9, y + 0.2, 0],
      ]
    }),
    curves: [],
    arcs: [],
  }
}

for (const { segments, runs } of cases) {
  const shapes = [{ geometry: geometryFor(segments) }]
  const options = {
    view: snapView(([x, y]) => [x * 20, y * 20]),
    radius: 12,
    grid: 1,
    geometry: true,
    guides: false,
  }
  for (let warmup = 0; warmup < 500; warmup++) {
    resolveModelingSnap([9.4, 9.1, 0], shapes, options)
  }
  const started = performance.now()
  let checksum = 0
  for (let run = 0; run < runs; run++) {
    checksum += resolveModelingSnap([9.4 + (run % 7) * 0.01, 9.1, 0], shapes, options).point[0]
  }
  const elapsedMs = performance.now() - started
  console.log(
    JSON.stringify({
      segments,
      runs,
      totalMs: Number(elapsedMs.toFixed(3)),
      avgUs: Number(((elapsedMs * 1_000) / runs).toFixed(3)),
      checksum: Number(checksum.toFixed(3)),
    }),
  )
}
