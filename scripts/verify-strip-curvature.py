"""Bound absolute principal curvature on entire polynomial strip charts."""
import hashlib
import json
import sys
from fractions import Fraction as Q
from pathlib import Path


def derivative(net, axis):
    if axis == 1:
        return list(zip(*derivative(list(zip(*net)), 0)))
    degree = len(net)-1
    return [[tuple(degree*(b-a) for a,b in zip(p,q)) for p,q in zip(r,s)]
            for r,s in zip(net,net[1:])]


def split(net, axis):
    if axis == 1:
        return [list(zip(*half)) for half in split(list(zip(*net)),0)]
    left, right = [], []
    while len(net)>1:
        left.append(net[0])
        right.append(net[-1])
        net = [[tuple((a+b)/2 for a,b in zip(p,q)) for p,q in zip(r,s)]
               for r,s in zip(net,net[1:])]
    return left+net,net+right[::-1]


def bound(net):
    u,v = derivative(net,0),derivative(net,1)
    uu,uv,vv = derivative(u,0),derivative(u,1),derivative(v,1)
    def coefficients(rows,i):
        return [p[i] for r in rows for p in r]
    def maximum(rows,i):
        return max(map(abs,coefficients(rows,i)))
    def floor(rows,i):
        a=coefficients(rows,i)
        return max(min(a),-max(a))
    xu,yv=floor(u,0),floor(v,1)
    if min(xu,yv)<=0:
        return None
    # x_v=0 throughout. Chain rule for z=h(x,y); each bound applies
    # throughout the patch by the Bernstein convex-hull property.
    fy=maximum(v,2)/yv
    fx=(maximum(u,2)+fy*maximum(u,1))/xu
    yy=(maximum(vv,2)+fy*maximum(vv,1))/yv**2
    xy=(maximum(uv,2)+fy*maximum(uv,1)+yy*maximum(u,1)*maximum(v,1))/(xu*yv)
    xx=(maximum(uu,2)+fx*maximum(uu,0)+fy*maximum(uu,1)+
        2*xy*maximum(u,0)*maximum(u,1)+yy*maximum(u,1)**2)/xu**2
    return max(xx,yy)+xy


def inspect(surface,limit,max_depth):
    net=surface['controlPoints']
    for k,n in [('U',len(net)),('V',len(net[0]))]:
        knots=surface['knots'+k]
        if (surface['periodic'+k] or n<3 or n!=surface['degree'+k]+1 or
            knots!=[knots[0]]*n+[knots[-1]]*n or knots[0]>=knots[-1]):
            raise ValueError('Expected a single clamped Bezier patch')
    if any(w!=1 for r in surface['weights'] for w in r) or any(
            p[0]!=r[0][0] for r in net for p in r):
        raise ValueError('Expected a polynomial strip with transverse x constant')
    stack=[(net,0)]
    upper=Q(0)
    leaves=unresolved=0
    while stack:
        patch,depth=stack.pop()
        value=bound(patch)
        if value is not None and value<=limit:
            leaves+=1
            upper=max(upper,value)
        elif depth==max_depth:
            unresolved+=1
        else:
            stack.extend((half,depth+1) for half in split(patch,depth%2))
    return dict(certifiedLeaves=leaves,unresolvedLeaves=unresolved,
                wholeSurfaceUpperPerMm=str(upper) if not unresolved else None)


if __name__=='__main__':
    raw=Path(sys.argv[1]).read_bytes()
    model=json.loads(raw,parse_float=lambda s:Q(float(s)),parse_int=Q)
    print(json.dumps(dict(modelSha256=hashlib.sha256(raw).hexdigest(),faces={
        i:inspect(model['faces'][i]['surface'],10,10) for i in map(int,sys.argv[2:])})))
