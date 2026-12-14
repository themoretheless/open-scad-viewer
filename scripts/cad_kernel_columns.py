"""Independent OCCT clipping of polynomial graph solids on finite footprints."""
import math
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox, BRepPrimAPI_MakeHalfSpace
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_SOLID
from OCP.gp import gp_Pnt

from cad_kernel_exchange import bodies


def examples():
    # Use the exact finite chart. Extending it before intersecting the
    # side walls adds approximation error to the OCCT reference.
    def flat(x, y):
        return 2.

    def base(x, y):
        return 2. + x * y / 4.

    yield 'diagonal', lambda x, y: base(x, y) + x + y - 1., base
    yield 'parallel', lambda x, y: base(x, y) + (x - .25) * (x - .75), base
    yield 'lens', lambda x, y: 2. + (x - .5)**2 + (y - .5)**2 - .0625, flat
    yield 'slanted', lambda x, y: base(x, y) + 3*x + 2*y - 1., base
    yield 'parabola', lambda x, y: base(x, y) + x*x - y, base
    yield 'hyperbola', lambda x, y: base(x, y) + x*y - .25, base
    yield 'quarter', lambda x, y: base(x, y) + x*x + y*y - .25, base


def exact_volumes(name):
    # The first roof differs from the second by a polynomial. Its
    # positive and negative parts have elementary closed-form integrals.
    base, positive, negative = {
        'diagonal': (33/16, 1/6, 1/6),
        'parallel': (33/16, 1/24, 1/48),
        'lens': (2., 1/6 - 1/16 + math.pi/512, math.pi/512),
        'slanted': (33/16, 1.5 + 1/36, 1/36),
        'parabola': (33/16, 1/10, 4/15),
        'hyperbola': (33/16, 3/64+math.log(4)/32, 3/64+math.log(4)/32),
        'quarter': (33/16, 5/12+math.pi/128, math.pi/128),
    }[name]
    return [base + positive, base - negative, positive, negative]


def graph_patch(patch, f, start, end):
    def controls(fn):
        a, b = fn(start), fn(end)
        return a, 2*fn((start + end)/2) - (a+b)/2, b

    values = controls(lambda x: x)
    def pole(i, j):
        z = controls(lambda x: controls(lambda y: f(x, y))[j])[i]
        return values[i], values[j], z
    return patch(pole, 3)


def reference(patch, surface, checked, f):
    roof = surface(graph_patch(patch, f, 0., 1.))
    face = BRepBuilderAPI_MakeFace(roof, 1e-10).Face()
    half = BRepPrimAPI_MakeHalfSpace(face, gp_Pnt(.5, .5, .5)).Solid()
    return checked(BRepAlgoAPI_Common(BRepPrimAPI_MakeBox(1., 1., 8.).Shape(), half))


def footprint_cases():
    # Expected common volumes come from direct integration over XY. These
    # bilinear reference surfaces have no internal knots or trim history.
    yield 'partial', (0, 2, 0, 2, 0, lambda x, y: 3 + x*y/4), (
        1, 3, 1, 3, 1, lambda x, y: 5 + x*y/4), (13, 20, 2.5625)
    yield 'alternating', (0, 3, 0, 2, 0, lambda x, y: 3 + x*y/4), (
        1, 4, 0, 2, 0, lambda x, y: 1 + x + x*y/4), (20.25, 24.75, 13)
    yield 'floor', (0, 2, 0, 2, 0, lambda x, y: 1 + x), (
        0, 2, 0, 2, 2, lambda x, y: 4 + x*y/4), (8, 9, 1)
    stock = (0, 4, 0, 4, 0, lambda x, y: 4 + x*y/16)
    yield 'cavity', stock, (1, 3, 1, 3, 1, lambda x, y: 2 + x*y/8), (68, 6, 6)
    yield 'recess', stock, (1, 3, 1, 3, 2, lambda x, y: 6 + x*y/8), (68, 18, 9)
    yield 'through', stock, (1, 3, 1, 3, -1, lambda x, y: 6 + x*y/8), (68, 30, 17)


def finite_column(patch, surface, checked, definition):
    x0, x1, y0, y1, floor, f = definition

    def pole(i, j):
        x, y = x0 + (x1 - x0)*i/2, y0 + (y1 - y0)*j/2
        return x, y, f(x, y)

    roof = patch(pole, 3)
    face = BRepBuilderAPI_MakeFace(surface(roof), 1e-10).Face()
    half = BRepPrimAPI_MakeHalfSpace(face, gp_Pnt((x0+x1)/2, (y0+y1)/2, floor)).Solid()
    stock = BRepPrimAPI_MakeBox(gp_Pnt(x0, y0, floor), gp_Pnt(x1, y1, 12)).Shape()
    return checked(BRepAlgoAPI_Common(stock, half)), dict(roof=roof, floorMm=floor, toleranceMm=1e-7)


def finite_cases(patch, surface, checked):
    for name, left, right, (av, bv, common) in footprint_cases():
        a, first = finite_column(patch, surface, checked, left)
        b, second = finite_column(patch, surface, checked, right)
        yield from operations(checked, name, a, b, first, second,
                              (av + bv - common, common, av - common, bv - common))


def cases(patch, surface, checked):
    for name, f, g in examples():
        a, b = [reference(patch, surface, checked, h) for h in (f, g)]
        first, second = [dict(roof=graph_patch(patch, h, 0., 1.), floorMm=0.,
                              toleranceMm=1e-7) for h in (f, g)]
        yield from operations(checked, name, a, b, first, second, exact_volumes(name))
    yield from finite_cases(patch, surface, checked)


def operations(checked, name, a, b, first, second, volumes):
    for volume, (op, ref, left, right) in zip(volumes, [
        ('union', BRepAlgoAPI_Fuse(a, b), first, second),
        ('intersection', BRepAlgoAPI_Common(a, b), first, second),
        ('difference', BRepAlgoAPI_Cut(a, b), first, second),
        ('difference', BRepAlgoAPI_Cut(b, a), second, first),
    ], strict=True):
        expected = []
        for body in bodies(checked(ref), TopAbs_SOLID):
            mass = GProp_GProps()
            area = GProp_GProps()
            BRepGProp.VolumeProperties_s(body, mass, 1e-11)
            BRepGProp.SurfaceProperties_s(body, area, 1e-11)
            c, inertia = mass.CentreOfMass(), mass.MatrixOfInertia()
            expected.append(([c.X(), c.Y(), c.Z()], mass.Mass(), area.Mass(),
                             [[inertia.Value(i+1, j+1) for j in range(3)] for i in range(3)]))
        if not expected and volume != 0:
            raise AssertionError(f'OCCT returned empty material for {name} {op}')
        if abs(sum(r[1] for r in expected) - volume) > 2e-7:
            raise AssertionError(f'OCCT volume for {name} {op} misses analytic value')
        yield name, dict(operation=op, first=left, second=right), sorted(expected), volume


def compare_columns(request, check, patch, surface, checked, examples=cases):
    def mid(pair):
        lo, hi = pair['lower'], pair['upper']
        if not (math.isfinite(lo) and math.isfinite(hi) and lo <= hi):
            raise AssertionError(pair)
        return (lo + hi) / 2

    for name, args, expected, analytic in examples(patch, surface, checked):
        model = request('brep_graph_boolean', **args)['model']
        if len(model['bodies']) != len(expected):
            raise AssertionError((name, args['operation'], len(model['bodies']), len(expected)))
        actual = []
        lo, hi = 0., 0.
        for i, _ in enumerate(model['bodies']):
            part = request('brep_extract_body', model=model, bodyIndex=i)['model']
            r = request('brep_mass_bounds', model=part, relativeWidth=1e-7, maxCells=4096)
            if not r['audit']['ok'] or not r['withinTolerance']:
                raise AssertionError((name, args['operation'], r))
            lo += r['signedVolumeMm3']['lower']
            hi += r['signedVolumeMm3']['upper']
            actual.append(([mid(p) for p in r['centroid']], mid(r['signedVolumeMm3']),
                           mid(r['surfaceAreaMm2']), [[mid(p) for p in row] for row in r['inertiaMm5']]))
        if not lo <= analytic <= hi:
            raise AssertionError((name, args['operation'], lo, analytic, hi))
        for (c, v, a, tensor), (ctr, vol, area, inertia) in zip(sorted(actual), expected):
            check('columnVolumeMm3', abs(v - vol), 2e-7)
            check('columnCentroidMm', math.dist(c, ctr), 2e-6)
            check('columnAreaMm2', abs(a - area), 2e-6)
            for i in range(3):
                for j in range(3):
                    check('columnInertiaMm5', abs(tensor[i][j] - inertia[i][j]), 2e-7)
