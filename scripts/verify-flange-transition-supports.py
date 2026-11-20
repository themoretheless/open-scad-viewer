"""Compare the authored flank of each rim patch with its two original supports."""
import gzip
import json
import math
import sys
from fractions import Fraction as Q
from pathlib import Path
from runpy import run_path

directory = Path(__file__).parent
core = run_path(str(directory/'verify-flange-fillet-radius.py'))
rail = run_path(str(directory/'qualify-flange-offset-rail.py'))
mul, sub = rail['mul'], core['difference']


def angle(normal, reference):
    dot = [sum(row) for row in zip(*(mul(a,b) for a,b in zip(normal,reference)))]
    lower = max(min(dot),-max(dot))
    assert lower>0, 'Tangent-plane regularity is unproven'
    return sum(max(map(abs,c)) for c in core['cross'](normal,reference))/lower


def check(surface, net):
    a,b = map(Q,(surface['knotsU'][0],surface['knotsU'][-1]))
    assert surface['knotsU']==[a]*6+[b]*6 and a<b
    unit = {**surface,'knotsU':[0]*6+[1]*6}
    def frame(side):
        return core['boundary_frame'](unit,{'pcurve':{'controlPoints':[[0,side],[1,side]]}})
    h,normal = frame(0)
    x,y,w = zip(*(rail['blossom'](net,u,v) for u,v in [(a,a),(a,b),(b,b)]))
    assert min(w)>0 and min(h[3])>0
    error = sum(max(map(abs,sub(mul(c,w),mul(d,h[3])))) for c,d in zip(h[:2],(x,y)))
    assert all(z==11*t for z,t in zip(h[2],h[3]))
    tangent = [sub(mul(rail['diff'](c),w),mul(c,rail['diff'](w))) for c in (x,y)]
    wall_angle = angle(normal,[tangent[1],[-v for v in tangent[0]],[0]*len(tangent[0])])
    cap,cap_normal = frame(1)
    assert all(z==12*t for z,t in zip(cap[2],cap[3]))
    return error/(min(w)*min(h[3])),wall_angle,angle(cap_normal,[[0],[0],[1]])


if __name__=='__main__':
    root=Path(sys.argv[1])
    def load(name):
        with gzip.open(root/name,'rt') as stream:
            return json.load(stream)
    model=load('elliptical-rim-request.json.gz')['model']
    results=[]
    for group in load('elliptical-rim-transition-patches.json.gz'):
        edge=group['edge']
        curve=model['edges'][edge]['curve']
        faces=[f['surface'] for f in model['faces'] if any(c['edge']==edge for c in model['loops'][f['outer']]['coedges'])]
        wall,=[s for s in faces if s['controlPoints'][0][0][2]==0]
        cap,=[s for s in faces if all(pt[2]==12 for row in s['controlPoints'] for pt in row)]
        assert wall['degreeV']==1 and wall['degreeU']==curve['degree']==2
        assert wall['knotsU']==curve['knots']==[0,0,0,1,1,1] and wall['knotsV']==[0,0,1,1]
        for (lo,hi),weights,pt,w in zip(wall['controlPoints'],wall['weights'],curve['controlPoints'],curve['weights'],strict=True):
            assert lo[:2]==hi[:2]==pt[:2] and [lo[2],hi[2]]==[0,12] and weights==[w,w]
        net=[[Q(p[0])*Q(w),Q(p[1])*Q(w),Q(w)] for p,w in zip(curve['controlPoints'],curve['weights'])]
        results.extend(check(p['surface'],net) for p in group['patches'])
    upper=[math.nextafter(float(max(c)),math.inf) if max(c) else 0 for c in zip(*results)]
    assert all(x<1e-7 for x in upper)
    report=dict(patches=len(results),wallPositionUpperMm=upper[0],wallNormalAngleUpperRad=upper[1],
                capPlanePositionUpperMm=0,capPlaneNormalAngleUpperRad=upper[2])
    print(report)
    (root/'elliptical-rim-transition-supports.json').write_text(json.dumps(report,indent=2)+'\n')
