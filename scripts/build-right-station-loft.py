"""Rebuild the right junction from the trim wires of both retained solids."""
from pathlib import Path
import json,runpy
from OCP.BRepAlgoAPI import BRepAlgoAPI_Section
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeFace
from OCP.gp import gp_Pln,gp_Pnt,gp_Dir
from OCP.TopAbs import TopAbs_EDGE,TopAbs_FACE
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.TopoDS import TopoDS
g=runpy.run_path('scripts/verify-double-cut-left-turn-solid.py')
d=Path('docs/qualification/spatial-cubic-rim-2026-11-26')

from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeWire,BRepBuilderAPI_MakeVertex
from OCP.BRepOffsetAPI import BRepOffsetAPI_ThruSections
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRep import BRep_Tool
from OCP.TopExp import TopExp
from OCP.TopAbs import TopAbs_SOLID
from OCP.STEPControl import STEPControl_Writer,STEPControl_AsIs
shape=g['read'](d/'right-band-integrated-trial.step')
lo,hi=.29,.40
loft=BRepOffsetAPI_ThruSections(True,False,1e-7)
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
from OCP.TopAbs import TopAbs_WIRE
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import GeomAbs_Plane
for x,mn,mx in [(lo,-1,lo),(hi,hi,1)]:
 part=BRepAlgoAPI_Common(shape,BRepPrimAPI_MakeBox(gp_Pnt(mn,-2,-2),gp_Pnt(mx,2,2)).Shape()).Shape()
 caps=[]
 for f in g['members'](part,TopAbs_FACE):
  sf=BRepAdaptor_Surface(TopoDS.Face(f))
  if sf.GetType()==GeomAbs_Plane and abs(sf.Plane().Axis().Direction().X())>.99999999 and abs(sf.Plane().Location().X()-x)<1e-7:caps.append(f)
 cap,=caps;w,=g['members'](cap,TopAbs_WIRE);loft.AddWire(TopoDS.Wire(w))
loft.CheckCompatibility(True);loft.Build();assert loft.IsDone()
s=loft.Shape()
print('loft',BRepCheck_Analyzer(s).IsValid(),g['volume'](s))
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common,BRepAlgoAPI_Fuse
from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox

from OCP.BRepBuilderAPI import BRepBuilderAPI_Sewing,BRepBuilderAPI_MakeSolid
from OCP.TopAbs import TopAbs_VERTEX,TopAbs_SHELL
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import GeomAbs_Plane
from OCP.BRepLib import BRepLib
sew=BRepBuilderAPI_Sewing(1e-7)
for part,planes in [(s,[lo,hi]),(BRepAlgoAPI_Common(shape,BRepPrimAPI_MakeBox(gp_Pnt(-1,-2,-2),gp_Pnt(lo,2,2)).Shape()).Shape(),[lo]),(BRepAlgoAPI_Common(shape,BRepPrimAPI_MakeBox(gp_Pnt(hi,-2,-2),gp_Pnt(1,2,2)).Shape()).Shape(),[hi])]:
 for f in g['members'](part,TopAbs_FACE):
  sf=BRepAdaptor_Surface(TopoDS.Face(f))
  if sf.GetType()==GeomAbs_Plane and abs(sf.Plane().Axis().Direction().X())>.99999999 and any(abs(sf.Plane().Location().X()-x)<1e-7 for x in planes):continue
  sew.Add(f)
sew.Perform()
print('sewn',sew.NbFreeEdges(),sew.NbMultipleEdges(),flush=True)
shell,=g['members'](sew.SewedShape(),TopAbs_SHELL)
solid=BRepBuilderAPI_MakeSolid(TopoDS.Shell(shell)).Solid()
assert sew.NbFreeEdges()==sew.NbMultipleEdges()==0 and BRepLib.OrientClosedSolid_s(solid) and BRepCheck_Analyzer(solid).IsValid()
path=d/'right-station-sewn.step'
writer=STEPControl_Writer();writer.Transfer(solid,STEPControl_AsIs);writer.Write(str(path))
out,=g['members'](g['read'](path),TopAbs_SOLID);print('valid after STEP',BRepCheck_Analyzer(out).IsValid(),g['volume'](out))
