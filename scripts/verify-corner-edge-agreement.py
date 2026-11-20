"""Bound each normalized edge/pcurve discrepancy on the sewn polynomial fixture."""
import argparse
import gzip
import hashlib
import json
import math
import runpy
from pathlib import Path
from flint import fmpq as Q, fmpq_poly as P

bernstein_curve = runpy.run_path(str(Path(__file__).with_name('verify-eight-edge-spokes.py')))['bernstein_curve']


def controls(curve):
    poles = curve['controlPoints']
    degree = len(poles)-1
    knots = curve['knots']
    if (curve['periodic'] or curve['degree'] != degree or not knots[0] < knots[-1]
            or knots != [knots[0]]*len(poles)+[knots[-1]]*len(poles)
            or not all(w == 1 for w in curve['weights'])):
        raise ValueError('Expected a polynomial Bezier span')
    return poles


def basis(n, p):
    return [math.comb(n,i)*p**i*(1-p)**(n-i) for i in range(n+1)]


def deviation(surface, edge, coedge):
    world, uv = controls(edge), controls(coedge['pcurve'])
    if coedge['reversed']:
        world = world[::-1]
    u,v = [bernstein_curve([p[k] for p in uv]) for k in (0,1)]
    bu,bv = basis(surface['degreeU'],u),basis(surface['degreeV'],v)
    net = surface['controlPoints']
    differences = []
    for k in range(3):
        on_face = sum(a*sum(b*Q(*p[k].as_integer_ratio()) for b,p in zip(bv,row)) for a,row in zip(bu,net))
        differences.append(on_face-bernstein_curve([p[k] for p in world]))
    degree = max(0,*(d.degree() for d in differences))
    # Exact power-to-Bernstein conversion. The Euclidean norm is convex,
    # so the largest norm of a control vector bounds the entire interval.
    squared = Q(0)
    for i in range(degree+1):
        vector = [sum(d[j]*Q(math.comb(i,j),math.comb(degree,j)) for j in range(i+1)) for d in differences]
        squared = max(squared,sum(x*x for x in vector))
    upper = math.sqrt(float(squared))
    while Q(*upper.as_integer_ratio())**2 < squared:
        upper = math.nextafter(upper,math.inf)
    return upper


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model',type=Path)
    args = parser.parse_args()
    raw = args.model.read_bytes()
    if args.model.suffix == '.gz':
        raw = gzip.decompress(raw)
    model = json.loads(raw)
    rows = []
    for i,face in enumerate(model['faces']):
        s = face['surface']
        for axis,size in [('U',len(s['controlPoints'])),('V',len(s['controlPoints'][0]))]:
            if s['periodic'+axis] or s['degree'+axis] != size-1 or s['knots'+axis] != [0.]*size+[1.]*size:
                raise ValueError('Expected unit polynomial Bezier carrier')
        if any(w!=1 for row in s['weights'] for w in row):
            raise ValueError('Expected polynomial carrier weights')
        for wire in [face['outer'],*face['holes']]:
            for j,co in enumerate(model['loops'][wire]['coedges']):
                if set(co) != {'edge','reversed','pcurve'}:
                    raise ValueError('Unexpected trim interval or coedge representation')
                upper = deviation(s,model['edges'][co['edge']]['curve'],co)
                rows.append(dict(face=i,wire=wire,coedge=j,edge=co['edge'],upperMm=upper))
    passed = all(r['upperMm'] <= model['toleranceMm'] for r in rows)
    print(json.dumps(dict(nativeModelSha256=hashlib.sha256(raw).hexdigest(),
                          withinTolerance=passed,toleranceMm=model['toleranceMm'],
                          exactAgreements=sum(r['upperMm']==0 for r in rows),uses=rows), indent=2))
    return 0 if passed else 1


if __name__=='__main__':
    raise SystemExit(main())
