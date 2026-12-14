"""Independent section and solid checks for retained circular and conical faces."""
import math

from OCP.BRep import BRep_Builder
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common, BRepAlgoAPI_Cut, BRepAlgoAPI_Fuse, BRepAlgoAPI_Section
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import (
    BRepPrimAPI_MakeCone, BRepPrimAPI_MakeCylinder, BRepPrimAPI_MakeSphere,
    BRepPrimAPI_MakeTorus,
)
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_EDGE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS, TopoDS_Compound
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt
from cad_kernel_exchange import bodies


def primitive(s):
    axis = gp_Dir(*s.get('axis', [0, 0, 1]))
    origin = s.get('center', s.get('origin', s.get('apex')))
    if s['kind'] == 'cylinder':
        lo, hi = s['heights']
        p = [x + lo*d for x, d in zip(origin, axis.Coord())]
        return BRepPrimAPI_MakeCylinder(gp_Ax2(gp_Pnt(*p), axis), s['radius'], hi-lo)
    axes = gp_Ax2(gp_Pnt(*origin), axis)
    if s['kind'] == 'torus':
        return BRepPrimAPI_MakeTorus(axes, s['major'], s['minor'])
    if s['kind'] == 'sphere':
        return BRepPrimAPI_MakeSphere(axes, s['radius'])
    if s['kind'] == 'frustum':
        return BRepPrimAPI_MakeCone(axes, s['bottomRadius'], s['topRadius'], s['height'])
    if s['kind'] == 'cone':
        return BRepPrimAPI_MakeCone(axes, 0., s['radius'], s['height'])
    raise AssertionError(s)


Z = [0, 0, 1]
O = [0, 0, 0]


def ring(p=O):
    return dict(kind='torus', center=p, axis=Z, major=3., minor=1.)


def cone(p=O, axis=Z):
    return dict(kind='cone', apex=p, axis=axis, radius=5., height=5.)


def drum(p, radius, axis=Z, heights=(-5., 5.)):
    return dict(kind='cylinder', origin=p, axis=axis, radius=radius, heights=heights)


def sphere(p, radius):
    return dict(kind='sphere', center=p, radius=radius)


def section_cases():
    return [
        (cone(), drum([.3, .2, 2.], 1., [1., .3, 0.])),
        (cone(O, [1., 0., 1.]), drum([1., 0., 2.], 1., [1., 2., 0.])),
        (cone(), cone([-1., 1., 2.], [2., 0., 1.])),
        (cone(), sphere([2., 1., 1.], 1.75)),
        (ring(), sphere([3.5, .4, .3], 1.)),
        (ring(), ring([4., 2., .5])),
        (ring(), drum([2., .5, .25], 3.)),
        (ring(), cone([1., 0., -3.])),
    ]


def inverse(component, p):
    """Get a candidate chart parameter directly from an OCCT point."""
    kind = component['kind']
    if kind not in ('generatorArc', 'revolutionArc'):
        raise AssertionError(f'Expected a finite generator or station chart: {kind}')
    origin = component.get('apex', component.get('origin'))
    d = [x-y for x, y in zip(p, origin)]
    z = sum(x*y for x, y in zip(d, component['axis']))
    if kind == 'generatorArc':
        if abs(z) <= 1e-12:
            return None
        coordinate = sum(x*y for x, y in zip(d, component['radial'])) / (component['slope']*z)
        lo, hi = component['interval']
    else:
        coordinate = z
        lo, hi = component['heights']
    t = (coordinate-lo)/(hi-lo)
    if -1e-6 <= t <= 1+1e-6:
        return min(1., max(0., t))
    return None


def reverse_samples(reference):
    edges = TopExp_Explorer(reference, TopAbs_EDGE)
    while edges.More():
        curve = BRepAdaptor_Curve(TopoDS.Edge(edges.Current()))
        a, b = curve.FirstParameter(), curve.LastParameter()
        for i in range(11):
            # Interior points of every OCCT edge, including short seam pieces.
            yield curve.Value(a + (b-a)*(i+.5)/11).Coord()
        edges.Next()


def compare_section(request, check, checked, a, b):
    op = BRepAlgoAPI_Section(primitive(a).Face(), primitive(b).Face(), False)
    op.Approximation(True)
    op.Build()
    ref = checked(op)
    args = dict(first=a, second=b)
    r = request('nurbs_analytic_section', **args, samples=[[i/24, 0.] for i in range(25)])
    parts = r['report']['components']
    if r['report']['coverage'] != 'complete' or not parts or len(parts) != len(r['points']):
        raise AssertionError(r['report'])
    for part, row in zip(parts, r['points']):
        if len(row) != 25:
            raise AssertionError(part)
        for p in row:
            vertex = BRepBuilderAPI_MakeVertex(gp_Pnt(*p)).Vertex()
            distance = BRepExtrema_DistShapeShape(vertex, ref)
            if not distance.IsDone():
                raise AssertionError('OCCT point projection failed')
            check(part['kind'] + 'ToOcctMm', distance.Value(), 3e-6)
    goals = list(reverse_samples(ref))
    if not goals:
        raise AssertionError('OCCT section is empty')
    # Test the reverse inclusion without fitting the OCCT curve to the Rust
    # result. Replay possible inverse parameters on their original charts.
    queries = []
    for i, p in enumerate(goals):
        for j, component in enumerate(parts):
            t = inverse(component, p)
            if t is not None:
                queries.append((i, j, t))
    # A pole or a tangent extremum has no well-conditioned inverse in the
    # station parameter. Include every owned chart endpoint as a 3D candidate.
    ends = [p for row in r['points'] for p in (row[0], row[-1])]
    closest = [min(math.dist(p, end) for end in ends) for p in goals]
    capacity = min(1024, 32768//len(parts))
    for start in range(0, len(queries), capacity):
        block = queries[start:start+capacity]
        rows = request('nurbs_analytic_section', **args, samples=[[t, 0.] for _, _, t in block])['points']
        for k, (i, j, _) in enumerate(block):
            closest[i] = min(closest[i], math.dist(goals[i], rows[j][k]))
    for d in closest:
        check('occtToAnalyticChartMm', d, 2e-5)


def compare_sections(request, check, checked):
    for pair in section_cases():
        compare_section(request, check, checked, *pair)


def crossing_cases():
    axis = [0., -.96, .28]
    base = [.3, .12 + .96*8., 8.13 - .28*8.]
    stock = drum(O, 2., Z, [0., 16.])
    bore = drum(base, 1.2, axis, [0., 16.])
    shell = dict(kind='frustum', origin=O, axis=Z, bottomRadius=2.5, topRadius=1.5, height=16.)
    tool = dict(kind='frustum', origin=base, axis=axis, bottomRadius=1.45, topRadius=.95, height=16.)
    return [
        ('skewDrums', stock, bore),
        ('skewFrustumCylinder', shell, bore),
        ('skewFrusta', shell, tool),
        ('skewCylinderFrustum', stock, tool),
    ]


def boolean_cases():
    tilt = [.6, 0., .8]
    reverse = [-.6, 0., -.8]
    return [
        ('oblique', drum([1., 2., 4.], 2., tilt, [0., 4.]),
         drum([1., 5., 4.], 2., reverse, [-5., -1.])),
        ('offsetBore', drum(O, 4., Z, [0., 6.]), drum([1.25, -.5, 0.], 1., Z, [0., 6.])),
        ('blindBore', drum(O, 4., Z, [0., 6.]), drum([1.25, -.5, 0.], 1., Z, [2., 6.])),
        ('sphereTorus', ring(), sphere([3.5, .4, .3], 1.)),
        ('cylinderSphere', drum(O, 3.), sphere([2.5, .4, 0.], 2.)),
        *crossing_cases(),
    ]


def compare_boolean(request, check, checked, name, first, second, operation, swapped=False):
    if swapped:
        first, second = second, first
    actual = request('brep_solid_boolean', first=first, second=second,
                     operation=operation, maxToleranceMm=1e-6)['model']
    a, b = primitive(first).Shape(), primitive(second).Shape()
    if operation == 'xor':
        ref, builder = TopoDS_Compound(), BRep_Builder()
        builder.MakeCompound(ref)
        # Two independently cut solids can share a geometric rim. Fusing
        # them again would introduce a non-manifold edge in the reference.
        builder.Add(ref, checked(BRepAlgoAPI_Cut(a, b)))
        builder.Add(ref, checked(BRepAlgoAPI_Cut(b, a)))
    else:
        constructor = dict(union=BRepAlgoAPI_Fuse, intersection=BRepAlgoAPI_Common,
                           difference=BRepAlgoAPI_Cut)[operation]
        ref = checked(constructor(a, b))
    count = len(list(bodies(ref, TopAbs_SOLID)))
    if len(actual['bodies']) != count:
        raise AssertionError((name, operation, count, len(actual['bodies'])))
    if count == 0:
        if actual['faces'] or actual['edges'] or actual['vertices']:
            raise AssertionError('Residual topology in empty subtraction')
        check('emptySubtractions', 0., 0.)
        return
    if not all(s['closed'] for s in actual['shells']):
        raise AssertionError('An open shell was returned as a solid')
    measured = request('brep_validate_continuous', model=actual, massProperties=True,
                       maxCells=1000000, tolerance=1e-5)['massProperties']
    mass, area = GProp_GProps(), GProp_GProps()
    BRepGProp.VolumeProperties_s(ref, mass, 1e-11)
    BRepGProp.SurfaceProperties_s(ref, area, 1e-11)
    traced = name in ('sphereTorus', 'cylinderSphere') or name.startswith('skew')
    group = 'skewWalls' if name.startswith('skew') else ('traced' if traced else 'circular')
    check(group+'VolumeMm3', abs(measured['signedVolumeMm3'] - mass.Mass()), 5e-5 if traced else 1e-6)
    check(group+'AreaMm2', abs(measured['surfaceAreaMm2'] - area.Mass()), 5e-5 if traced else 1e-6)
    check(group+'CentroidMm', math.dist(measured['centroid'], mass.CentreOfMass().Coord()),
          5e-6 if traced else 1e-6)


def compare_solids(request, check, checked):
    for pair in boolean_cases():
        for operation in ('union', 'intersection', 'difference'):
            compare_boolean(request, check, checked, *pair, operation)
        compare_boolean(request, check, checked, *pair, 'difference', swapped=True)
        compare_boolean(request, check, checked, *pair, 'xor')
