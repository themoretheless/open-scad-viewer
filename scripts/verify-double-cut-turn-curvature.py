"""Enclose both principal curvatures using outward-rounded Bernstein derivative nets."""
import json
import sys
from pathlib import Path
import numpy as np

def enclosure(lo, hi):
    return np.stack([np.nextafter(lo,-np.inf), np.nextafter(hi,np.inf)], axis=-1)

def add(a,b): return enclosure(a[...,0]+b[...,0],a[...,1]+b[...,1])
def neg(a): return -a[...,::-1]
def sub(a,b): return add(a,neg(b))
def mul(a,b):
    products=a[..., :,None]*b[...,None,:]
    return enclosure(products.min(axis=(-2,-1)),products.max(axis=(-2,-1)))
def point(n): return np.array([n,n])
def dot(a,b): return add(add(mul(a[0],b[0]),mul(a[1],b[1])),mul(a[2],b[2]))
def cross(a,b):
    return np.array([sub(mul(a[(i+1)%3],b[(i+2)%3]),mul(a[(i+2)%3],b[(i+1)%3])) for i in range(3)])
def derivative(net,axis):
    n=net.shape[axis]-1
    return mul(point(n),sub(net.take(range(1,n+1),axis=axis),net.take(range(n),axis=axis)))
def split(net,axis):
    row=net.swapaxes(axis,0)
    l,r=[row[0]],[row[-1]]
    while len(row)>1:
        row=mul(point(.5),add(row[1:],row[:-1]))
        l.append(row[0]);r.append(row[-1])
    return np.stack(l).swapaxes(axis,0),np.stack(r[::-1]).swapaxes(axis,0)
def within(nets,limit):
    u,v,uu,uv,vv=(np.stack([n[...,0].min(axis=(0,1)),n[...,1].max(axis=(0,1))],axis=-1) for n in nets)
    # A constant nonsingular shear of the tangent basis leaves the two
    # quadratic-form inequalities invariant. Centering the mixed metric
    # coefficient avoids cancellation on highly skew parameter charts.
    mid_u=u.mean(axis=-1)
    denom=mid_u @ mid_u
    if denom<=0:return False
    shear=point(float(mid_u @ v.mean(axis=-1)/denom))
    v=sub(v,mul(shear,u))
    vv=add(sub(vv,mul(mul(point(2.),shear),uv)),mul(mul(shear,shear),uu))
    uv=sub(uv,mul(shear,uu))
    normal=cross(u,v)
    norm2=dot(normal,normal)
    if norm2[0]<=0:return False
    length=enclosure(*np.sqrt(norm2))
    k=mul(point(limit),length)
    for sign in [-1,1]:
        def entry(first, second):
            return add(mul(k,first),mul(point(sign),dot(normal,second)))
        a,b,c=entry(dot(u,u),uu),entry(dot(u,v),uv),entry(dot(v,v),vv)
        if a[0]<=0 or sub(mul(a,c),mul(b,b))[0]<=0:return False
    return True

def verify(path):
    surface=json.loads(path.read_text())
    p=np.array(surface['controlPoints'])
    assert p.shape==(6,6,3) and np.isfinite(p).all()
    assert np.all(np.asarray(surface['weights'])==1)
    for axis in ('U','V'):
        assert surface['degree'+axis]==5 and surface['knots'+axis]==[0.]*6+[1.]*6
    p=np.stack([p,p],axis=-1)
    u,v=derivative(p,0),derivative(p,1)
    stack=[([u,v,derivative(u,0),derivative(u,1),derivative(v,1)],0)]
    leaves=0
    while stack:
        nets,depth=stack.pop()
        if within(nets,10):
            leaves+=1
            continue
        assert depth<26 and leaves<100000
        halves=[split(n,depth%2) for n in nets]
        stack.extend((children,depth+1) for children in zip(*halves))
    print(json.dumps(dict(certifiedRectangles=leaves,absoluteCurvatureUpperPerMm=10)))
if __name__=='__main__':
    verify(Path(sys.argv[1]))
