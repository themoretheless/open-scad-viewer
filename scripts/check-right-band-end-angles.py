from pathlib import Path
import runpy
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.TopoDS import TopoDS
from OCP.TopAbs import TopAbs_FACE
g=runpy.run_path('scripts/verify-double-cut-left-turn-solid.py')
d=Path('docs/qualification/spatial-cubic-rim-2026-11-26')
shape=g['read'](d/'right-band-integrated-trial.step')

from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.BRepAdaptor import BRepAdaptor_Curve2d
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.TopExp import TopExp
from OCP.TopAbs import TopAbs_EDGE
import math,json
h=runpy.run_path('scripts/measure-double-cut-right-boundaries.py')
inc=h['EdgeFaces']();TopExp.MapShapesAndAncestors_s(shape,TopAbs_EDGE,TopAbs_FACE,inc)
faces=list(g['members'](shape,TopAbs_FACE));rows=[]
for i in range(1,inc.Extent()+1):
 ff=list(inc.FindFromIndex(i));ids=[next(k+1 for k,f in enumerate(faces) if f.IsSame(x)) for x in ff]
 curve=BRepAdaptor_Curve(TopoDS.Edge(inc.FindKey(i)))
 xs=[curve.Value(curve.FirstParameter()+(curve.LastParameter()-curve.FirstParameter())*k/8).X() for k in range(9)]
 end=next((x for x in [.21,.36] if max(abs(v-x) for v in xs)<1e-7),None)
 if end is None:continue
 assert len(ff)==2
 edge=TopoDS.Edge(inc.FindKey(i));curves=[BRepAdaptor_Curve2d(edge,TopoDS.Face(f)) for f in ff]
 surf=[BRepAdaptor_Surface(TopoDS.Face(f)) for f in ff];angles=[]
 for j in range(1,32):
  normals=[]
  for c,s in zip(curves,surf):
   t=c.FirstParameter()+(c.LastParameter()-c.FirstParameter())*j/32
   uv=c.Value(t);normals.append(BRepLProp_SLProps(s,uv.X(),uv.Y(),1,1e-12).Normal())
  angles.append(math.degrees(math.atan2(normals[0].XYZ().Crossed(normals[1].XYZ()).Modulus(),abs(normals[0].Dot(normals[1])))))
 rows.append(dict(xMm=end,edge=i,faces=ids,lengthMm=h["length"](inc.FindKey(i)),maximumSampleAngleDegrees=max(angles)))
print(rows);(d/'right-band-integrated-end-angles.json').write_text(json.dumps(rows,indent=2)+'\n')
