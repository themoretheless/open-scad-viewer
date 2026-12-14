"""Independent sectional and contact checks of mixed longitudinal finishes."""
import math
import tempfile
from pathlib import Path
from OCP.BRep import BRep_Tool
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.gp import gp_Pnt, gp_Vec
from numpy.polynomial.legendre import leggauss
from OCP.TopAbs import TopAbs_FACE
from OCP.TopoDS import TopoDS
from cad_kernel_exchange import bodies, read
from cad_kernel_forms import reference, measurements
from cad_kernel_protocols import OPTIONS, check_lifts

STOCK = dict(kind="block", min=[0., 0., 0.], max=[10., 8., 6.])
BLENDS = [
    dict(kind='round', edge=8, radiiMm=[0.8, 1.2, 0.7]),
    dict(kind='g2', edge=9, face=5, firstMm=[1.1, 0.9], otherMm=[1.4, 1.3]),
    dict(kind='g3', edge=10, face=3, firstMm=[1.2], otherMm=[2.1, 1.6]),
    dict(kind='chamfer', edge=11, face=4, firstMm=[1., 1.1], otherMm=[1.8, 0.8]),
]


def compare_prism(request, check):
    result = request('brep_direct_edit', model=STOCK, edit=dict(kind='blend', edges=BLENDS))
    m = result['model']
    if len(m['faces']) != 10 or len(result['report']['rails']) != 4:
        raise AssertionError('Unexpected edge blend topology')
    with tempfile.TemporaryDirectory(prefix='cad-prism-') as folder:
        text = request('brep_exchange_export', model=m, units='mm', sharePoints=True, **OPTIONS)['text']
        path = Path(folder) / 'prism.step'
        path.write_text(text, encoding='ascii')
        shape = read(path)
        check_lifts(check, shape)
        volume, _, center = reference(shape)
        areas = design_area(56)
        check('prismDesignConvergenceMm2', abs(sum(areas)-sum(design_area(88))), 1e-9)
        expected = (volume, math.fsum(areas), center)
        check_sides(shape, areas, check)
        measurements(request, check, m, expected, 'prism')
        imported = request('brep_exchange_import', text=text, **OPTIONS)['model']
        measurements(request, check, imported, expected, 'prismReimport')
        if imported['topologyIds']['faces'] != m['topologyIds']['faces']:
            raise AssertionError('Lost contact topology')
        check('prismLossMm3', abs(480. - expected[0] - result['report']['removedMm3']), 1e-6)

def gauss(n):
    x, w = leggauss(n)
    return [(float(a+1)*0.5, float(b)*0.5) for a, b in zip(x, w)]


def profiles(v):
    # Endpoints in the fixed world frame, independent of the source chart.
    r = .8 + .8*v - .9*v*v
    return {1: (r, .8-1.8*v, r, .8-1.8*v),
            2: (1.1-.2*v, -.2, 1.4-.1*v, -.1),
            3: (1.2, 0., 2.1-.5*v, -.5),
            0: (1+.1*v, .1, 1.8-v, -1.)}


def cap(v):
    area = 80.
    for k, (a, _, b, _) in profiles(v).items():
        area -= a*b*((1.-math.pi/4.) if k == 1 else {0: .5, 2: 1./20, 3: 1./70}[k])
    return area


def design_area(n):
    rule = gauss(n)
    parts = [0.]*4 + [0., cap(0.), cap(1.)]
    for v, w in rule:
        perimeter = 36.
        for k, (a, da, b, db) in profiles(v).items():
            perimeter -= a+b
            # Direct parametrization of the intended section, with true
            # angle (not a rational knot parameter) on the circular side.
            def jacobian(u):
                if k == 1:
                    t = math.pi/2*u
                    return math.pi/2*a*math.hypot(6., da*(math.cos(t)+math.sin(t)-1.))
                d = k+1
                xu, yu = -a*d*(1-u)**k, b*d*u**k
                xv, yv = da*(1-u)**d, db*u**d
                return math.hypot(6.*xu, 6.*yu, xu*yv-xv*yu)
            parts[k] += w*math.fsum(weight*jacobian(u) for u, weight in rule)
        parts[4] += 6.*w*perimeter
    return parts


def check_sides(shape, areas, check):
    # OCCT's whole-shape adaptive area estimate can stop too early on
    # high-order joins. Integrate the actual STEP derivatives per patch,
    # comparing them independently to the specified design at the same bound.
    rule = gauss(72)
    p, du, dv = gp_Pnt(), gp_Vec(), gp_Vec()
    visited, walls = set(), 0.
    supports = {1: ((1, 0.), (0, 10.)), 2: ((0, 0.), (1, 0.)), 3: ((0, 10.), (1, 8.))}
    for f in bodies(shape, TopAbs_FACE):
        s = BRep_Tool.Surface_s(TopoDS.Face(f))
        if s.Bounds() != (0., 1., 0., 1.):
            raise AssertionError('Unexpected trim chart')
        if abs(s.Value(.5, 0.).Z()-s.Value(.5, 1.).Z()) < 1e-9:
            index = 5 + int(s.Value(.5, .5).Z() > 3.)
            props = GProp_GProps()
            BRepGProp.SurfaceProperties_s(f, props, 1e-12)
            check('prismCapAreaMm2', abs(props.Mass()-areas[index]), 1e-6)
            visited.add(index)
            continue
        def jacobian(u, v):
            s.D1(u, v, p, du, dv)
            return du.Crossed(dv).Magnitude()
        actual = math.fsum(a*b*jacobian(u,v) for u,a in rule for v,b in rule)
        k = s.UDegree()-1
        # Four planar walls are degree one in U, as is the bevel at x=0,y=8.
        if k == 0 and s.Value(.5, .5).Coord()[0] in (0., 10.):
            walls += actual
            continue
        if k == 0 and s.Value(.5, .5).Coord()[1] in (0., 8.):
            walls += actual
            continue
        check('prismProfileAreaMm2', abs(areas[k]-actual), 1e-6)
        visited.add(k)
        for j in range(17):
            v = j/16
            a, _, b, _ = profiles(v)[k]
            for u in [0., .125, .5, .875, 1.]:
                x, y, z = s.Value(u,v).Coord()
                if k == 1:
                    error = abs(math.hypot(x-10.+a, y-a)-a)
                else:
                    h, t = (1.-u)**(k+1)*a, u**(k+1)*b
                    target = {0: (h,8.-t), 2: (t,h), 3: (10.-t,8.-h)}[k]
                    error = math.dist(target,(x,y))
                check('prismSectionMm', math.hypot(z-6.*v, error), 1e-8)
            for end, (axis, offset) in enumerate(supports.get(k, ())):
                check('prismContactMm', abs(s.Value(end,v).Coord()[axis]-offset), 1e-8)
                for total in range(1,k+1):
                    for order in range(total+1):
                        jet = s.DN(end,v,order,total-order).Coord()[axis]
                        check('prismContactJet'+str(total), abs(jet), 1e-8)
    check('prismWallsAreaMm2', abs(walls-areas[4]), 1e-6)
    if visited != {0,1,2,3,5,6}:
        raise AssertionError(('Missing reference patches', visited))
