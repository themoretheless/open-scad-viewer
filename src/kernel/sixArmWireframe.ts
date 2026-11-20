import type { SixArmPreview } from './sixArmPreview'
import { createNurbsSurfaceEvaluator } from './nurbsSurface'

/** Rounded display coordinates only. Keep the exact panel artifact for modeling. */
export function sixArmWireframe(preview: SixArmPreview) {
  const lines: [number, number, number][][] = []
  const seen = new Set<string>()
  const scale = 17325 / 32768
  for (const panel of preview.panels) {
    const [[x,X],[y,Y]] = panel.bounds as [[number,number],[number,number]]
    const du = panel.heightsMm.length - 1, dv = panel.heightsMm[0]!.length - 1
    const knots = (a:number,b:number,d:number) => [...Array(d+1).fill(a),...Array(d+1).fill(b)]
    const controlPoints = panel.heightsMm.map((row,i) => row.map((z,j) => {
      const [numerator,denominator='1'] = z.split('/')
      return [scale*(x+(X-x)*i/du),scale*(y+(Y-y)*j/dv),Number(numerator)/Number(denominator)]
    }))
    const evaluate = createNurbsSurfaceEvaluator({degreeU:du,degreeV:dv,knotsU:knots(x,X,du),knotsV:knots(y,Y,dv),
      controlPoints,weights:panel.heightsMm.map(row=>row.map(()=>1))})
    try {
      for (const [i,a] of panel.polygon.entries()) {
        const b=panel.polygon[(i+1)%panel.polygon.length]!
        const key=[a.join(','),b.join(',')].sort().join('|')
        if (seen.has(key)) continue
        seen.add(key)
        lines.push(Array.from({length:17},(_,k)=>evaluate(a[0]!+(b[0]!-a[0]!)*k/16,a[1]!+(b[1]!-a[1]!)*k/16).point))
      }
    } finally { evaluate.dispose() }
  }
  return lines
}
