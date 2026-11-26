import runpy,json,sys
from pathlib import Path
g=runpy.run_path('scripts/verify-double-cut-transition-shell.py')
from OCP.BRepAlgoAPI import BRepAlgoAPI_Section
from OCP.BRepFeat import BRepFeat_SplitShape
from OCP.BRep import BRep_Tool
from OCP.TopoDS import TopoDS
from OCP.TopAbs import TopAbs_FACE,TopAbs_EDGE,TopAbs_VERTEX
from OCP.TopExp import TopExp_Explorer
from OCP.STEPControl import STEPControl_Writer, STEPControl_AsIs
from OCP.IFSelect import IFSelect_RetDone
from OCP.BRepCheck import BRepCheck_Analyzer
def sub(shape,kind,cast):
 e=TopExp_Explorer(shape,kind)
 while e.More():
  yield cast(e.Current())
  e.Next()
def vertices(shape):
 return [BRep_Tool.Pnt_s(v) for v in sub(shape,TopAbs_VERTEX,TopoDS.Vertex)]
d=Path(sys.argv[1])
r=json.loads((d/'right-exterior-continuation.json').read_text())
patch=g['BRepBuilderAPI_MakeFace'](g['bezier'](r['surface']),1e-7).Face()
opposite,=[face for face in g['other_source_faces'](d/'double-cut.step',None) if max(p.X() for p in vertices(face))>.9]
cut=BRepAlgoAPI_Section(patch,opposite,False)
cut.ComputePCurveOn1(True);cut.ComputePCurveOn2(True);cut.Approximation(True);cut.Build()
assert cut.IsDone()
edge,=sub(cut.Shape(),TopAbs_EDGE,TopoDS.Edge)
split=BRepFeat_SplitShape(patch);split.Add(edge,patch);split.Build()
assert split.IsDone()
parts=list(sub(split.Shape(),TopAbs_FACE,TopoDS.Face))
assert len(parts)==2
inside,=[f for f in parts if min(p.X() for p in vertices(f))<.7]
assert BRepCheck_Analyzer(inside).IsValid()
print([p.Coord() for p in vertices(edge)],r['fieldUpperPerMm'])
from OCP.BRepBuilderAPI import BRepBuilderAPI_Sewing,BRepBuilderAPI_MakeSolid
from OCP.BRepLib import BRepLib
from OCP.TopAbs import TopAbs_SHELL, TopAbs_SOLID
from OCP.BRepGProp import BRepGProp
from OCP.GProp import GProp_GProps
from OCP.STEPControl import STEPControl_Reader
split=BRepFeat_SplitShape(opposite);split.Add(edge,opposite);split.Build()
assert split.IsDone()
opposite,=[f for f in sub(split.Shape(),TopAbs_FACE,TopoDS.Face) if min(p.X() for p in vertices(f))<.01]
data=json.loads((d/'double-cut-central-strip.json').read_text())
left=json.loads((d/'left-exterior-continuation.json').read_text())
definition=json.loads(Path('tests/fixtures/cad-step/double-cut-tetrahedron.definition.json').read_text())
sew=BRepBuilderAPI_Sewing(1e-7)
for surface in [data['surface'],left['surface'],*(e['surface'] for e in data['endPanels'])]:
 sew.Add(g['BRepBuilderAPI_MakeFace'](g['bezier'](surface),1e-7).Face())
for face in [inside,opposite,g['exterior_face'](left),*(g['trimmed_support'](data,s,definition,left,r) for s in range(2))]:
 sew.Add(face)
sew.Perform()
assert sew.NbFreeEdges()==0 and sew.NbMultipleEdges()==0,(sew.NbFreeEdges(),sew.NbMultipleEdges())
shell,=sub(sew.SewedShape(),TopAbs_SHELL,TopoDS.Shell)
solid=BRepBuilderAPI_MakeSolid(shell).Solid()
assert BRepLib.OrientClosedSolid_s(solid) and BRepCheck_Analyzer(solid).IsValid()
dst=d/'exterior-runout-solid.step'
writer=STEPControl_Writer();assert writer.Transfer(solid,STEPControl_AsIs)==IFSelect_RetDone and writer.Write(str(dst))==IFSelect_RetDone
reader=STEPControl_Reader();assert reader.ReadFile(str(dst))==IFSelect_RetDone and reader.TransferRoots()==1
body,=sub(reader.OneShape(),TopAbs_SOLID,TopoDS.Solid)
assert BRepCheck_Analyzer(body).IsValid()
mass=GProp_GProps();BRepGProp.VolumeProperties_s(body,mass,1e-9)
print('closed solid',mass.Mass())
assert 0 < mass.Mass() < 1/6
