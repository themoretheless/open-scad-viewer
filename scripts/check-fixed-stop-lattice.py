"""Exact fixed-plane feasibility for binary64 Bezier controls near a shared edge."""
import argparse
from fractions import Fraction as Q
from functools import reduce
import gzip
import json
import math
from pathlib import Path


def dot(a, b):
    return sum(x*y for x, y in zip(a, b))


def cross(a, b):
    return [a[(i+1)%3]*b[(i+2)%3]-a[(i+2)%3]*b[(i+1)%3] for i in range(3)]


def bezout(a, b):
    r, s, t = abs(a), 1, 0
    n, u, v = abs(b), 0, 1
    while n:
        k = r//n
        r, n, s, u, t, v = n, r-k*n, u, s-k*u, v, t-k*v
    return r, s if a >= 0 else -s, t if b >= 0 else -t


def assess(target, apex, normal, tolerance):
    # In a single binary exponent bin every binary64 coordinate is an
    # integer multiple of its ULP. Use the finest of the three spacings:
    # the resulting isotropic lattice contains every allowed control point.
    exponents = []
    for coord in target:
        value = abs(coord)
        if value <= tolerance:
            raise ValueError('Box crosses zero')
        e = math.frexp(float(value))[1]-1
        if not 2**Q(e) <= value-tolerance <= value+tolerance < 2**Q(e+1):
            raise ValueError('Box crosses a binary exponent boundary')
        exponents.append(e-52)
    step = 2**Q(min(exponents))
    plane = [v*step for v in normal]
    rhs = dot(normal, apex)
    denom = math.lcm(*(v.denominator for v in [*plane, rhs]))
    a,b,c = [int(v*denom) for v in plane]
    rhs = int(rhs*denom)
    g = reduce(math.gcd, (a,b,c))
    if rhs % g:
        return 0
    a,b,c,rhs = (v//g for v in (a,b,c,rhs))
    g,x,y = bezout(a,b)
    if not g:
        raise ValueError('Axis-aligned plane requires a different basis')
    _,h,k = bezout(g,c)
    origin = [rhs*h*x, rhs*h*y, rhs*k]
    u, v = [b//g,-a//g,0], [-x*c,-y*c,g]
    # Gauss reduction preserves the integer lattice and makes enumeration
    # of all nearby rows practical for nearly rational plane normals.
    while True:
        if dot(u,u)>dot(v,v):
            u,v=v,u
        q = round(Q(dot(u,v),dot(u,u)))
        if not q:
            break
        v = [j-q*i for i,j in zip(u,v)]
    delta = [t/step-z for t,z in zip(target,origin)]
    slope = Q(dot(u,v),dot(u,u))
    orth = [j-slope*i for i,j in zip(u,v)]
    vv = dot(orth,orth)
    center = dot(delta,orth)/vv
    radius2 = 3*(tolerance/step)**2
    def rows(center, square):
        width = math.isqrt(math.ceil(square))+1
        return range(math.floor(center)-width, math.ceil(center)+width+1)
    hits = 0
    for j in rows(center,radius2/vv):
        rem = radius2-(j-center)**2*vv
        if rem < 0:
            continue
        pos = dot(delta,u)/dot(u,u)-j*slope
        for i in rows(pos,rem/dot(u,u)):
            xyz = [(o+i*du+j*dv)*step for o,du,dv in zip(origin,u,v)]
            if all(abs(t-z)<=tolerance and Q(float(z))==z for t,z in zip(target,xyz)):
                hits += 1
    return hits


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model',type=Path)
    parser.add_argument('--edge',type=int,default=68)
    parser.add_argument('--stop',type=int,default=19)
    args=parser.parse_args()
    raw=args.model.read_bytes()
    m=json.loads(gzip.decompress(raw) if args.model.suffix=='.gz' else raw)
    edge=m['edges'][args.edge]['curve']
    stop=m['faces'][args.stop]
    if not any(c['edge']==args.edge for c in m['loops'][stop['outer']]['coedges']):
        raise ValueError('Edge is not on the selected face')
    net=stop['surface']['controlPoints']
    if not all(len(r)==2 and r[1]==net[0][1] for r in net):
        raise ValueError('Expected a stop with a constant pole side')
    points=[list(map(Q,p)) for p in edge['controlPoints']]
    apex=list(map(Q,net[0][1]))
    normal=cross(*[[a-b for a,b in zip(row,apex)] for row in (points[0],points[-1])])
    if not any(normal):
        raise ValueError('Fixed endpoints and pole do not determine a plane')
    tol=Q(m['toleranceMm'])
    # Store a planar curve in barycentric UV of the triangle (apex,A,B).
    # The omitted world coordinate is reconstructed exactly by the affine map.
    # Its maximum control correction bounds the whole polynomial by convexity.
    axis=max(range(3),key=lambda k:abs(normal[k]))
    a,b=points[0],points[-1]
    uv_axes=[k for k in range(3) if k!=axis]
    i,j=uv_axes
    left=[x-y for x,y in zip(a,apex)]
    right=[x-y for x,y in zip(b,apex)]
    det=left[i]*right[j]-left[j]*right[i]
    coefficients=[]
    errors=[]
    for p in points:
        d=[x-y for x,y in zip(p,apex)]
        u=(d[i]*right[j]-d[j]*right[i])/det
        v=(left[i]*d[j]-left[j]*d[i])/det
        projected=[x+u*du+v*dv for x,du,dv in zip(apex,left,right)]
        assert dot(normal,[x-y for x,y in zip(projected,apex)])==0
        errors.append(abs(projected[axis]-p[axis]))
        coefficients.append([str(u),str(v)])
    assert errors[0]==errors[-1]==0
    upper=float(max(errors))
    if Q(upper)<max(errors):
        upper=math.nextafter(upper,math.inf)
    print(json.dumps(dict(edge=args.edge,stop=args.stop,coordinateToleranceMm=float(tol),
                          representableControlsInBoxes=[assess(p,apex,normal,tol) for p in points],
                          affineTriangleBasis="pole, first edge control, last edge control",
                          rationalUV=coefficients, projectedCurveUpperMm=upper),indent=2))
