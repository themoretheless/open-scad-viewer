"""Exact graph-jet bounds along shared clamped constant-v Bezier rails."""
from fractions import Fraction as Q
from math import comb
from pathlib import Path
import hashlib,json,sys


def mul(a,b):
    m,n=len(a)-1,len(b)-1
    return [sum(a[i]*b[k-i]*Q(comb(m,i)*comb(n,k-i),comb(m+n,k))
                for i in range(max(0,k-n),min(m,k)+1)) for k in range(m+n+1)]


def sub(a,b):
    if len(a)<len(b): a=mul(a,[1]*(1+len(b)-len(a)))
    if len(b)<len(a): b=mul(b,[1]*(1+len(a)-len(b)))
    return [x-y for x,y in zip(a,b)]


def du(a):
    return [(len(a)-1)*(y-x) for x,y in zip(a,a[1:])]


def jets(s,end):
    n=s['degreeV']; k=s['knotsV']; rows=s['controlPoints']; weights=s['weights']
    assert not s['periodicU'] and not s['periodicV']
    assert s['knotsU']==[0]*len(rows)+[1]*len(rows) and len(rows)==s['degreeU']+1
    if end:
        rows=[r[::-1] for r in rows];weights=[r[::-1] for r in weights];k=[-x for x in reversed(k)]
    assert n>=2 and k==sorted(k) and len(k)==len(rows[0])+n+1
    assert k[:n+1]==[k[0]]*(n+1) and k[n+1]>k[0]
    w=weights[0][:3]
    assert all(r[:3]==w for r in weights) and min(w)>0
    def vjet(a):
        first=[Q(n)*(a[i+1]-a[i])/(k[i+n+1]-k[i+1]) for i in range(2)]
        return first[0],(n-1)*(first[1]-first[0])/(k[n+1]-k[2])
    wv,wvv=vjet(w)
    out=[]
    for ax in range(3):
        p=[r[0][ax] for r in rows];v=[];vv=[]
        for r in rows:
            hv,hvv=vjet([r[i][ax]*w[i] for i in range(3)])
            pv=(hv-wv*r[0][ax])/w[0]
            v.append(pv);vv.append((hvv-wvv*r[0][ax]-2*wv*pv)/w[0])
        out.append((du(p),v,du(du(p)),du(v),vv,p))
    return out


def graph(j):
    x,y,z=j
    # Inverse XY Jacobian columns (numerators) and determinant.
    cols=[(y[1],[-v for v in y[0]]),([-v for v in x[1]],x[0])]
    det=sub(mul(x[0],y[1]),mul(x[1],y[0]))
    if max(det)<0:
        det=[-v for v in det];cols=[([-v for v in a],[-v for v in b]) for a,b in cols]
    assert min(det)>0
    def add(a,b):return sub(a,[-v for v in b])
    grad=[add(mul(z[0],a),mul(z[1],b)) for a,b in cols]
    h=[sub(sub(mul(det,z[i]),mul(grad[0],x[i])),mul(grad[1],y[i])) for i in [2,3,4]]
    def entry(c,d):
        return add(mul(c[0],add(mul(h[0],d[0]),mul(h[1],d[1]))),
                   mul(c[1],add(mul(h[1],d[0]),mul(h[2],d[1]))))
    return [(a,det) for a in grad]+[(entry(cols[i],cols[j]),mul(mul(det,det),det))
                                       for i,j in [(0,0),(0,1),(1,1)]]


def ratio_bound(a,b):
    if len(a)<len(b): a=mul(a,[1]*(1+len(b)-len(a)))
    if len(b)<len(a): b=mul(b,[1]*(1+len(a)-len(b)))
    assert min(b)>0
    return max(abs(x)/y for x,y in zip(a,b))


def compare(model,edge):
    uses=[(f,c) for f in model['faces'] for c in model['loops'][f['outer']]['coedges'] if c['edge']==edge]
    assert len(uses)==2
    fields=[];rails=[]
    for f,c in uses:
        pc=c['pcurve'];a,b=pc['controlPoints']
        assert not c.get('trim') and pc['degree']==1 and pc['weights']==[1,1] and a[1]==b[1] and {a[0],b[0]}=={0,1}
        assert pc['knots']==[pc['knots'][0]]*2+[pc['knots'][-1]]*2 and not pc['periodic']
        assert a[1] in (0,1) and not ((a[0]>b[0]) ^ c['reversed'])
        s=f['surface'];assert s['knotsV'][0]==0 and s['knotsV'][-1]==1
        j=jets(s,a[1]==1);rails.append([v[-1] for v in j]);fields.append(graph(j))
    world=model['edges'][edge]['curve']
    assert not world['periodic'] and world['degree']+1==len(rails[0][0])
    assert world['knots']==[0]*len(rails[0][0])+[1]*len(rails[0][0])
    assert min(world['weights'])>0 and len(set(world['weights']))==1
    assert rails[0]==rails[1]==[list(axis) for axis in zip(*world['controlPoints'])]
    errors=[]
    for (a,b),(c,d) in zip(*fields):
        errors.append(ratio_bound(sub(mul(a,d),mul(c,b)),mul(b,d)))
    gx,gy,xx,xy,yy=errors
    # Frobenius dominates each world tensor component. T=B H B'/sqrt(1+g'g),
    # B=(J+)'; J maps XY to the graph tangent. sigma_min(J)>=1, so
    # ||B||<=1 and the two terms in d(J+) give ||dB||<=2||dg||.
    H=[ratio_bound(a,b) for a,b in fields[0][2:]]
    href=H[0]+2*H[1]+H[2]
    g=gx+gy
    return dict(edge=edge,positionGapMm='0',normalChordUpper=str(g),
                worldTensorFrobeniusUpperPerMm=str(xx+2*xy+yy+5*href*g))


if __name__=='__main__':
    if not __debug__:raise ValueError("Assertions required")
    raw=Path(sys.argv[1]).read_bytes();m=json.loads(raw,parse_float=lambda x:Q(float(x)),parse_int=int)
    reports=[compare(m,e) for e in [31,32]]
    print(json.dumps(dict(modelSha256=hashlib.sha256(raw).hexdigest(),seams=reports),indent=2))
