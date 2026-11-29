"""Measure both rails of the swept rectangular section fixtures using OpenCascade."""
import argparse
import hashlib
import json
from pathlib import Path

from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.Geom import Geom_BSplineCurve
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.OCP.collections import Array1_gp_Pnt, Array1_int, Array1_double
from OCP.TopAbs import TopAbs_EDGE, TopAbs_SOLID
from OCP.TopExp import TopExp_Explorer
from OCP.gp import gp_Pnt


def array(values, array_type):
    result = array_type(1, len(values))
    for i, value in enumerate(values, 1):
        result.SetValue(i, value)
    return result


def check(source, step, end_setback):
    definition = json.loads(source.read_text())['edges'][8]['curve']
    knots = sorted(set(definition['knots']))
    spine = Geom_BSplineCurve(
        array([gp_Pnt(*p) for p in definition['controlPoints']], Array1_gp_Pnt),
        array(definition['weights'], Array1_double),
        array(knots, Array1_double),
        array([definition['knots'].count(k) for k in knots], Array1_int),
        definition['degree'], False)
    reader = STEPControl_Reader()
    assert reader.ReadFile(str(step)) == IFSelect_RetDone and reader.TransferRoots() == 1
    shape = reader.OneShape()
    solids = TopExp_Explorer(shape, TopAbs_SOLID)
    assert solids.More() and BRepCheck_Analyzer(shape).IsValid()
    solids.Next()
    assert not solids.More()
    edges = []
    it = TopExp_Explorer(shape, TopAbs_EDGE)
    while it.More():
        edges.append(it.Current())
        it.Next()
    sites = set(knots)
    for a, b in zip(knots, knots[1:]):
        sites.update(a + t*(b-a) for t in (.01, .25, .5, .75, .99))
    rows = []
    for u in sorted(sites):
        t = (u-knots[0])/(knots[-1]-knots[0])
        setback = (1-t) + t*end_setback
        x,y,z = spine.Value(u).Coord()
        for point in [(x-setback,y,z), (x,y+setback,z)]:
            vertex = BRepBuilderAPI_MakeVertex(gp_Pnt(*point)).Vertex()
            error = min(BRepExtrema_DistShapeShape(vertex, edge).Value() for edge in edges)
            assert error <= 1e-6, (u,point,error)
            rows.append(dict(parameter=u,pointMm=point,distanceToStepEdgeMm=error))
    return dict(stepSha256=hashlib.sha256(step.read_bytes()).hexdigest(),validSolids=1,railGauges=rows)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source', type=Path)
    parser.add_argument('step', type=Path)
    parser.add_argument('end_setback', type=float)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    args.report.write_text(json.dumps(check(args.source,args.step,args.end_setback),indent=2)+'\n')
