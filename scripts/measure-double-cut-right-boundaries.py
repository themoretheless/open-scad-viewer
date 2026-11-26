"""Measure how much of each free edge lies on the current solid boundary."""
import hashlib
import json
import runpy
import sys
from pathlib import Path
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeVertex
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS
from OCP.collections import IndexedDataMap_TopoDS_Shape_List_TopoDS_Shape_TopTools_ShapeMapHasher as EdgeFaces

model = runpy.run_path(str(Path(__file__).with_name('verify-double-cut-left-turn-solid.py')))


def length(shape):
    properties = GProp_GProps()
    BRepGProp.LinearProperties_s(shape, properties)
    return properties.Mass()


def main(directory):
    paths = [directory/name for name in ('right-g2-wide-shell.step','left-g2-turn-solid.step')]
    patch, body = map(model['read'],paths)
    faces = list(model['members'](body,TopAbs_FACE))
    incidence = EdgeFaces()
    TopExp.MapShapesAndAncestors_s(patch,TopAbs_EDGE,TopAbs_FACE,incidence)
    rows = []
    for i in range(1,incidence.Extent()+1):
        if incidence.FindFromIndex(i).Size()!=1:
            continue
        edge = TopoDS.Edge(incidence.FindKey(i))
        curve = BRepAdaptor_Curve(edge)
        mid = curve.Value((curve.FirstParameter()+curve.LastParameter())/2)
        witness = BRepBuilderAPI_MakeVertex(mid).Vertex()
        coverage, distances = [], []
        for j,face in enumerate(faces):
            common = BRepAlgoAPI_Common(edge,face)
            assert common.IsDone()
            shared = length(common.Shape())
            if shared>1e-7:
                coverage.append(dict(face=j,lengthMm=shared))
            separation = BRepExtrema_DistShapeShape(witness,face)
            assert separation.IsDone()
            distances.append(separation.Value())
        rows.append(dict(edge=i,lengthMm=length(edge),overlaps=coverage,
                         midpointMm=mid.Coord(),midpointToBodyBoundaryMm=min(distances)))
    assert len(rows)==8
    report=dict(inputSha256=[hashlib.sha256(p.read_bytes()).hexdigest() for p in paths], edges=rows)
    (directory/'right-g2-boundary-coverage.json').write_text(json.dumps(report,indent=2)+'\n')
    for row in rows:
        print(row['edge'],round(row['lengthMm'],6),row['overlaps'],round(row['midpointToBodyBoundaryMm'],6))


if __name__=='__main__':
    main(Path(sys.argv[1]))
