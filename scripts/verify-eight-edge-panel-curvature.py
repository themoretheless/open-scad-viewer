"""Exact curvature gate for the polynomial eight-edge fan (python-flint)."""
import argparse
import gzip
import json
from fractions import Fraction
from math import comb, lcm
from pathlib import Path
from flint import fmpz_mpoly_ctx

CTX = fmpz_mpoly_ctx.get(("x","y"))
X,Y = CTX.gens()


class Field:
    """Numerator after u=x/(1+x), v=y/(1+y), with denominator bidegree."""
    def __init__(self,p,a,b):
        self.p,self.a,self.b=p,a,b

    def __mul__(self,other):
        if isinstance(other,int):
            return Field(self.p*other,self.a,self.b)
        return Field(self.p*other.p,self.a+other.a,self.b+other.b)

    __rmul__=__mul__

    def __add__(self,other):
        a,b=max(self.a,other.a),max(self.b,other.b)
        def lift(f):
            return f.p*(1+X)**(a-f.a)*(1+Y)**(b-f.b)
        return Field(lift(self)+lift(other),a,b)

    def __sub__(self,other):
        return self+other*(-1)


def dot(a,b):
    terms=[x*y for x,y in zip(a,b)]
    return terms[0]+terms[1]+terms[2]


def cross(a,b):
    return [a[(i+1)%3]*b[(i+2)%3]-a[(i+2)%3]*b[(i+1)%3] for i in range(3)]


def derivative(net,axis):
    if axis:
        if len(net[0]) == 1:
            return [[0] for row in net]
        return [[(len(r)-1)*(b-a) for a,b in zip(r,r[1:])] for r in net]
    if len(net) == 1:
        return [[0] * len(net[0])]
    return [[(len(net)-1)*(y-x) for x,y in zip(a,b)] for a,b in zip(net,net[1:])]


def encode(net):
    m,n=len(net)-1,len(net[0])-1
    return Field(CTX.from_dict({(i,j):int(x)*comb(m,i)*comb(n,j)
                  for i,r in enumerate(net) for j,x in enumerate(r)}),m,n)


def fields(panel):
    # Coordinates may be binary64 values or exact rational controls. Scale to an
    # integer surface whose principal curvatures are 1/S times the originals.
    scale=lcm(*(x.as_integer_ratio()[1] for row in panel for p in row for x in p))
    jets=[[] for _ in range(5)]
    for k in range(3):
        net=[[int(Fraction(p[k])*scale) for p in row] for row in panel]
        u,v=derivative(net,0),derivative(net,1)
        for dest,src in zip(jets,[u,v,derivative(u,0),derivative(u,1),derivative(v,1)]):
            dest.append(encode(src))
    u,v,uu,uv,vv=jets
    normal=cross(u,v)
    d=dot(normal,normal)
    l,m,n=[dot(normal,j) for j in (uu,uv,vv)]
    a=l*dot(v,v)-2*m*dot(u,v)+n*dot(u,u)
    b=(l*n-m*m)*(scale**2)
    c=100*(d*d)
    # K=B/D², 2H=S*A/D^(3/2). Both signed principal curvatures lie
    # inside (-10,10) if K<100 and 100+K>10*abs(2H).
    return [d,c-b,c+b,(c+b)*(c+b)-100*scale**2*(a*a)*d]


def halves(p,axis):
    # Coefficients are binomial-weighted Bernstein controls. Apply the
    # two exact half-interval Mobius substitutions, dropping a positive
    # constant denominator. The row degree must be shared across rows.
    degree=int(p.degrees()[axis])
    rows={}
    for ij,c in p.to_dict().items():
        rows.setdefault(ij[1-axis],{})[ij[axis]]=c
    from flint import fmpz_poly
    result=[{},{}]
    for j,row in rows.items():
        a=[row.get(i,0) for i in range(degree+1)]
        # Left: x -> x/(2+x). Right: x -> 1+2*x.
        # Reversal changes x/(2+x) into a shift/scale of the reciprocal.
        for side,seq in enumerate([a[::-1],a]):
            q=fmpz_poly(seq)(fmpz_poly([1,2]))
            for i,c in enumerate(q.coeffs()):
                idx=degree-i if side==0 else i
                result[side][(idx,j) if axis==0 else (j,idx)]=c
    return [CTX.from_dict(d) for d in result]


def certify(p,depth=0):
    if not p: raise ValueError("zero polynomial")
    # Positive corner coefficients also establish positivity at the closed
    # boundaries. The collapsed pole v=1 is treated by its separate proof.
    terms=p.to_dict()
    a,b=map(int,p.degrees())
    if terms.get((0,0),0) <= 0:
        raise ValueError("nonpositive lower-corner witness")
    if min(terms.values())>=0 and all(terms.get(i,0)>0 for i in [(0,0),(a,0),(0,b),(a,b)]):
        return 1
    if depth>=24: raise ValueError(f"unresolved sign at depth {depth}")
    return sum(certify(q,depth+1) for q in halves(p,depth%2))


def certify_panel(panel, *, collapsed_v=True):
    counts=[]
    for field in fields(panel):
        # Degree loss at angular infinity would hide a zero at u=1.
        # At radial infinity it is expected: the entire v=1 edge collapses.
        if int(field.p.degrees()[0]) != field.a:
            raise ValueError("unproven angular endpoint")
        if not collapsed_v and int(field.p.degrees()[1]) != field.b:
            raise ValueError("unproven radial endpoint")
        counts.append(certify(field.p))
    return counts


def check_reference():
    # At u=0, graph z=c*u² has principal curvatures 2*c and 0.
    for height,expected in [(4,True),(6,False),(-6,False)]:
        panel=[[[i/2,j/2,float(height if i==2 else 0)] for j in range(3)]
               for i in range(3)]
        try:
            certify_panel(panel)
            passed=True
        except ValueError:
            passed=False
        if passed!=expected:
            raise RuntimeError("parabolic cylinder reference mismatch")


def certify_native_faces(path):
    import runpy
    check_stop = runpy.run_path(str(Path(__file__).with_name('verify-corner-stop-curvature.py')))['inspect']
    model = json.loads(path.read_text())
    if len(model['faces']) != 48 or len(model['bodies']) != 1:
        raise ValueError('Expected the sewn eight-edge model')
    for i, face in enumerate(model['faces']):
        surface = face['surface']
        net = surface['controlPoints']
        for axis, size in [('U', len(net)), ('V', len(net[0]))]:
            if (surface['degree'+axis] != size-1 or surface['periodic'+axis]
                    or surface['knots'+axis] != [0]*size+[1]*size):
                raise ValueError(f'Face {i} has an unsupported parameter domain')
        if any(w != 1 for row in surface['weights'] for w in row):
            raise ValueError(f'Face {i} has non-polynomial weights')
        if 16 <= i < 32 and i % 2 == 1:
            result = check_stop(surface)
            if not result.get('regularOpenFace') or not result.get('exactPlanarity'):
                raise ValueError(f'Stop face {i} lacks a regular planar interior')
        else:
            if i >= 32 and not all(row[-1] == net[0][-1] for row in net):
                raise ValueError(f'Center face {i} lacks its declared pole')
            result = certify_panel(net, collapsed_v=i >= 32)
        print(i, result, flush=True)


if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('panels',type=int,nargs='*')
    parser.add_argument('--native-model', type=Path,
                        help='Read the 16 central faces from the sewn eight-edge Rust fixture')
    parser.add_argument('--all-faces', action='store_true', help='Include retained faces, strips and stops')
    args=parser.parse_args()
    if args.all_faces:
        if not args.native_model or args.panels:
            parser.error('--all-faces requires a native model and no panel indices')
        check_reference()
        certify_native_faces(args.native_model)
        raise SystemExit(0)
    import runpy
    loader = runpy.run_path(str(Path(__file__).with_name('verify-eight-edge-spokes.py')))['load_panels']
    panels = loader(args.native_model)
    check_reference()
    for i in args.panels or range(16):
        print(i,certify_panel(panels[i]),flush=True)
