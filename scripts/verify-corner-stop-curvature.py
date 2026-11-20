"""Detect nonplanar ruled stops that collapse to a point in the native fixture."""
import json
import argparse
from fractions import Fraction as F
from pathlib import Path


def midpoint(points):
    while len(points) > 1:
        points = [[(a+b)/2 for a,b in zip(p,q)] for p,q in zip(points, points[1:])]
    return points[0]


def derivative(points):
    return [[(b-a)*(len(points)-1) for a,b in zip(p,q)] for p,q in zip(points, points[1:])]


def dot(a, b):
    return sum(x*y for x,y in zip(a,b))


def inspect(surface):
    net = surface['controlPoints']
    degree = len(net)-1
    if (surface['degreeU'] != degree or surface['knotsU'] != [0]*len(net)+[1]*len(net)
            or surface['degreeV'] != 1 or surface['knotsV'] != [0,0,1,1]
            or any(row != [1,1] for row in surface['weights'])
            or any(len(row) != 2 or row[1] != net[0][1] for row in net)):
        raise ValueError('Expected one polynomial cone with a collapsed terminal edge')
    # S(u,t) = apex + t D(u), t=1-v. Gaussian curvature vanishes. The
    # square of the other principal curvature is C/t². All computations
    # through the comparison with the curvature limit use exact rationals.
    displacement = [[F(x)-F(y) for x,y in zip(row[0],row[1])] for row in net]
    # Every transverse section is a positive scaling of the original
    # quintic. Prove monotone angular traversal on the open face using its
    # Bernstein coordinates in the two limiting generators.
    left, right = displacement[0], displacement[-1]
    for x,y in [(0,1),(1,2),(2,0)]:
        determinant = left[x]*right[y] - left[y]*right[x]
        if determinant:
            break
    else:
        raise ValueError('Collinear stop generators')
    coefficients = [((v[x]*right[y]-v[y]*right[x])/determinant,
                     (left[x]*v[y]-left[y]*v[x])/determinant) for v in displacement]
    planar = all(all(a*left[k]+b*right[k] == v[k] for k in range(3))
                 for (a,b),v in zip(coefficients, displacement))
    if planar:
        monotone = all(a >= c and b <= d for (a,b),(c,d) in zip(coefficients, coefficients[1:]))
        if not monotone:
            raise ValueError('Angular traversal of the planar stop remains unresolved')
        return dict(exactPlanarity=True, regularOpenFace=True,
                    limitingAbsolutePrincipalCurvaturePerMm=0)
    d = midpoint(displacement)
    first = derivative(displacement)
    du, duu = midpoint(first), midpoint(derivative(first))
    normal = [du[(i+1)%3]*d[(i+2)%3]-du[(i+2)%3]*d[(i+1)%3] for i in range(3)]
    if not dot(normal, normal):
        raise ValueError('Singular midpoint generator')
    coefficient = dot(normal,duu)**2 * dot(d,d)**2 / dot(normal,normal)**3
    if not coefficient:
        return dict(midpointGeneratorFlat=True)
    power = 0
    while coefficient * 4**power <= 100:
        power += 1
    return dict(midpointGeneratorFlat=False, radialDistanceFromPole=f'2^-{power}',
                u='1/2', principalCurvaturePerMm=float(coefficient*4**power)**0.5,
                exceedsTenExactly=True, unboundedAtPole=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model', type=Path)
    parser.add_argument('--require-planar', action='store_true')
    args = parser.parse_args()
    model = json.loads(args.model.read_text())
    arms, remainder = divmod(len(model['faces']), 6)
    if remainder or arms not in (5,6,8) or len(model['bodies']) != 1:
        raise ValueError('Expected a sewn cyclic corner fixture')
    stops = [dict(face=i, **inspect(model['faces'][i]['surface']))
             for i in range(2*arms+1,4*arms,2)]
    print(json.dumps(stops, indent=2))
    if args.require_planar and not all(s.get('exactPlanarity') and s.get('regularOpenFace') for s in stops):
        raise SystemExit(1)
