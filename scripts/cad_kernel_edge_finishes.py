"""Match selected topology in independently placed OCCT solids, then compare edits."""
import math
import tempfile
from pathlib import Path

from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepFilletAPI import BRepFilletAPI_MakeFillet, BRepFilletAPI_MakeChamfer
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_AsIs, STEPControl_Writer
from OCP.TopAbs import TopAbs_EDGE
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Ax2, gp_Dir, gp_Pnt
from cad_kernel_exchange import bodies
from cad_kernel_forms import reference
from cad_kernel_protocols import OPTIONS, cycle


def match(occt, model):
    midpoints = []
    for edge in model['edges']:
        a, b = [model['vertices'][i]['point'] for i in edge['vertices']]
        midpoints.append([(x+y)/2 for x, y in zip(a, b)])
    found = {}
    for entity in bodies(occt, TopAbs_EDGE):
        edge = TopoDS.Edge(entity)
        curve = BRepAdaptor_Curve(edge)
        mid = curve.Value((curve.FirstParameter()+curve.LastParameter())/2).Coord()
        i, = (i for i, p in enumerate(midpoints) if math.dist(mid, p) < 1e-8)
        if i in found and not found[i].IsSame(edge):
            raise AssertionError(('Ambiguous reference edge', i))
        found[i] = edge
    if len(found) != 12:
        raise AssertionError('Expected all twelve box edges')
    return found


def compare_edge_finishes(request, check, checked):
    frame = gp_Ax2(gp_Pnt(12, -9, 4), gp_Dir(2, -3, 6), gp_Dir(3, 2, 0))
    occt = BRepPrimAPI_MakeBox(frame, 10., 8., 6.).Shape()
    with tempfile.TemporaryDirectory(prefix='cad-edges-') as folder:
        path = Path(folder) / 'edges.step'
        writer = STEPControl_Writer()
        if (writer.Transfer(occt, STEPControl_AsIs) != IFSelect_RetDone or
                writer.Write(str(path)) != IFSelect_RetDone):
            raise AssertionError('Reference STEP writer failed')
        model = request('brep_exchange_import', text=path.read_text('ascii'), **OPTIONS)['model']
        names = model['topologyIds']['edges']
        for i, edge in sorted(match(occt, model).items()):
            for constructor, edit in [
                (BRepFilletAPI_MakeFillet, dict(kind='fillet', radiusMm=1.)),
                (BRepFilletAPI_MakeChamfer, dict(kind='chamfer', distanceMm=1.)),
            ]:
                op = constructor(occt)
                op.Add(1., edge)
                op.Build()
                expected = reference(checked(op))
                try:
                    out = request('brep_direct_edit', model=model, edit=dict(edge=names[i], **edit))
                    if out['report']['edgeId'] != names[i] or len(out['model']['faces']) != 7:
                        raise AssertionError('Wrong direct edge result')
                    cycle(request, check, path, out['model'], expected)
                except Exception as exc:
                    raise AssertionError((i, edit)) from exc
