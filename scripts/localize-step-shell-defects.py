"""Locate open boundaries and OCCT interference pairs on the imported STEP."""
import hashlib
import json
import runpy
import sys
from pathlib import Path

from OCP.BOPAlgo import BOPAlgo_CheckerSI
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.TopAbs import TopAbs_FACE, TopAbs_EDGE, TopAbs_VERTEX
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS

helpers = runpy.run_path(str(Path(__file__).with_name('measure-double-cut-right-boundaries.py')))
model = helpers['model']


def inspect(path):
    shape = model['read'](path)
    incidence = helpers['EdgeFaces']()
    TopExp.MapShapesAndAncestors_s(shape,TopAbs_EDGE,TopAbs_FACE,incidence)
    faces = list(model['members'](shape,TopAbs_FACE))
    def face_id(face):
        return next(i for i,item in enumerate(faces,1) if item.IsSame(face))
    def describe(item):
        kind = item.ShapeType()
        if kind==TopAbs_FACE:
            return dict(face=face_id(item))
        if kind==TopAbs_VERTEX:
            return dict(pointMm=BRep_Tool.Pnt_s(TopoDS.Vertex(item)).Coord(),
                        faces=[face_id(f) for f in faces if any(v.IsSame(item) for v in model['members'](f,TopAbs_VERTEX))])
        assert kind==TopAbs_EDGE
        edge=TopoDS.Edge(item)
        curve=BRepAdaptor_Curve(edge)
        return dict(edge=incidence.FindIndex(edge),lengthMm=helpers['length'](edge),
                    faces=[face_id(f) for f in incidence.FindFromKey(edge)],
                    endpointsMm=[curve.Value(t).Coord() for t in (curve.FirstParameter(),curve.LastParameter())])
    checker=BOPAlgo_CheckerSI()
    checker.AddArgument(shape)
    checker.SetLevelOfCheck(5)
    checker.SetNonDestructive(False)
    checker.Perform()
    assert not checker.HasErrors()
    ds=checker.DS()
    pairs=[[describe(ds.Shape(i)),describe(ds.Shape(j))] for i in range(ds.NbSourceShapes())
           for j in range(i+1,ds.NbSourceShapes()) if ds.HasInterf(i,j)]
    assert len(pairs)==ds.Interferences().Extent()
    return dict(stepSha256=hashlib.sha256(path.read_bytes()).hexdigest(),pairs=pairs,
                openEdges=[describe(incidence.FindKey(i)) for i in range(1,incidence.Extent()+1)
                           if incidence.FindFromIndex(i).Size()==1])


if __name__=='__main__':
    source=Path(sys.argv[1])
    report=inspect(source)
    source.with_suffix('.defects.json').write_text(json.dumps(report,indent=2)+'\n')
    print(len(report['pairs']),len(report['openEdges']))
