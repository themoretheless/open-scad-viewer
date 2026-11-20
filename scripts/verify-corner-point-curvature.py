"""Bracket the maximum absolute principal curvature inside a rectangular Bezier face."""
import argparse
import hashlib
import json
from fractions import Fraction as Q
from math import comb
from pathlib import Path


def rectangle(surface, face, loop, uv):
    bounds = []
    for axis, count in [('U', len(surface['controlPoints'])), ('V', len(surface['controlPoints'][0]))]:
        n = surface['degree'+axis]
        knots = surface['knots'+axis]
        if (n < 2 or count != n+1 or knots[0] >= knots[-1]
                or knots != [knots[0]]*(n+1) + [knots[-1]]*(n+1) or surface['periodic'+axis]):
            raise ValueError('Expected one clamped Bernstein span per axis')
        bounds.append((knots[0], knots[-1]))
    (a,b),(c,d) = bounds
    corners = [(a,c),(b,c),(b,d),(a,d)]
    required = {frozenset((p,q)) for p,q in zip(corners, corners[1:]+corners[:1])}
    edges = []
    for use in loop['coedges']:
        curve = use['pcurve']
        if (curve['degree'] != 1 or len(curve['controlPoints']) != 2 or curve['periodic']
                or len(curve['weights']) != 2 or min(curve['weights']) <= 0
                or len(curve['knots']) != 4 or curve['knots'][0] >= curve['knots'][-1]
                or curve['knots'] != [curve['knots'][0]]*2+[curve['knots'][-1]]*2):
            raise ValueError('Expected straight trim segments')
        edges.append(tuple(map(tuple,curve['controlPoints'])))
    if (face['holes'] or len(edges) != 4 or {frozenset(e) for e in edges} != required
            or any(edge[1] != following[0] for edge, following in zip(edges, edges[1:]+edges[:1]))
            or not (a < uv[0] < b and c < uv[1] < d)):
        raise ValueError('Point must be strictly inside the rectangular outer loop')
    return [(p-lo)/(hi-lo) for p,(lo,hi) in zip(uv,bounds)]


def basis(n, t, order):
    degree = n-order
    def coefficient(i):
        return comb(degree,i)*t**i*(1-t)**(degree-i) if 0 <= i <= degree else 0
    return [comb(n,order)*(2 if order == 2 else 1)*sum(
        (-1)**(order-j)*comb(order,j)*coefficient(i-j) for j in range(order+1))
            for i in range(n+1)]


def point_forms(surface, uv):
    axes = [[basis(surface['degree'+axis], t, order) for order in range(3)]
            for axis,t in zip(('U','V'),uv)]
    def jet(a,b):
        out = [Q(0)]*4
        for i,row in enumerate(surface['controlPoints']):
            for j,p in enumerate(row):
                weight = surface['weights'][i][j]
                if weight <= 0 or len(p) != 3:
                    raise ValueError('Expected positive-weight 3D controls')
                scale = axes[0][a][i]*axes[1][b][j]*weight
                for k,value in enumerate([*p,1]):
                    out[k] += scale*value
        return out
    h,u,v,uu,uv,vv = [jet(a,b) for a,b in [(0,0),(1,0),(0,1),(2,0),(1,1),(0,2)]]
    p = [x/h[3] for x in h[:3]]
    a,b = [[(j[i]-j[3]*p[i])/h[3] for i in range(3)] for j in (u,v)]
    cross = [a[(i+1)%3]*b[(i+2)%3]-a[(i+2)%3]*b[(i+1)%3] for i in range(3)]
    def dot(x,y):
        return sum(i*j for i,j in zip(x,y))
    det = dot(cross,cross)
    if not det:
        raise ValueError('Singular point')
    def second(j,x,y):
        return sum(cross[i]*(j[i]-j[3]*p[i]-x[0]*x[1][i]-y[0]*y[1][i])/h[3] for i in range(3))
    l = second(uu,(u[3],a),(u[3],a))
    m = second(uv,(u[3],b),(v[3],a))
    n = second(vv,(v[3],b),(v[3],b))
    return a,b,cross,det,(dot(a,a),dot(a,b),dot(b,b)),(l,m,n)


def point_fields(surface, uv):
    _,_,cross,det,(squared_u,mixed,squared_v),(l,m,n) = point_forms(surface,uv)
    mean_squared = (l*squared_v-2*m*mixed+n*squared_u)**2/(4*det**3)
    gaussian = (l*n-m*m)/det**2
    return (mean_squared,mean_squared-gaussian), {
        'squaredTangentU': squared_u,
        'squaredTangentV': squared_v,
        'squaredSine': det/(squared_u*squared_v),
        'squaredAreaScale': det,
        'signedProjectedAreaXY': cross[2],
    }


def invariants(surface, uv):
    return point_fields(surface, uv)[0]


def enclosure(a,b):
    # Compare sqrt(a)+sqrt(b) to an exact rational threshold by squaring.
    def above(milli):
        gap = Q(milli,1000)**2-a-b
        return gap < 0 or 4*a*b > gap**2
    low,high = 0,1
    while above(high):
        high *= 2
    while high-low > 1:
        mid = (low+high)//2
        if above(mid):
            low = mid
        else:
            high = mid
    return [low,high]


def sewn_seam_witnesses(model):
    """Check both incident faces at fixed stations of the sewn-corner fixture."""
    reports = []
    for edge, expected_faces in [(15, {8, 9}), (16, {9, 10})]:
        found = set()
        for index, face in enumerate(model['faces']):
            for use in model['loops'][face['outer']]['coedges']:
                if use['edge'] != edge:
                    continue
                if index in found or index not in expected_faces:
                    raise ValueError(f'Unexpected incidence on edge {edge}')
                found.add(index)
                s = face['surface']
                (u0, v0), (u1, v1) = use['pcurve']['controlPoints']
                lo, hi = s['knotsU'][0], s['knotsU'][-1]
                if u0 != u1 or u0 not in (lo, hi) or {v0, v1} != {s['knotsV'][0], s['knotsV'][-1]}:
                    raise ValueError(f'Expected full constant-u boundary on edge {edge}')
                sign = 1 if u0 == lo else -1
                for power in (3, 6, 8, 10, 12, 14):
                    inset = Q(1, 10**power)
                    for station in (Q(1, 8), Q(1, 2), Q(7, 8)):
                        v = s['knotsV'][0] + station * (s['knotsV'][-1] - s['knotsV'][0])
                        uv = [u0 + sign * inset * (hi-lo), v]
                        local = rectangle(s, face, model['loops'][face['outer']], uv)
                        a, b = invariants(s, local)
                        gap = 100-a-b
                        reports.append(dict(edge=edge, face=index, normalizedInset=str(inset),
                                            normalizedV=str(station), exceeds10PerMm=gap < 0 or 4*a*b > gap*gap,
                                            absolutePrincipalCurvatureMilliPerMm=enclosure(a,b)))
        if found != expected_faces:
            raise ValueError(f'Missing incident face on edge {edge}')
    return reports


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model',type=Path)
    parser.add_argument('--sewn-seam-witnesses', action='store_true', help='Check the fixed corner fixture stations and exit 1 on a curvature violation')
    parser.add_argument('face',type=int,nargs='?')
    parser.add_argument('uv',type=float,nargs='*')
    args = parser.parse_args()
    raw = args.model.read_bytes()
    # Match the binary64 numbers loaded by the Rust model.
    data = json.loads(raw,parse_float=lambda x:Q(float(x)),parse_int=int)
    model = data.get('model',data)
    if args.sewn_seam_witnesses:
        if args.face is not None or args.uv:
            parser.error('Specify either a single point or the seam witnesses')
        rows = sewn_seam_witnesses(model)
        print(json.dumps(dict(modelSha256=hashlib.sha256(raw).hexdigest(), witnesses=rows), indent=2))
        raise SystemExit(int(any(row['exceeds10PerMm'] for row in rows)))
    if args.face is None or len(args.uv) != 2:
        parser.error('Single point mode requires a face and two UV coordinates')
    face = model['faces'][args.face]
    s = face['surface']
    local = rectangle(s,face,model['loops'][face['outer']],list(map(Q,args.uv)))
    curvature, metric = point_fields(s,local)
    print(json.dumps(dict(normalizedChartMetric={k:float(v) for k,v in metric.items()},face=args.face,uv=args.uv,modelSha256=hashlib.sha256(raw).hexdigest(),
                          absolutePrincipalCurvatureMilliPerMm=enclosure(*curvature))))
