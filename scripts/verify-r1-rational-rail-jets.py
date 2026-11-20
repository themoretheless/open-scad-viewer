"""Exact full-span graph residual jets for the two supports of the R1 rational panels."""
import hashlib,json,sys
from pathlib import Path
from fractions import Fraction as Q
from runpy import run_path

helpers=run_path(str(Path(__file__).with_name('verify-r1-projected-trims.py')))
mul=helpers['bernstein_product']
pieces=helpers['common_span_pieces']

def add(a,b): return [x+y for x,y in zip(a,b,strict=True)]
def scale(a,k): return [k*x for x in a]
def sub(a,b): return add(a,scale(b,-1))
def dv(a): return scale([b-x for x,b in zip(a,a[1:])],len(a)-1)
def mag(a): return max(map(abs,a))
def jadd(a,b): return [add(x,y) for x,y in zip(a,b)]
def jscale(a,k): return [scale(x,k) for x in a]
def jmul(a,b):
    return [mul(a[0],b[0]),add(mul(a[1],b[0]),mul(a[0],b[1])),
            add(add(mul(a[2],b[0]),mul(a[0],b[2])),scale(mul(a[1],b[1]),2))]


def span_bound(net,n,s,sign):
    # n is the degree across the strip. Along the rail all columns use one weight field.
    w=[p[3] for p in net[0]]
    assert min(w)>0 and all([p[3] for p in r]==w for r in net)
    floor=min(w);zero=scale(w,0);W=[w,zero,zero]
    def jet(axis):
        a,b,c=([p[axis] for p in r] for r in net)
        return [a,scale(sub(b,a),n),scale(add(sub(c,scale(b,2)),a),n*(n-1))]
    x,y,z=map(jet,range(3));lo,hi=s['knotsU'][0],s['knotsU'][-1]
    t=jscale(jadd(x,jscale(W,-lo)),Q(1)/(hi-lo))
    ct=jadd(W,jscale(t,-1)); yuv=jscale(y,sign)
    nodes=[jadd(jscale(W,r[0][2]),jscale(yuv,r[1][2]-r[0][2])) for r in s['controlPoints']]
    lifted=z
    while len(nodes)>1:
        nodes=[jadd(jmul(a,ct),jmul(b,t)) for a,b in zip(nodes,nodes[1:])]
        lifted=jmul(lifted,W)
    # R = panel height - support height at the same world (x,y) = N / W^k.
    N,Nu,Nuu=jadd(lifted,jscale(nodes[0],-1))
    k=s['degreeU']+1
    weight_rate=mag(dv(w))/floor
    rate=k*weight_rate
    accel=k*mag(dv(dv(w)))/floor+k*(k-1)*weight_rate**2
    den=floor**k
    R=mag(N)/den; Ru=mag(Nu)/den; Ruu=mag(Nuu)/den
    Rv=mag(dv(N))/den+R*rate
    Ruv=mag(dv(Nu))/den+Ru*rate
    Rvv=mag(dv(dv(N)))/den+2*Rv*rate+R*accel
    # Bound chart first and second partials, retaining cancellation in v derivatives.
    def chart(a):
        h,hu,huu=a
        V=sub(mul(dv(h),w),mul(h,dv(w)))
        vu=mag(sub(mul(dv(hu),w),mul(hu,dv(w))))/floor**2
        vv=mag(dv(V))/floor**2+2*mag(V)*weight_rate/floor**2
        return hu,V,[mag(huu)/floor,vu,vv]
    xu,xv,X=chart(x);yu,yv,Y=chart(y)
    D=sub(mul(xu,yv),mul(yu,xv))
    det=max(min(D),-max(D))/max(w)**3
    if det<=0:raise ValueError('Jacobian regularity unresolved')
    cols=[(mag(yv)/floor**2/det,mag(yu)/floor/det),(mag(xv)/floor**2/det,mag(xu)/floor/det)]
    gx,gy=[a*Ru+b*Rv for a,b in cols]
    H=[h+gx*xi+gy*yi for h,xi,yi in zip([Ruu,Ruv,Rvv],X,Y)]
    def entry(a,b):return a[0]*b[0]*H[0]+(a[0]*b[1]+a[1]*b[0])*H[1]+a[1]*b[1]*H[2]
    first=gx+gy
    delta=entry(cols[0],cols[0])+2*entry(*cols)+entry(cols[1],cols[1])
    heights=[[r[i][2] for r in s['controlPoints']] for i in (0,1)]
    support_H=max(mag(dv(dv(a))) for a in heights)/(hi-lo)**2+2*mag(dv(sub(*heights)))/(hi-lo)
    return first,delta+5*first*support_H


def audit(m):
    out=[]
    for side in (0,1):
        support=m['faces'][side]['surface'];sign=2*side-1
        for i,edge in zip((8,9,10),((18,19,20),(25,26,27))[side]):
            s=m['faces'][i]['surface'];n=s['degreeU'];q=s['degreeV']
            assert s['knotsU']==[0]*(n+1)+[1]*(n+1)
            pc=next(c['pcurve'] for c in m['loops'][m['faces'][i]['outer']]['coedges'] if c['edge']==edge)
            assert all(p[0]==side for p in pc['controlPoints'])
            k=s['knotsV'];breaks=sorted(set(k))
            assert not s['periodicU'] and not s['periodicV']
            assert all(k.count(t)<=q-2 for t in breaks[1:-1]), "Interior rail knots require C2"
            assert all(w>0 for row in s['weights'] for w in row)
            assert all(support['knotsU'][0]<=x<=support['knotsU'][-1] and 0<=sign*y<=1
                       for x,y,_ in s['controlPoints'][side*(len(s['controlPoints'])-1)])
            net=list(zip(s['controlPoints'],s['weights']))
            if side:net.reverse()
            rows=[pieces([tuple(a*h for a in p)+(h,) for p,h in zip(r,w)],k,q,breaks) for r,w in net[:3]]
            fields=[span_bound(span,n,support,sign) for span in zip(*rows,strict=True)]
            g,h=map(max,zip(*fields))
            out.append(dict(edge=edge,spans=len(fields),normalChordUpper=str(g),tensorUpperPerMm=str(h),
                            within=g<=Q(1,10**7) and h<=Q(1,10**6)))
    return out

if __name__=='__main__':
    if not __debug__:raise RuntimeError('Assertions required')
    raw=Path(sys.argv[1]).read_bytes();m=json.loads(raw,parse_float=lambda v:Q(float(v)))
    # Check the affine graph and exact common projected rail before comparing jets.
    reference=helpers['inspect'](m)
    assert all(r['exact'] and Q(r['spatialDifferenceUpperMm'])<=m['toleranceMm'] for r in reference)
    print(json.dumps(dict(modelSha256=hashlib.sha256(raw).hexdigest(),seams=audit(m)),indent=2))
