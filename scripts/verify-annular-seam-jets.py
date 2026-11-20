"""Independent full-edge audit of the two single-span annular section joins.

Uses python-flint rational polynomials on the literal binary64 control nets.
Each accepted interval uses a common ambient normal chart on both sides.
"""
import argparse
import json
from math import comb
from pathlib import Path

from flint import fmpq, fmpq_poly as Poly

t = Poly([0, 1])


def exact(x):
    return fmpq(*x.as_integer_ratio())


def dot(a, b):
    return sum(x * y for x, y in zip(a, b))


def cross(a, b):
    return [a[(i+1)%3]*b[(i+2)%3] - a[(i+2)%3]*b[(i+1)%3] for i in range(3)]


def seam_fields(surface, end):
    p, q = surface['degreeU'], surface['degreeV']
    for knots, degree in [('knotsU', p), ('knotsV', q)]:
        assert surface[knots] == [0]*(degree+1) + [1]*(degree+1)
    assert not surface['periodicU'] and not surface['periodicV']
    basis = [comb(q,j)*t**j*(1-t)**(q-j) for j in range(q+1)]
    rows = []
    for i in ([p,p-1,p-2] if end else [0,1,2]):
        w = list(map(exact, surface['weights'][i]))
        assert min(w) > 0
        pts = surface['controlPoints'][i]
        rows.append([sum(basis[j]*w[j]*(exact(pts[j][k]) if k<3 else 1)
                         for j in range(q+1)) for k in range(4)])
    h, near, far = rows
    hu = [(x-y)*p*(-1 if end else 1) for x,y in zip(near,h)]
    huu = [(x-2*y+z)*p*(p-1) for x,y,z in zip(far,near,h)]
    return homogeneous_fields(h, hu, huu)


def homogeneous_fields(h, hu, huu):
    hv = [x.derivative() for x in h]
    huv = [x.derivative() for x in hu]
    hvv = [x.derivative() for x in hv]
    w = h[3]
    # Rational partials have common denominators W^2 and W^3 respectively.
    def first(a):
        return [a[i]*w-h[i]*a[3] for i in range(3)]
    u,v = first(hu),first(hv)
    def second(ab,a,b,da,db):
        return [(ab[i]*w-h[i]*ab[3])*w-da[i]*b[3]-db[i]*a[3] for i in range(3)]
    second_fields = [second(huu,hu,hu,u,u), second(huv,hu,hv,u,v), second(hvv,hv,hv,v,v)]
    n = cross(u,v)
    nu,nv = cross(v,n),cross(n,u)
    b11,b12,b22 = [dot(n,k)*w for k in second_fields]
    tensor = [b11*nu[i]*nu[j]+b12*(nu[i]*nv[j]+nv[i]*nu[j])+b22*nv[i]*nv[j]
              for i in range(3) for j in range(3)]
    return h,n,tensor,dot(n,n)**2


def extent(poly, middle, half):
    coeff = poly(Poly([middle,half])).coeffs()
    if not coeff:
        return 0,0
    radius = sum(map(abs,coeff[1:]))
    return coeff[0]-radius,coeff[0]+radius


def ratio_bound(num, den, mid, half):
    a,b = extent(den,mid,half)
    if a <= 0 <= b:
        return None
    x,y = extent(num,mid,half)
    return max(abs(x),abs(y))/min(abs(a),abs(b))


def audit(body, first, second):
    left,right = [body['faces'][i] for i in (first,second)]
    wires = [body['loops'][face['outer']]['coedges'] for face in (left,right)]
    [(ca,cb)] = [(a,b) for a in wires[0] for b in wires[1] if a['edge']==b['edge']]
    for c,u in [(ca,1),(cb,0)]:
        curve=c['pcurve']
        assert curve['degree']==1 and curve['knots']==[0,0,1,1] and curve['weights']==[1,1]
        ends=list(reversed(curve['controlPoints'])) if c['reversed'] else curve['controlPoints']
        assert ends==[[u,0],[u,1]] and not c.get('trim')
    h,n,T,D = seam_fields(left['surface'], True)
    g,m,S,E = seam_fields(right['surface'], False)
    assert all(h[i]*g[3]==g[i]*h[3] for i in range(3))
    # Exact trace agreement with the original 3D edge (the same V clock).
    edge = body['edges'][ca['edge']]['curve']
    q=edge['degree']
    assert edge['knots']==[0]*(q+1)+[1]*(q+1) and min(edge['weights'])>0
    basis=[comb(q,j)*t**j*(1-t)**(q-j)*exact(edge['weights'][j]) for j in range(q+1)]
    for i in range(3):
        assert h[i]*sum(basis)==h[3]*sum(b*exact(p[i]) for b,p in zip(basis,edge['controlPoints']))
    return dict(edge=ca['edge'], **compare_fields((h,n,T,D),(g,m,S,E)))


def compare_fields(left,right):
    h,n,T,D=left
    g,m,S,E=right
    orientation=None
    worst=[0,0]
    for station in range(32):
        mid,half=fmpq(2*station+1,64),fmpq(1,64)
        axis=max(range(3),key=lambda k:abs(n[k](mid)))
        # Normal chart g=n/n_axis has length >=1. Tensor B=T/(D*n_axis)
        # equals the oriented ambient second form scaled by |g|.
        a,b=n[axis],m[axis]
        sign = a(mid)*b(mid)>0
        if orientation is None:
            orientation = sign
        assert orientation == sign
        dg=[ratio_bound(x*b-y*a,a*b,mid,half) for x,y in zip(n,m)]
        dB=[ratio_bound(x*E*b-y*D*a,D*a*E*b,mid,half) for x,y in zip(T,S)]
        B=[ratio_bound(y,E*b,mid,half) for y in S]
        assert None not in dg+dB+B
        # Normalization is 1-Lipschitz along the shared chart (axis=1).
        normal=sum(dg)
        curvature=sum(dB)+sum(B)*normal
        assert normal<=fmpq(1,10**7) and curvature<=fmpq(1,10**6), (station,float(normal),float(curvature))
        worst=[max(worst[0],normal),max(worst[1],curvature)]
    return dict(intervals=32,normalUpper=float(worst[0]),curvatureDifferenceUpper=float(worst[1]))


def longitudinal(panel, source, end, widths):
    # Switch axes so seam_fields differentiates across the actual rail.
    swapped = {}
    for name in ('degree','knots','periodic'):
        swapped[name+'U'],swapped[name+'V']=panel[name+'V'],panel[name+'U']
    for name in ('controlPoints','weights'):
        swapped[name]=list(zip(*panel[name]))
    patch=seam_fields(swapped,end)
    assert (source['degreeU'],source['degreeV'])==(2,1)
    assert source['knotsU']==[0,0,0,1,1,1] and source['knotsV']==[0,0,1,1]
    assert not source['periodicU'] and not source['periodicV']
    assert all(min(row)>0 for row in source['weights'])
    # Lift the full UV contact curve on the actual saved source. The
    # transverse coordinate is offset by s, so at s=0 the two-dimensional
    # chart still carries the source's first and second fundamental forms.
    radius=sum(comb(5,j)*t**j*(1-t)**(5-j)*widths[j//3] for j in range(6))
    v=radius/6 if end else 1-radius/15
    assert all(0<w<6 for w in widths)
    def row(j,k):
        return sum(comb(2,i)*t**i*(1-t)**(2-i)*exact(source['weights'][i][j])
                   *(exact(source['controlPoints'][i][j][k]) if k<3 else 1) for i in range(3))
    base=[row(0,k) for k in range(4)]
    du=[row(1,k)-base[k] for k in range(4)]
    src=homogeneous_fields([x+v*y for x,y in zip(base,du)],du,[Poly([])]*4)
    report=compare_fields(patch,src)
    h,g=patch[0],src[0]
    err=max(sum(ratio_bound(h[i]*g[3]-g[i]*h[3],h[3]*g[3],fmpq(2*j+1,64),fmpq(1,64))
                for i in range(3)) for j in range(32))
    assert err<=fmpq(1,10**7),float(err)
    return dict(source='cylinder' if end else 'plane',positionUpperMm=float(err),**report)


def projective_basis(degree,knots,x,den):
    assert knots == [0]*(degree+1)+[1]*(degree+1)
    return [comb(degree,i)*x**i*(den-x)**(degree-i) for i in range(degree+1)]


def homogeneous_curve(curve,parameter):
    assert not curve['periodic'] and min(curve['weights'])>0
    basis=projective_basis(curve['degree'],curve['knots'],parameter,Poly([1]))
    weights=[b*exact(w) for b,w in zip(basis,curve['weights'],strict=True)]
    pts=curve['controlPoints']
    return [sum(w*exact(p[k]) for w,p in zip(weights,pts,strict=True))
            for k in range(len(pts[0]))]+[sum(weights)]


def verify_saved_region(body, with_base=False):
    uses={}
    worst=0
    for fi,face in enumerate(body['faces']):
        surf=face['surface']
        assert not face['holes'] and not surf['periodicU'] and not surf['periodicV']
        loop=body['loops'][face['outer']]['coedges']
        assert len(loop)==4
        for c in loop:
            edge=c['edge']
            uses.setdefault(edge,[]).append((fi,c['reversed']))
            assert not c.get('trim')
            uv=homogeneous_curve(c['pcurve'],t)
            basis=[projective_basis(surf['degree'+axis],surf['knots'+axis],uv[k],uv[2])
                   for k,axis in enumerate('UV')]
            pts=surf['controlPoints']
            net=[(u*v*exact(surf['weights'][i][j]),pts[i][j])
                 for i,u in enumerate(basis[0]) for j,v in enumerate(basis[1])]
            h=[sum(w*exact(p[k]) for w,p in net) for k in range(3)]+[sum(w for w,p in net)]
            g=homogeneous_curve(body['edges'][edge]['curve'],1-t if c['reversed'] else t)
            err=max(sum(ratio_bound(h[i]*g[3]-g[i]*h[3],h[3]*g[3],fmpq(2*j+1,64),fmpq(1,64))
                        for i in range(3)) for j in range(32))
            assert err <= exact(body['toleranceMm']), (fi,edge,float(err))
            worst=max(worst,err)
    shared=[u for u in uses.values() if len(u)==2]
    stride=5 if with_base else 3
    n=len(body['faces'])//stride
    assert n>=1 and len(body['faces'])==stride*n and len(uses)==len(body['edges'])
    assert all(len(u)<=2 for u in uses.values())
    cross_pairs=[(0,1),(0,2)]+([(2,3),(3,4),(1,4)] if with_base else [])
    adjacent=[[stride*i+a,stride*i+b] for i in range(n) for a,b in cross_pairs]
    adjacent += [[i,i+stride] for i in range(stride*(n-1))]
    assert sorted(sorted(i for i,_ in u) for u in shared)==sorted(adjacent)
    assert all(u[0][1]!=u[1][1] for u in shared)
    perimeter=[edge for edge,sides in uses.items() if len(sides)==1]
    neighbors={}
    for edge in perimeter:
        a,b=body['edges'][edge]['vertices']
        assert a!=b
        neighbors.setdefault(a,[]).append(b)
        neighbors.setdefault(b,[]).append(a)
    assert all(len(v)==2 for v in neighbors.values())
    pending=set(neighbors)
    cycles=[]
    while pending:
        component={pending.pop()}
        queue=list(component)
        while queue:
            for v in neighbors[queue.pop()]:
                if v in pending:
                    pending.remove(v)
                    component.add(v)
                    queue.append(v)
        cycles.append(len(component))
    assert sorted(cycles)==([5,5] if with_base else [2*n+6])
    return dict(faces=stride*n,sharedRails=len(cross_pairs)*n,sharedTransverseEdges=stride*(n-1),
                openEdges=len(perimeter),perimeterCycles=cycles,verifiedEdgeUses=4*stride*n,positionUpperMm=float(worst))



if __name__=='__main__':
    parser=argparse.ArgumentParser()
    parser.add_argument('model',type=Path)
    parser.add_argument('--widths', nargs=2, type=fmpq)
    parser.add_argument('--region',action='store_true')
    parser.add_argument('--sector-shell',action='store_true')
    args=parser.parse_args()
    model=json.loads(args.model.read_text())
    result=verify_saved_region(model,args.sector_shell) if args.region or args.sector_shell else ([longitudinal(model[0],model[i+1],bool(i),args.widths) for i in range(2)]
            if args.widths else [audit(model,i,i+5) for i in [0,5]])
    print(json.dumps(result,indent=2))
