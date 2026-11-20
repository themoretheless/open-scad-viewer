"""Whole-seam Bernstein bounds between successive elliptical rim patches."""
import gzip
import json
import math
import sys
from pathlib import Path
from runpy import run_path

core = run_path(str(Path(__file__).with_name('verify-flange-fillet-radius.py')))
multiply = core['multiply_curve']


def endpoint_frame(patch, side):
    surface = patch['surface']
    knots = surface['knotsU']
    count = surface['degreeU']+1
    assert knots[0]<knots[-1] and knots == [knots[0]]*count+[knots[-1]]*count
    normalized = {**surface, 'knotsU': [0]*count+[1]*count}
    return core['boundary_frame'](normalized, {'pcurve':{'controlPoints':[[side,0],[side,1]]}})


def bounds(left, right):
    h,a = endpoint_frame(left,1)
    g,b = endpoint_frame(right,0)
    denominator = min(multiply(h[3],g[3]))
    assert denominator>0
    gap = sum(max(map(abs,core['difference'](multiply(x,g[3]),multiply(y,h[3]))))
              for x,y in zip(h[:3],g[:3]))/denominator
    dot = list(map(sum,zip(*(multiply(x,y) for x,y in zip(a,b)))))
    lower = max(min(dot),-max(dot))
    assert lower>0
    angle = sum(max(map(abs,c)) for c in core['cross'](a,b))/lower
    return gap,angle


if __name__=='__main__':
    root=Path(sys.argv[1])
    with gzip.open(root/'elliptical-rim-transition-patches.json.gz','rt') as stream:
        sections=json.load(stream)
    patches=[p for section in sections for p in section['patches']]
    gaps,angles=zip(*(bounds(p,q) for p,q in zip(patches,patches[1:]+patches[:1])))
    report=dict(seams=len(patches),positionUpperMm=math.nextafter(float(max(gaps)),math.inf),
                tangentPlaneAngleUpperRad=math.nextafter(float(max(angles)),math.inf),
                largestGapAfterPatch=gaps.index(max(gaps)),largestAngleAfterPatch=angles.index(max(angles)))
    print(json.dumps(report))
    assert report['positionUpperMm']<1e-7 and report['tangentPlaneAngleUpperRad']<1e-7
    (root/'elliptical-rim-transition-seams.json').write_text(json.dumps(report,indent=2)+'\n')
