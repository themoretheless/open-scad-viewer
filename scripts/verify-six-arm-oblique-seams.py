"""Enclose the world-space shape-operator mismatch on the deployed six-arm roof."""
import argparse
import hashlib
import json
import runpy
from collections import defaultdict
from fractions import Fraction as Q
from math import comb
from pathlib import Path

affine = runpy.run_path(str(Path(__file__).with_name('verify-six-arm-affine-seams.py')))
combine = affine['combine']
read_panel = affine['helpers']['read_panel']
edge_jets = affine['helpers']['edge_jets']


def bound(poly):
    """Convex-hull bound on the absolute polynomial over the whole unit interval."""
    n = max(poly, default=0)
    return max(abs(sum(c * Q(comb(i, k), comb(n, k))
                       for k, c in poly.items() if k <= i)) for i in range(n + 1))


def physical_jets(net, endpoints, inverse):
    a, b, c, d = inverse
    z, u, v, uu, uv, vv = edge_jets(net, *endpoints)
    return (z, combine((a,u),(c,v)), combine((b,u),(d,v)),
            combine((a*a,uu),(2*a*c,uv),(c*c,vv)),
            combine((a*b,uu),(a*d+b*c,uv),(c*d,vv)),
            combine((b*b,uu),(2*b*d,uv),(d*d,vv)))


def inspect(body, reference, placement):
    assert len(body['faces']) == len(reference['faces']) == 32
    projection = [[Q(placement[k][j]) for k in range(3)] for j in range(2)]
    # Frobenius bound on the norm of the two-row projection.
    assert sum(x*x for row in projection for x in row) <= 4
    seams = defaultdict(list)
    for face, ref in zip(body['faces'][:-7], reference['faces'][:-7]):
        surface = face['surface']
        template = ref['surface']
        assert not face['holes'] and not ref['holes']
        coedges = body['loops'][face['outer']]['coedges']
        assert coedges == reference['loops'][ref['outer']]['coedges']
        bounds = []
        poles = surface['controlPoints']
        for axis, size in [('U',len(poles)),('V',len(poles[0]))]:
            degree = surface['degree'+axis]
            knots = surface['knots'+axis]
            assert size == degree+1 and knots == template['knots'+axis]
            assert knots == [knots[0]]*size + [knots[-1]]*size and knots[-1]>knots[0]
            bounds.append((Q(knots[0]),Q(knots[-1])))
        assert all(len(row)==len(poles[0]) for row in poles)
        assert surface['weights']==[[1]*len(row) for row in poles]
        # Use a common auxiliary plane to orient and parameterize paired trims.
        (u0,u1),(v0,v1) = bounds
        grid = template['controlPoints']
        origin = list(map(Q,grid[0][0][:2]))
        u = [(Q(grid[-1][0][k])-origin[k])/(u1-u0) for k in range(2)]
        v = [(Q(grid[0][-1][k])-origin[k])/(v1-v0) for k in range(2)]
        def xy(p):
            return tuple(origin[k]+u[k]*(p[0]-u0)+v[k]*(p[1]-v0) for k in range(2))
        det = u[0]*v[1]-u[1]*v[0]
        assert det>0
        inverse = (v[1]/det,-v[0]/det,-u[1]/det,u[0]/det)
        nets = [read_panel(dict(bounds=bounds, heightsMm=[[p[k] for p in row] for row in poles]))
                for k in range(3)]
        for co in coedges:
            pc = co['pcurve']
            assert pc['degree']==1 and pc['weights']==[1,1] and pc['knots']==[0,0,1,1]
            ends = sorted([tuple(map(Q,p)) for p in pc['controlPoints']],key=xy)
            assert len(ends)==2 and xy(ends[0])!=xy(ends[1])
            jets = [physical_jets(net,ends,inverse) for net in nets]
            seams[co['edge']].append(([xy(p) for p in ends], jets))
    rows = []
    for edge,sides in seams.items():
        if len(sides)==1:
            continue
        assert len(sides)==2 and sides[0][0]==sides[1][0]
        left,right = (side[1] for side in sides)
        def delta(indices):
            return sum(bound(combine((1,l[i]),(-1,r[i])))
                       for l,r in zip(left,right) for i in indices)
        position, first, second = delta([0]), delta([1,2]), delta([3,4,4,5])
        tangent = hessian = Q(0)
        for jets in (left,right):
            defect = sum(bound(combine((-1,{0:int(i==j)}),
                *((projection[i][k],jets[k][j+1]) for k in range(3))))
                for i in range(2) for j in range(2))
            assert defect <= Q(1,10)
            tangent = max(tangent,sum(bound(axis[i]) for axis in jets for i in [1,2]))
            hessian = max(hessian,sum(bound(axis[i]) for axis in jets for i in [3,4,4,5]))
        # ||P D - I|| <= 0.1 and ||P|| <= 2 imply sigma_min(D) >= 0.45.
        sigma = Q(9,20)
        normal = 4*tangent*first/sigma**2
        # Full-column-rank pseudoinverse difference <= 2 ||delta D|| / sigma^2.
        # Compare D+ transpose * second fundamental form * D+ in world space.
        shape = (second+hessian*normal)/sigma**2 + 4*hessian*first/sigma**3
        rows.append(dict(edge=edge,positionMm=float(position),normal=float(normal),
                         shapePerMm=float(shape),passed=max(position,normal,shape)<=Q(1,10**6)))
    assert len(rows)==45
    return dict(passed=all(row['passed'] for row in rows),seams=rows)


if __name__=='__main__':
    if not __debug__:
        raise SystemExit('Run with assertions enabled')
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ('body','reference','placement'):
        parser.add_argument(key,type=Path)
    paths = vars(parser.parse_args())
    data = {key:path.read_bytes() for key,path in paths.items()}
    report = inspect(*(json.loads(raw) for raw in data.values()))
    report['sha256'] = {key:hashlib.sha256(raw).hexdigest() for key,raw in data.items()}
    print(json.dumps(report,indent=2))
    raise SystemExit(int(not report['passed']))
