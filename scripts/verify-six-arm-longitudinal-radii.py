"""Certify principal radii over six outboard roof midlines of a saved placed body."""
import argparse
import hashlib
import json
import runpy
from fractions import Fraction as Q
from pathlib import Path

helpers = runpy.run_path(str(Path(__file__).with_name('verify-six-arm-panel-seams.py')))
scale = Q(17325,32768)

def dot(a,b):
    return sum(x*y for x,y in zip(a,b))

def cross(a,b):
    return [a[(i+1)%3]*b[(i+2)%3]-a[(i+2)%3]*b[(i+1)%3] for i in range(3)]

def chart(face, model, placement):
    s = face['surface']
    p = s['controlPoints']
    assert all(w==1 for row in s['weights'] for w in row)
    degrees = [s['degreeU'],s['degreeV']]
    bounds = []
    for key,n in zip(['knotsU','knotsV'],degrees):
        k = list(map(Q,s[key]))
        assert k == [k[0]]*(n+1)+[k[-1]]*(n+1)
        bounds.append((k[0],k[-1]))
    def project(point):
        delta = [Q(point[i])-placement[i][3] for i in range(3)]
        return [sum(placement[i][j]*delta[i] for i in range(3)) for j in range(2)]
    a = project(p[0][0])
    u = [x-y for x,y in zip(project(p[-1][0]),a)]
    v = [x-y for x,y in zip(project(p[0][-1]),a)]
    for i,row in enumerate(p):
        for j,point in enumerate(row):
            assert project(point)==[a[k]+u[k]*i/degrees[0]+v[k]*j/degrees[1] for k in range(2)]
    det = u[0]*v[1]-u[1]*v[0]
    assert det>0
    def uv(x,y):
        x,y=x-a[0],y-a[1]
        return tuple(lo+(hi-lo)*f/det for (lo,hi),f in zip(bounds,(v[1]*x-v[0]*y,u[0]*y-u[1]*x)))
    assert not face['holes']
    polygon=[]
    for co in model['loops'][face['outer']]['coedges']:
        pc=co['pcurve']
        assert pc['degree']==1 and len(pc['controlPoints'])==2
        polygon.append(tuple(map(Q,pc['controlPoints'][0])))
    def inside(pt):
        return all((b[0]-a[0])*(pt[1]-a[1]) >= (b[1]-a[1])*(pt[0]-a[0])
                   for a,b in zip(polygon,polygon[1:]+polygon[:1]))
    assert all(inside(pt) for pt in polygon)
    return uv,inside,[helpers['read_panel'](dict(bounds=bounds,heightsMm=[[pt[k] for pt in row] for row in p])) for k in range(3)]

def certify(model,placement):
    rows=[r[:3] for r in placement[:3]]
    assert placement[3]==[0,0,0,1] and all(dot(a,b)==int(i==j) for i,a in enumerate(rows) for j,b in enumerate(rows))
    charts=[chart(f,model,placement) for f in model['faces'][:-7]]
    reports=[]
    for x,y,target in [(0,-1,'2.55'),(0,1,'2.62'),(-1,0,'2.72'),(1,0,'2.84'),(-1,1,'0.87'),(1,-1,'0.93')]:
        matches=[]
        for index,(uv,inside,nets) in enumerate(charts):
            start,end=(uv(t*scale*x,t*scale*y) for t in [8,12])
            if not (inside(start) and inside(end)):
                continue
            # Convex trim contains the entire segment. Exact restriction of all
            # first and second derivatives must be constant along it.
            axes=[helpers['edge_jets'](net,start,end)[1:] for net in nets]
            assert all(all(not (p.keys()-{0}) for p in axis) for axis in axes)
            u,v,uu,uv2,vv=([p.get(0,0) for p in polys] for polys in zip(*axes))
            n=cross(u,v)
            e,f,g=dot(u,u),dot(u,v),dot(v,v)
            l,m,h=dot(n,uu),dot(n,uv2),dot(n,vv)
            assert l*h==m*m and dot(n,n)>0
            trace_num=g*l-2*f*m+e*h
            r2=dot(n,n)**3/trace_num**2
            tol=Q(1,10**6)
            assert (Q(target)-tol)**2<=r2<=(Q(target)+tol)**2
            matches.append(dict(face=index+1,radiusSquaredMm2=str(r2)))
        assert matches,(x,y)
        reports.append(dict(direction=[x,y],targetMm=target,charts=matches))
    return reports

if __name__=='__main__':
    if not __debug__:
        raise SystemExit('Run with Python assertions enabled')
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model',type=Path)
    parser.add_argument('placement',type=Path)
    args=parser.parse_args()
    payload=args.model.read_bytes()
    result=certify(json.loads(payload),json.loads(args.placement.read_text(),parse_float=Q))
    print(json.dumps(dict(bodySha256=hashlib.sha256(payload).hexdigest(),chartRange=[8,12],chartScaleMm=str(scale),radiusToleranceMm=1e-6,branches=result),indent=2))
