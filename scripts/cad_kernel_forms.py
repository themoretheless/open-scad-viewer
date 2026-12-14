"""OCCT references constructed without using our B-rep topology or tessellator."""
import math
import tempfile
from pathlib import Path

from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepBuilderAPI import (
    BRepBuilderAPI_MakeEdge, BRepBuilderAPI_MakeFace, BRepBuilderAPI_MakeWire,
)
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepGProp import BRepGProp
from OCP.BRepPrimAPI import BRepPrimAPI_MakePrism
from OCP.GC import GC_MakeArcOfCircle
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_SOLID
from OCP.gp import gp_Pnt, gp_Vec

from cad_kernel_exchange import bodies, compare
from cad_kernel_revolution import primitive


def reference(shape):
    if not BRepCheck_Analyzer(shape).IsValid() or len(list(bodies(shape, TopAbs_SOLID))) != 1:
        raise AssertionError('Reference must be one valid solid')
    volume, area = GProp_GProps(), GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, volume, 1e-12)
    BRepGProp.SurfaceProperties_s(shape, area, 1e-12)
    return volume.Mass(), area.Mass(), volume.CentreOfMass().Coord()


def measurements(request, check, model, expected, group):
    if len(model['bodies']) != 1 or not all(s['closed'] for s in model['shells']):
        raise AssertionError('A solid feature must retain the full closed boundary')
    actual = request('brep_validate_continuous', model=model, massProperties=True,
                     maxCells=1000000, tolerance=1e-6)['massProperties']
    volume, area, center = expected
    check(group+'VolumeMm3', abs(actual['signedVolumeMm3']-volume), 1e-6)
    check(group+'AreaMm2', abs(actual['surfaceAreaMm2']-area), 1e-6)
    check(group+'CentroidMm', math.dist(actual['centroid'], center), 1e-7)


def round_prism():
    # Full Round on the far end of a 4 x 8 plate. Extrude the closed
    # profile with a single semicircle, independent of the kernel split.
    p = [gp_Pnt(x, y, 0) for x, y in [(0, 0), (4, 0), (4, 6), (0, 6)]]
    bow = GC_MakeArcOfCircle(p[2], gp_Pnt(2, 8, 0), p[3]).Value()
    wire = BRepBuilderAPI_MakeWire()
    for i in range(4):
        args = (bow,) if i == 2 else (p[i], p[(i+1) % 4])
        wire.Add(BRepBuilderAPI_MakeEdge(*args).Edge())
    end = BRepBuilderAPI_MakeFace(wire.Wire()).Face()
    return BRepPrimAPI_MakePrism(end, gp_Vec(0, 0, 6)).Shape()


def full_round(request, check):
    expected = reference(round_prism())
    source = request('brep_make_box', min=[0, 0, 0], max=[4, 8, 6])['model']
    history = request('brep_full_round', action='create', source=source, faces=[5, 4, 3])['document']
    result = request('brep_full_round', action='exchange', history=history, maxCells=100000)
    model = result['model']
    measurements(request, check, model, expected, 'fullRound')
    with tempfile.TemporaryDirectory(prefix='cad-round-') as folder:
        for unit in ('mm', 'in', 'm', 'cm'):
            data = request('brep_exchange_export', model=model, format='step', units=unit,
                           sharePoints=True, maxCells=100000)
            path = Path(folder) / f'round-{unit}.stp'
            path.write_text(data['text'], encoding='ascii')
            compare(check, path, [(expected[0], expected[2])], 7, 'fullRoundStep')


def shell_pairs(request, d):
    origin = [2, -3, 1]
    axis = [0, 0, 1]
    orb = dict(kind='sphere', center=origin, radius=4)
    ring = dict(kind='torus', center=origin, axis=[1, 2, 2], major=5, minor=2)
    yield orb, dict(orb, radius=4+d), []
    yield ring, dict(ring, minor=2+d), []
    # A 3:4:5 taper moves the conical skin by five fourths of the
    # normal shift in radius. The end planes also move axially.
    taper = dict(kind='frustum', origin=origin, axis=axis, bottomRadius=8, topRadius=2, height=8)
    yield taper, dict(taper, origin=[2, -3, 1-d], bottomRadius=8+2*d,
                      topRadius=2+d/2, height=8+2*d), []
    drum = dict(kind='cylinder', origin=origin, axis=axis, radius=3, heights=[0, 9])
    stock = request('brep_make_primitive', shape=drum)['model']
    caps = {}
    for i, face in enumerate(stock['faces']):
        heights = {p[2] for row in face['surface']['controlPoints'] for p in row}
        if len(heights) == 1:
            caps[heights.pop()] = i
    for low, high in [(False, False), (False, True), (True, False), (True, True)]:
        openings = ([caps[1]] if low else []) + ([caps[10]] if high else [])
        yield drum, dict(drum, radius=3+d, heights=[0 if low else -d, 9 if high else 9+d]), openings


def compare_forms(request, check, checked):
    full_round(request, check)
    for d in (-0.5, 0.5):
        for inner, changed, openings in shell_pairs(request, d):
            result = request('brep_miter_shell', model=inner, openings=openings, thicknessMm=abs(d),
                             direction='inward' if d < 0 else 'outward', maxCells=100000)
            if not result['audit']['ok'] or not result['namingComplete']:
                raise AssertionError('Shell audit or naming failed')
            stock, tool = (inner, changed) if d < 0 else (changed, inner)
            ref = checked(BRepAlgoAPI_Cut(primitive(stock).Shape(), primitive(tool).Shape()))
            measurements(request, check, result['model'], reference(ref), 'miterShell')
