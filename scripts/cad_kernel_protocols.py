"""Bidirectional exchange from independently authored OCCT AP203, AP214 and AP242 files."""
import math
import tempfile
from pathlib import Path

from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Curve2d, BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Cut
from OCP.BRepPrimAPI import (
    BRepPrimAPI_MakeBox as Box, BRepPrimAPI_MakeCylinder as Cylinder,
    BRepPrimAPI_MakeCone as Cone, BRepPrimAPI_MakeSphere as Sphere, BRepPrimAPI_MakeTorus as Torus,
)
from OCP.IFSelect import IFSelect_RetDone
from OCP.Interface import Interface_Static
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Controller, STEPControl_Writer
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_SHELL
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt
from cad_kernel_exchange import bodies, read
from cad_kernel_forms import measurements, reference

OPTIONS = dict(format='step', maxCells=1_000_000)


def shapes(checked):
    q = math.pi / 2
    frame = gp_Ax2(gp_Pnt(3, -6, 10), gp_Dir(0, .6, .8), gp_Dir(1, 0, 0))
    stock = Box(20., 10., 3.).Shape()
    for x, r in [(4., 1.), (16., 2.)]:
        tool = Cylinder(gp_Ax2(gp_Pnt(x, 5, -1), gp_Dir(0, 0, 1)), r, 5.).Shape()
        stock = checked(BRepAlgoAPI_Cut(stock, tool))
    yield 'bores', stock
    yield 'placed-box', Box(frame, 4., 5., 6.).Shape()
    for key, args in [('axial', ()), ('placed', (frame,))]:
        yield key+'-cylinder', Cylinder(*args, 3., 8.).Shape()
        yield key+'-cone', Cone(*args, 4., 0., 6.).Shape()
        yield key+'-frustum', Cone(*args, 5., 3., 7.).Shape()
        yield key+'-sphere', Sphere(*args, 5.).Shape()
        yield key+'-torus', Torus(*args, 8., 2.).Shape()
    yield 'base-apex', Cone(frame, 0., 6., 4.).Shape()
    yield 'growing', Cone(frame, 2., 6., 4.).Shape()
    yield 'cone-sector', Cone(frame, 5., 2., 4., 3.78).Shape()
    yield 'apex-sector', Cone(frame, 5., 0., 4., 2.3).Shape()
    yield 'quarter-cylinder', Cylinder(4., 5., q).Shape()
    yield 'short-cylinder', Cylinder(4., 5., math.pi*.7).Shape()
    yield 'wide-cylinder', Cylinder(frame, 3., 7., 5.1).Shape()
    yield 'north', Sphere(4., 0., q).Shape()
    yield 'south', Sphere(4., -q, 0.).Shape()
    yield 'sphere-band', Sphere(4., -.74, .89).Shape()
    yield 'octant', Sphere(4., 0., q, q).Shape()
    yield 'sphere-sector', Sphere(4., q).Shape()
    yield 'cut-sphere', Sphere(frame, 4., -.7, 1.12, 3.63).Shape()
    yield 'half-ring', Torus(6., 2., 2*q).Shape()
    yield 'elbow', Torus(frame, 6., 2., q).Shape()
    yield 'torus-sector', Torus(6., 2., 2.23).Shape()
    yield 'torus-band', Torus(6., 2., .3, 2.3).Shape()
    yield 'torus-quarter', Torus(6., 2., 0., q, q).Shape()
    yield 'tube', checked(BRepAlgoAPI_Cut(Cylinder(5., 8.).Shape(), Cylinder(2., 8.).Shape()))
    cut = Cylinder(gp_Ax2(gp_Pnt(7, 3, 0), gp_Dir(0, 0, 1)), 2., 6.).Shape()
    yield 'notch', checked(BRepAlgoAPI_Cut(Box(8., 6., 5.).Shape(), cut))
    bore = Cylinder(gp_Ax2(gp_Pnt(4, 3, -3), gp_Dir(0, .3, 1)), 1.3, 12.).Shape()
    yield 'inclined', checked(BRepAlgoAPI_Cut(Box(8., 12., 5.).Shape(), bore))


def check_lifts(check, shape):
    # Independent spot checks complement the native continuous certificates.
    for face in bodies(shape, TopAbs_FACE):
        face = TopoDS.Face(face)
        support = BRepAdaptor_Surface(face)
        for edge in bodies(face, TopAbs_EDGE):
            edge = TopoDS.Edge(edge)
            if BRep_Tool.Degenerated_s(edge):
                continue
            world, pc = BRepAdaptor_Curve(edge), BRepAdaptor_Curve2d(edge, face)
            gap = 0.
            for i in range(33):
                t = i / 32
                p = world.Value(world.FirstParameter()*(1-t) + world.LastParameter()*t)
                q = pc.Value(pc.FirstParameter()*(1-t) + pc.LastParameter()*t)
                gap = max(gap, p.Distance(support.Value(q.X(), q.Y())))
            check('protocolEdgeSampleMm', gap, 1e-6)


def cycle(request, check, path, model, expected):
    measurements(request, check, model, expected, 'protocolInput')
    data = request('brep_exchange_export', model=model, units='mm', sharePoints=True, **OPTIONS)['text']
    path.write_text(data, encoding='ascii')
    restored = read(path)
    for kind, field in [(TopAbs_FACE, 'faces'), (TopAbs_SHELL, 'shells')]:
        if len(list(bodies(restored, kind))) != len(model[field]):
            raise AssertionError(('STEP topology changed', field))
    check_lifts(check, restored)
    v, a, c = reference(restored)
    check('protocolStepVolumeMm3', abs(v-expected[0]), 1e-6)
    check('protocolStepAreaMm2', abs(a-expected[1]), 1e-6)
    check('protocolStepCentroidMm', math.dist(c, expected[2]), 1e-7)
    copy = request('brep_exchange_import', text=data, **OPTIONS)
    if copy['report']['protocol'] != 'AP242' or not copy['report']['identity']['preserved']:
        raise AssertionError('Missing AP242 topology identity')
    for kind in ('faces', 'edges', 'vertices'):
        if sorted(copy['model']['topologyIds'][kind]) != sorted(model['topologyIds'][kind]):
            raise AssertionError(('Identity drift', kind))
    measurements(request, check, copy['model'], expected, 'protocolReimport')
    return copy['model']


def compare_protocols(request, check, checked):
    STEPControl_Controller.Init_s()
    prop = 'write.step.schema'
    previous = Interface_Static.CVal_s(prop)
    try:
        with tempfile.TemporaryDirectory(prefix='cad-protocols-') as folder:
            path = Path(folder) / 'part.step'
            cases = list(shapes(checked))
            for schema in ['AP203', 'AP214IS', 'AP242DIS']:
                if not Interface_Static.SetCVal_s(prop, schema):
                    raise AssertionError(('OCCT STEP writer schema unavailable', schema))
                for name, shape in cases:
                    try:
                        writer = STEPControl_Writer()
                        if (writer.Transfer(shape, STEPControl_AsIs) != IFSelect_RetDone or
                                writer.Write(str(path)) != IFSelect_RetDone):
                            raise AssertionError('OCCT STEP transfer failed')
                        part = request('brep_exchange_import', text=path.read_text(), **OPTIONS)
                        report = part['report']
                        if report['protocol'] != schema[:5]:
                            raise AssertionError(('Incorrect protocol', report['protocol']))
                        marker = schema[:5].lower()+'.geometry_only'
                        if (marker in report['metadataLoss']) != (schema != 'AP242DIS'):
                            raise AssertionError(('Incorrect metadata scope', report['metadataLoss']))
                        expected = reference(shape)
                        model = cycle(request, check, path, part['model'], expected)
                        if name == 'bores':
                            cap = next(i for i, f in enumerate(model['faces']) if len(f['holes']) == 2)
                            wire = model['loops'][model['faces'][cap]['outer']]['coedges']
                            ends = [model['edges'][e['edge']]['vertices'][int(e['reversed'])] for e in wire]
                            split = request('brep_direct_edit', model=model,
                                            edit=dict(kind='split-face', face=cap, vertices=ends[::2]))
                            half = cycle(request, check, path, split['model'], expected)
                            joined = request('brep_direct_edit', model=half,
                                             edit=dict(kind='join-faces', edge=split['report']['edgeId']))
                            cycle(request, check, path, joined['model'], expected)
                    except Exception as exc:
                        raise AssertionError((schema, name)) from exc
    finally:
        if not Interface_Static.SetCVal_s(prop, previous):
            raise AssertionError(('Failed to restore STEP writer', previous))
