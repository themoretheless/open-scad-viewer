"""Exact height-slice injectivity of piecewise rational Bezier fillet faces."""
import gzip
import hashlib
import json
import sys
from fractions import Fraction
from math import comb, factorial
from pathlib import Path


def power(net):
    """Bernstein tensor to monomials using finite differences."""
    def convert(line):
        out=[]
        degree=len(line)-1
        for k in range(degree+1):
            out.append(comb(degree,k)*line[0])
            line=[b-a for a,b in zip(line,line[1:])]
        return out
    rows=[convert(row) for row in net]
    cols=[convert(col) for col in zip(*rows)]
    return {(i,j):v for j,col in enumerate(cols) for i,v in enumerate(col) if v}


def derivative(poly,axis):
    return {(i-(axis==0),j-(axis==1)):v*(i,j)[axis]
            for (i,j),v in poly.items() if (i,j)[axis]}


def determinant(a,b,c,d):
    out={}
    for sign,left,right in [(1,a,b),(-1,c,d)]:
        for (i,j),x in left.items():
            for (k,l),y in right.items():
                key=i+k,j+l
                out[key]=out.get(key,0)+sign*x*y
    return {k:v for k,v in out.items() if v}


def positive(poly):
    if not poly: return False
    m=max(i for i,j in poly); n=max(j for i,j in poly)
    # Multiply every Bernstein coefficient by m! n!, preserving its sign.
    factors=lambda d:[[comb(k,i)*(factorial(d)//comb(d,i)) for i in range(k+1)] for k in range(d+1)]
    um,vm=factors(m),factors(n)
    along=[[sum(f*poly.get((i,j),0) for i,f in enumerate(row)) for j in range(n+1)] for row in um]
    return all(sum(f*col[j] for j,f in enumerate(row))>=0 for col in along for row in vm)


def piece(rows,weights,direction):
    # Homogeneous projected coordinates with common, exact integer scale.
    values=[[[Fraction(w)*sum(d*Fraction(x) for d,x in zip(direction,p)),Fraction(w)*Fraction(p[2]),Fraction(w)]
             for p,w in zip(row,wr)] for row,wr in zip(rows,weights)]
    scale=max(x.denominator for row in values for pt in row for x in pt)
    x,z,w=[power([[int(pt[k]*scale) for pt in row] for row in values]) for k in range(3)]
    def numerator(p,axis):
        return determinant(derivative(p,axis),w,p,derivative(w,axis))
    xu,xv=numerator(x,0),numerator(x,1)
    zu,zv=numerator(z,0),numerator(z,1)
    return positive(zv) and positive(determinant(xu,zv,xv,zu))


def certify(s):
    k=s['knotsU']; breaks=sorted(set(k)); p=s['controlPoints']; w=s['weights']
    assert s['degreeU']==5 and s['degreeV']==2 and s['knotsV']==[0]*3+[1]*3
    assert k==[breaks[0]]*6+[v for v in breaks[1:-1] for _ in range(5)]+[breaks[-1]]*6
    assert len(p)==5*(len(breaks)-1)+1 and all(min(row)>0 for row in w)
    assert all([pt[2] for pt in row]==[11,12,12] for row in p)
    # Projection fixed for the whole face. At the two height extremes the
    # along-rail coordinate must also be strictly monotone, checked by poles.
    direction=[int(b>a)-int(b<a) for a,b in zip(p[0][0][:2],p[-1][0][:2])]
    for side in [0,-1]:
        vals=[sum(d*Fraction(x) for d,x in zip(direction,row[side])) for row in p]
        assert all(a<b for a,b in zip(vals,vals[1:]))
    for i in range(0,len(p)-1,5):
        assert piece(p[i:i+6],w[i:i+6],direction)
    return dict(projection=direction,spans=len(breaks)-1)


if __name__=='__main__':
    root=Path(sys.argv[1]);raw=gzip.decompress((root/'elliptical-rim-sewn-body.json.gz').read_bytes())
    previous=json.loads((root/'extruded-face-injectivity.json').read_text())
    assert previous['modelSha256']==hashlib.sha256(raw).hexdigest()
    faces=json.loads(raw)['faces']
    results={i:certify(faces[i]['surface']) for i in previous['remaining']}
    report=dict(modelSha256=previous['modelSha256'],heightRangeMm=[11,12],faces=results)
    (root/'strip-face-injectivity.json').write_text(json.dumps(report,indent=2)+'\n')
    print(len(results),sum(v['spans'] for v in results.values()))
