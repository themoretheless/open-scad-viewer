"""Evaluate the retained clocks and the original patches independently in OCCT."""
from itertools import groupby
from math import hypot

from OCP.Geom import Geom_BSplineCurve
from OCP.collections import Array1_double, Array1_gp_Pnt, Array1_int
from OCP.gp import gp_Pnt, gp_Vec


def uv_spline(data):
    controls = data['controlPoints']
    poles = Array1_gp_Pnt(1, len(controls))
    weights = Array1_double(1, len(controls))
    for i, ((x, y), w) in enumerate(zip(controls, data['weights'], strict=True), 1):
        poles.SetValue(i, gp_Pnt(x, y, 0))
        weights.SetValue(i, w)
    runs = [(k, len(list(group))) for k, group in groupby(data['knots'])]
    knots = Array1_double(1, len(runs))
    multiplicity = Array1_int(1, len(runs))
    for i, (k, count) in enumerate(runs, 1):
        knots.SetValue(i, k)
        multiplicity.SetValue(i, count)
    return Geom_BSplineCurve(poles, weights, knots, multiplicity, data['degree'], False, False)


def field(degree, z):
    return dict(degreeU=degree, degreeV=2, knotsU=[0] * (degree+1) + [1] * (degree+1),
                knotsV=[0, 0, 0, 1, 1, 1], weights=[[1, 1, 1] for _ in range(degree+1)],
                controlPoints=[[[i/degree, j/2, z(i, j)] for j in range(3)] for i in range(degree+1)])


def compare_contacts(request, check, surface):
    plane = {'normal': [0, 0, 1], 'offset': 0}
    op = 'nurbs_quadratic_contacts'
    patch = field(2, lambda i, j: [1, -2, 4][i] + [4, -6, 9][j])
    event, = request(op, surface=patch, plane=plane)['points']
    if event['multiplicity'] != 2:
        raise AssertionError('A stationary patch must touch with order two')
    p, u, v = gp_Pnt(), gp_Vec(), gp_Vec()
    surface(patch).D1(*event['first'], p, u, v)
    check('quadraticIsolatedPointMm', p.Distance(gp_Pnt(1/3, 2/5, 0)), 1e-13)
    check('quadraticStationary', hypot(u.Z(), v.Z()), 1e-12)

    def circle(i, j):
        return [0, -0.5, 0][i] + [0.25, -0.25, 0.25][j]

    def parabola(i, j):
        return (6 if i == 4 else 0) + (6 if j == 2 else 0) - i*(i-1)*j/2

    def turn(i, j):
        return [0.25, -0.25, 0.25][j] + 0.125 - (0.25 if i == 3 else 0)

    cases = [
        (field(2, circle), None, 2, 1),
        (field(3, turn), None, 2, 1),
        (field(4, lambda i, j: parabola(i, j) - i), None, 2, 1),
        (field(4, lambda i, j: parabola(i, j) + i*j/8), field(4, lambda i, j: i*j/8), 1, 2),
        (field(4, lambda i, j: parabola(i, j) + i*j/8 - i), field(4, lambda i, j: i*j/8), 2, 1),
    ]
    for first, second, count, order in cases:
        operand = dict(plane=plane) if second is None else dict(second=second)
        report = request(op, surface=first, **operand)
        if (report['status'] != 'resolved' or report['permitsTopologyChange'] or report['points']
                or len(report['branches']) != count):
            raise AssertionError('Unexpected branch inventory')
        a = surface(first)
        b = surface(second) if second is not None else None
        sides = set()
        for branch in report['branches']:
            if branch['multiplicity'] != order or not (0 <= branch['imageErrorUpper'] <= 1e-9
                                                       and 0 <= branch['uvErrorUpper'] <= 1e-10):
                raise AssertionError('Invalid order or requested error bound')
            uv = uv_spline(branch['first'])
            st = uv_spline(branch['second']) if b else None
            for i in range(129):
                t = i/128
                x, y, _ = uv.Value(t).Coord()
                p = a.Value(x, y)
                if st:
                    r, s, _ = st.Value(t).Coord()
                    distance = p.Distance(b.Value(r, s))
                else:
                    distance = abs(p.Z())
                check('quadraticImageMm', distance, 1e-9)
                # The analytic bound concerns the exact images. A small
                # allowance here covers OCCT evaluation in double precision.
                check('quadraticOverBoundMm', max(0., distance-branch['imageErrorUpper']), 2e-13)
                if first['degreeU'] == 2:
                    check('quadraticCircleMm', abs(hypot(x-.5, y-.5)-.5), 1e-10)
                    if i == 64:
                        sides.add((y if report['axis'] == 'v' else x) > .5)
                if first['degreeU'] == 3 and i == 0:
                    check('quadraticTurnUv', hypot(x-.5**(1/3), y-.5), 1e-12)
        if first['degreeU'] == 2 and len(sides) != 2:
            raise AssertionError('Both halves of the circle must be present')
