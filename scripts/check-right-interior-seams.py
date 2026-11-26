"""Check the two transverse boundary jets of each qualified right connector."""
import json
import runpy
import sys
from fractions import Fraction
from pathlib import Path

import numpy as np
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.TopAbs import TopAbs_FACE

here = Path(__file__).resolve().parent
rails = runpy.run_path(str(here / 'verify-double-cut-right-contact-rails.py'))
elevate = runpy.run_path(str(here / 'check-double-cut-right-connector.py'))['elevate']
product = rails['product']


def poles(path):
    data = json.loads(path.read_text())
    p = np.vectorize(Fraction)(np.array(data['controlPoints']))
    for axis, count in zip('UV', p.shape[:2]):
        assert data['degree'+axis] == count-1 and data['knots'+axis] == [0]*count+[1]*count
    assert np.array_equal(data['weights'], np.ones(p.shape[:2]))
    return p


def bounds(directory, index, face):
    name = ('right-g2-side-0-expanded', 'right-g2-side-1')[index]
    source = poles(directory / (name+'.surface.json'))
    p = poles(directory / f'right-tangent-{index}.surface.json')
    a,b,c = [elevate(row) for row in source[-1:-4:-1]]
    degree = len(p)-1
    du = degree*np.diff(p, axis=0)
    duu = (degree-1)*np.diff(du, axis=0)
    incoming = (len(source)-1)*(a-b)
    k = np.unravel_index(np.argmax(abs(incoming)), incoming.shape)
    scale = du[0][k]/incoming[k]
    assert scale > 0
    start = [p[0]-a, du[0]-scale*incoming,
             duu[0]-scale**2*(len(source)-1)*(len(source)-2)*(a-2*b+c)]
    # For the opposite face F=x+y+z-x²/4-1 check F, F_u and F_uu.
    # Each array contains Bernstein coefficients over the entire seam.
    x = p[-1,:,0]
    xu = du[-1,:,0]
    xuu = duu[-1,:,0]
    def lift(row):
        return np.array(product(row,[1]*len(x)))
    def times(first,second):
        return np.array(product(first,second))
    end = [lift(p[-1].sum(axis=1)-1)-times(x,x)/4,
           lift(du[-1].sum(axis=1))-times(x,xu)/2,
           lift(duu[-1].sum(axis=1))-(times(xu,xu)+times(x,xuu))/2]
    maximum = lambda arr: float(max(abs(arr).flat))
    curve = rails['edge'](p[-1].astype(float))
    common = BRepAlgoAPI_Common(curve,face)
    assert common.IsDone()
    length = rails['helpers']['length']
    total, shared = length(curve), length(common.Shape())
    assert total>0 and abs(shared-total)<1e-8
    return dict(side=index,sourcePanel=name,parameterScale=float(scale),
                startJetComponentBounds=[maximum(row) for row in start],
                endImplicitJetBounds=[maximum(row) for row in end],
                endRailMm=total,overlapOnFace7Mm=shared)


if __name__=='__main__':
    directory = Path(sys.argv[1])
    model = rails['helpers']['model']
    faces = list(model['members'](model['read'](directory/'left-g2-turn-solid.step'),TopAbs_FACE))
    rows = [bounds(directory,i,faces[7]) for i in range(2)]
    print(json.dumps(rows,indent=2))
    assert all(max(r['startJetComponentBounds']+r['endImplicitJetBounds'])<1e-11 for r in rows)
    (directory/'right-tangent-transverse-seams.json').write_text(json.dumps(rows,indent=2)+'\n')
