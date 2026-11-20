"""Enclose the complete flange fillet using the implicit torus polynomial."""
import gzip
import json
import sys
from fractions import Fraction
from math import comb
from pathlib import Path


def product(a, b):
    m, n = len(a) - 1, len(a[0]) - 1
    p, q = len(b) - 1, len(b[0]) - 1
    result = [[0 for _ in range(n + q + 1)] for _ in range(m + p + 1)]
    for i, row in enumerate(a):
        for j, left in enumerate(row):
            for k, other in enumerate(b):
                for h, right in enumerate(other):
                    u = Fraction(comb(m, i) * comb(p, k), comb(m + p, i + k))
                    v = Fraction(comb(n, j) * comb(q, h), comb(n + q, j + h))
                    result[i+k][j+h] += left * right * u * v
    return result


def add(a, b, scale=1):
    return [[x + scale*y for x, y in zip(row, other, strict=True)]
            for row, other in zip(a, b, strict=True)]


def radius_bound(surface):
    for direction in ('U', 'V'):
        assert surface['degree'+direction] == 2
        assert surface['knots'+direction] == [0, 0, 0, 1, 1, 1]
    w = [[Fraction(value) for value in row] for row in surface['weights']]
    low = min(map(min, w))
    assert low > 0
    coordinates = []
    for axis, origin in enumerate((6, 0, 11)):
        coordinates.append([[(Fraction(point[axis])-origin)*weight
                             for point, weight in zip(row, weights, strict=True)]
                            for row, weights in zip(surface['controlPoints'], w, strict=True)])
    x, y, z = coordinates
    radial = add(product(x, x), product(y, y))
    ww = product(w, w)
    term = add(add(radial, product(z, z)), ww, 19**2 - 1)
    implicit = add(product(term, term), product(radial, ww), -4*19**2)
    # The other torus factor (rho+19)^2+z^2-1 is at least 360.
    # Dividing the squared tube-radius error by tubeRadius+1 can only reduce it.
    return max(abs(c) for row in implicit for c in row) / (low**4 * 360)


def multiply_curve(a, b):
    return product([a], [b])[0]


def difference(a, b):
    return [x-y for x, y in zip(a, b, strict=True)]


def cross(a, b):
    return [difference(multiply_curve(a[(k+1)%3], b[(k+2)%3]),
                       multiply_curve(a[(k+2)%3], b[(k+1)%3])) for k in range(3)]


def boundary_frame(surface, coedge):
    points = coedge['pcurve']['controlPoints']
    assert len(points) == 2
    fixed, = [axis for axis in range(2) if points[0][axis] == points[1][axis]]
    side = points[0][fixed]
    assert side in (0, 1) and {p[1-fixed] for p in points} == {0, 1}
    grid = [[tuple(Fraction(x)*Fraction(w) for x in p)+(Fraction(w),)
             for p, w in zip(row, weights, strict=True)]
            for row, weights in zip(surface['controlPoints'], surface['weights'], strict=True)]
    for axis, direction in enumerate(('U', 'V')):
        degree = surface['degree'+direction]
        assert surface['knots'+direction] == [0]*(degree+1)+[1]*(degree+1)
        assert (len(grid) if axis == 0 else len(grid[0])) == degree+1
    if fixed == 1:
        grid = list(zip(*grid))
    row, inner = (grid[0], grid[1]) if side == 0 else (grid[-1], grid[-2])
    h = list(zip(*row))
    tangent = [difference(c[1:], c[:-1]) for c in h]
    inward = [difference(c, base) for c, base in zip(zip(*inner), h)]
    def project(d):
        return [difference(multiply_curve(d[k], h[3]), multiply_curve(h[k], d[3]))
                for k in range(3)]
    return h, cross(project(tangent), project(inward))


def seam_bounds(brep, fillets):
    uses = {}
    for face_id, face in enumerate(brep['faces']):
        for coedge in brep['loops'][face['outer']]['coedges']:
            uses.setdefault(coedge['edge'], []).append((face_id, coedge))
    result = {}
    for edge, pair in uses.items():
        if not any(i in fillets for i, _ in pair):
            continue
        assert len(pair) == 2
        (h, a), (g, b) = [boundary_frame(brep['faces'][i]['surface'], c) for i, c in pair]
        assert h == g and min(h[3]) > 0
        dots = [multiply_curve(x, y) for x, y in zip(a, b)]
        coefficients = [sum(row) for row in zip(*dots)]
        lower = max(min(coefficients), -max(coefficients))
        assert lower > 0
        # atan(|cross|/|dot|) <= sum of component upper bounds / |dot|.
        bound = sum(max(map(abs, component)) for component in cross(a, b))/lower
        assert bound < Fraction(1, 10**12)
        result[edge] = float(bound)
    assert len(result) == 12
    return result


if __name__ == '__main__':
    with gzip.open(Path(sys.argv[1]), 'rt') as stream:
        doc = json.load(stream)
    brep = next(body['brep'] for body in doc['bodies'] if body['id'] == 'flange')
    bounds = {i: radius_bound(face['surface']) for i, face in enumerate(brep['faces'])
              if face['surface']['degreeU'] == face['surface']['degreeV'] == 2}
    assert len(bounds) == 4 and max(bounds.values()) < Fraction(1, 10**12)
    print(json.dumps({"radiusErrorUpperMm": {i: float(v) for i, v in bounds.items()},
                      "tangentPlaneAngleUpperRad": seam_bounds(brep, bounds)}, indent=2))
