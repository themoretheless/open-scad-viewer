"""Fit the inward unit offset and certify it against the existing chord enclosure."""
import gzip
import json
import math
import sys
import subprocess
from fractions import Fraction as Q
from pathlib import Path


def mul(a, b):
    m, n = len(a)-1, len(b)-1
    return [sum(a[i]*b[k-i]*Q(math.comb(m,i)*math.comb(n,k-i),math.comb(m+n,k))
                for i in range(max(0,k-n),min(m,k)+1)) for k in range(m+n+1)]


def diff(a):
    return [(len(a)-1)*(y-x) for x,y in zip(a,a[1:])]


def blossom(net, u, v):
    return [(1-u)*(1-v)*a + (u+v-2*u*v)*b + u*v*c for a,b,c in zip(*net)]


def derivatives(net, t):
    h = blossom(net,t,t)
    first = [2*((1-t)*(b-a)+t*(c-b)) for a,b,c in zip(*net)]
    second = [2*(a-2*b+c) for a,b,c in zip(*net)]
    pos = [v/h[2] for v in h[:2]]
    vel = [(first[k]-pos[k]*first[2])/h[2] for k in range(2)]
    acc = [(second[k]-pos[k]*second[2]-2*vel[k]*first[2])/h[2] for k in range(2)]
    speed = math.hypot(*vel)
    curvature = float(vel[0]*acc[1]-vel[1]*acc[0])/speed**3
    return [float(v)*(1-curvature) for v in vel]


def axial_contact(source, end):
    poles=source['controlPoints']
    point=poles[-1 if end else 0]
    before,after=poles[-2:] if end else poles[:2]
    dx,dy=[Q(after[k])-Q(before[k]) for k in range(2)]
    assert (dx==0)!=(dy==0)
    length=abs(dx)+abs(dy)
    return [float(Q(point[0])-dy/length),float(Q(point[1])+dx/length),point[2]]


def fit(rail, source, shared_ends=False):
    chord = rail['capContact']
    assert chord['degree']==1 and set(chord['weights'])=={1}
    net = [[Q(p[0])*Q(w),Q(p[1])*Q(w),Q(w)] for p,w in zip(source['controlPoints'],source['weights'])]
    knots = chord['knots'][1:-1]
    pieces = []
    extra = angle = Q(0)
    for i,(a,b) in enumerate(zip(knots,knots[1:])):
        left,right = chord['controlPoints'][i:i+2]
        start=axial_contact(source,False) if shared_ends and a==0 else left
        end=axial_contact(source,True) if shared_ends and b==1 else right
        v,w = derivatives(net,Q(a)),derivatives(net,Q(b))
        poles = [start,[start[k]+(b-a)*v[k]/3 for k in range(2)]+[12],
                 [end[k]-(b-a)*w[k]/3 for k in range(2)]+[12],end]
        for j,p in enumerate(poles):
            extra = max(extra,sum(abs(Q(p[k])-((3-j)*Q(left[k])+j*Q(right[k]))/3) for k in range(2)))
        local = [blossom(net,Q(u),Q(v)) for u,v in [(a,a),(a,b),(b,b)]]
        x,y,h = zip(*local)
        tangent = [[l-r for l,r in zip(mul(diff(c),h),mul(c,diff(h)))] for c in (x,y)]
        dx,dy = [diff([Q(p[k]) for p in poles]) for k in range(2)]
        cross = [l-r for l,r in zip(mul(dx,tangent[1]),mul(dy,tangent[0]))]
        dot = [l+r for l,r in zip(mul(dx,tangent[0]),mul(dy,tangent[1]))]
        assert min(dot)>0
        angle=max(angle,max(map(abs,cross))/min(dot))
        pieces.append(poles)
    position=Q(rail['capErrorUpperMm'])+extra
    assert position<Q('0.001') and angle<Q('0.00001')
    return dict(edge=rail['edge'],degree=3,breaks=knots,bezierPieces=pieces,
                positionUpperMm=math.nextafter(float(position),math.inf),
                tangentAngleToSourceUpperRad=math.nextafter(float(angle),math.inf))


if __name__=='__main__':
    root=Path(sys.argv[1])
    def read(name):
        with gzip.open(root/name,'rt') as stream:
            return json.load(stream)
    source=read('elliptical-rim-request.json.gz')['model']
    result=[]
    for rail in read('elliptical-rim-contact-curves.json.gz')['rails']:
        curve=source['edges'][rail['edge']]['curve']
        planar={**curve,'controlPoints':[p[:2] for p in curve['controlPoints']]}
        request=dict(op='curve_offset_bounded',curve=planar,distance=1,toleranceMm=0.0004,maxCells=8192)
        response=json.loads(subprocess.check_output([sys.argv[2]],input=json.dumps(request).encode()))['value']
        chord,*rest=response['curves']
        for following in rest:
            assert chord['controlPoints'][-1]==following['controlPoints'][0]
            assert chord['knots'][-1]==following['knots'][0] and following['degree']==1
            chord['controlPoints'].extend(following['controlPoints'][1:])
            chord['weights'].extend(following['weights'][1:])
            chord['knots']=chord['knots'][:-1]+following['knots'][2:]
        assert response['report']['accepted'] and response['report']['wholeCurve']
        rail['capContact']={**chord,'controlPoints':[[*p,12] for p in chord['controlPoints']]}
        rail['capErrorUpperMm']=response['report']['errorUpperMm']
        result.append(fit(rail,curve,'--shared-ends' in sys.argv[3:]))
    (root/'elliptical-rim-cubic-rails.json.gz').write_bytes(gzip.compress(json.dumps(result,separators=(',',':')).encode(),mtime=0))
    print(max(r['positionUpperMm'] for r in result),max(r['tangentAngleToSourceUpperRad'] for r in result))
