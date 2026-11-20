"""Construct rational quarter-round patches over the qualified flange contact curves."""
import gzip
import json
import math
import sys
from fractions import Fraction as Q
from pathlib import Path
from runpy import run_path

rail_math = run_path(str(Path(__file__).with_name('qualify-flange-offset-rail.py')))
product = rail_math['mul']
blossom = rail_math['blossom']


def patch(source, cap, a, b):
    local = [blossom(source, Q(u), Q(v)) for u,v in [(a,a),(a,b),(b,b)]]
    x,y,w = zip(*local)
    elevate = [1]*4
    weight = product(w,elevate)
    wall = [product(axis,elevate) for axis in (x,y)]
    top = [product(w,[Q(p[k]) for p in cap]) for k in range(2)]
    delta = [[x-y for x,y in zip(outer,inner)] for outer,inner in zip(wall,top)]
    squared = [x+y-z for x,y,z in zip(product(delta[0],delta[0]),
                                        product(delta[1],delta[1]),product(weight,weight))]
    # |d-1| <= |d*d-1| for horizontal half-axis d >= 0.
    axis_error = max(map(abs,squared))/min(weight)**2
    rows, weights = [], []
    rounding = relative = Q(0)
    middle = Q(math.sqrt(.5))
    for i,h in enumerate(weight):
        edge = [c[i]/h for c in wall]
        inner = [c[i]/h for c in top]
        ideal = [[*edge,11],[*edge,12],[*inner,12]]
        rounded = [[float(v) for v in point] for point in ideal]
        rounding = max(rounding,*(sum(abs(Q(f)-v) for f,v in zip(out,p))
                                   for out,p in zip(rounded,ideal)))
        ideal_weights = [h,h*middle,h]
        row_weights = list(map(float,ideal_weights))
        relative = max(relative,*(abs(Q(f)/v-1) for f,v in zip(row_weights,ideal_weights)))
        rows.append(rounded)
        weights.append(row_weights)
    # |middle / sqrt(1/2) - 1| <= |2*middle^2-1|.
    relative += (1+relative)*abs(2*middle**2-1)
    # Positive Bernstein weights: normalized weighted average moves by at
    # most 2*maxNorm*relative/(1-relative), plus Cartesian pole rounding.
    max_norm = max(sum(map(lambda v: abs(Q(v)),p)) for row in rows for p in row)+rounding
    bound = axis_error+rounding+2*max_norm*relative/(1-relative)
    assert bound < Q('0.001')
    surface = dict(degreeU=5,degreeV=2,knotsU=[a]*6+[b]*6,knotsV=[0]*3+[1]*3,
                   controlPoints=rows,weights=weights,periodicU=False,periodicV=False)
    return surface, math.nextafter(float(bound),math.inf)


def read(root,name):
    with gzip.open(root/name,'rt') as stream:
        return json.load(stream)


if __name__=='__main__':
    root = Path(sys.argv[1])
    source = read(root,'elliptical-rim-request.json.gz')['model']
    output = []
    for rail in read(root,'elliptical-rim-cubic-rails.json.gz'):
        curve = source['edges'][rail['edge']]['curve']
        assert curve['degree']==2 and curve['knots']==[0,0,0,1,1,1]
        net = [[Q(p[0])*Q(w),Q(p[1])*Q(w),Q(w)] for p,w in zip(curve['controlPoints'],curve['weights'])]
        patches = []
        for a,b,cap in zip(rail['breaks'][:-1],rail['breaks'][1:],rail['bezierPieces'],strict=True):
            surface,error = patch(net,cap,a,b)
            patches.append(dict(surface=surface,sectionRadiusErrorUpperMm=error))
        output.append(dict(edge=rail['edge'],patches=patches))
    (root/'elliptical-rim-transition-patches.json.gz').write_bytes(gzip.compress(json.dumps(output,separators=(',',':')).encode(),mtime=0))
    print(sum(len(r['patches']) for r in output), max(p['sectionRadiusErrorUpperMm'] for r in output for p in r['patches']))
