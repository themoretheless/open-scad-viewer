"""Isolate zeros of the projected area derivative along one normalized V section."""
import argparse
import hashlib
import json
import runpy
from fractions import Fraction as Q
from pathlib import Path

here = Path(__file__).parent
fan = runpy.run_path(str(here / 'verify-corner-pole-fan.py'))
point = runpy.run_path(str(here / 'verify-corner-point-curvature.py'))


def derivative(row):
    return [(len(row)-1)*(b-a) for a, b in zip(row, row[1:])]


def determinant(surface, v):
    columns = []
    for axis in [0, 1, None]:
        values, slopes = [], []
        for poles, weights in zip(surface['controlPoints'], surface['weights'], strict=True):
            if min(weights) <= 0:
                raise ValueError('Expected positive rational weights')
            row = [w*(1 if axis is None else p[axis]) for p, w in zip(poles, weights, strict=True)]
            values.append(fan['bernstein'](row, v))
            slopes.append(fan['bernstein'](derivative(row), v))
        columns.append((values, derivative(values), slopes))
    # det(H, H_u, H_v) = W^3 times the signed XY area derivative.
    product = fan['product']
    terms = []
    for i in range(3):
        a, b, c = columns[i], columns[(i+1)%3], columns[(i+2)%3]
        minor = [x-y for x,y in zip(product(b[1], c[2]), product(b[2], c[1]))]
        terms.append(product(a[0], minor))
    return list(map(sum, zip(*terms)))


def isolate(row, lo, hi, roots, unresolved, depth=0):
    signs = [x > 0 for x in row if x]
    if not signs:
        unresolved.append([str(lo),str(hi)])
        return
    changes = sum(a != b for a,b in zip(signs, signs[1:]))
    if changes == 0:
        return
    if depth == 40:
        (roots if changes == 1 else unresolved).append([str(lo),str(hi)])
        return
    mid = (lo+hi)/2
    left, right = [row[0]], [row[-1]]
    while len(row) > 1:
        row = [(x+y)/2 for x,y in zip(row, row[1:])]
        left.append(row[0])
        right.append(row[-1])
    if row[0] == 0:
        roots.append([str(mid),str(mid)])
    isolate(left, lo, mid, roots, unresolved, depth+1)
    isolate(right[::-1], mid, hi, roots, unresolved, depth+1)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model', type=Path)
    parser.add_argument('face', type=int)
    parser.add_argument('v', nargs='+', type=float)
    args = parser.parse_args()
    raw = args.model.read_bytes()
    model = json.loads(raw, parse_float=lambda x: Q(float(x)))
    face = model['faces'][args.face]
    surface = face['surface']
    sections = []
    for v in map(Q,args.v):
        u0,u1 = surface['knotsU'][0],surface['knotsU'][-1]
        v0,v1 = surface['knotsV'][0],surface['knotsV'][-1]
        point['rectangle'](surface,face,model['loops'][face['outer']],[(u0+u1)/2,v0+v*(v1-v0)])
        roots, unresolved = [], []
        isolate(determinant(surface,v),Q(0),Q(1),roots,unresolved)
        sections.append(dict(normalizedV=str(v), interiorRootBrackets=roots, unresolved=unresolved))
    print(json.dumps(dict(modelSha256=hashlib.sha256(raw).hexdigest(),face=args.face,sections=sections),indent=2))
