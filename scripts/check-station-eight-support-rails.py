"""Build UV rails on the four trimmed supports and check the junction tangent planes."""
import json
from pathlib import Path
import runpy
import sys
import numpy as np
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
from OCP.BRepBuilderAPI import BRepBuilderAPI_MakeEdge
from OCP.BRepLib import BRepLib
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.Geom2d import Geom2d_Line, Geom2d_TrimmedCurve
from OCP.gp import gp_Dir2d
from OCP.ShapeAnalysis import ShapeAnalysis_Surface
from OCP.TopAbs import TopAbs_FACE
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt


def inspect(path):
    h=runpy.run_path(str(Path(__file__).with_name('measure-double-cut-right-boundaries.py')))
    g=h['model'];faces=list(g['members'](g['read'](path),TopAbs_FACE))
    rails=[];normals={}
    for side,ids,at in [('left',[8,9],-1),('right',[42,40],0)]:
        p=np.array(json.loads(path.with_suffix(f'.corner-eight-{side}.surface.json').read_text())['controlPoints'])
        for j,idx in enumerate(ids):
            face=TopoDS.Face(faces[idx-1])
            surf=BRep_Tool.Surface_s(face)
            inv=ShapeAnalysis_Surface(surf)
            anchors=p[[0,-1],-j]
            uv=[inv.ValueOfUV(gp_Pnt(*q),1e-12) for q in anchors]
            delta=np.subtract(uv[1].Coord(),uv[0].Coord());line=Geom2d_TrimmedCurve(Geom2d_Line(uv[0],gp_Dir2d(*delta)),0.,float(np.linalg.norm(delta)))
            edge=BRepBuilderAPI_MakeEdge(line,surf).Edge()
            assert BRepLib.BuildCurve3d_s(edge,1e-9)
            common=BRepAlgoAPI_Common(edge,face);assert common.IsDone()
            total,covered=h['length'](edge),h['length'](common.Shape())
            assert total>0 and abs(total-covered)<1e-7
            u,v=uv[at].Coord()
            prop=BRepLProp_SLProps(BRepAdaptor_Surface(face),u,v,1,1e-12)
            normals[side,j]=np.array(prop.Normal().Coord())
            rails.append(dict(side=side,face=idx,uvEnds=[q.Coord() for q in uv],lengthMm=total,
                              overlapMm=covered,maxEndpointProjectionMm=max(surf.Value(*q.Coord()).Distance(gp_Pnt(*z)) for q,z in zip(uv,anchors))))
    joints=[]
    for j in range(2):
        a,b=normals['left',j],normals['right',j];cross=np.cross(a,b)
        joints.append(dict(faces=[[8,42],[9,40]][j],tangentPlaneMismatchDegrees=float(np.degrees(np.arctan2(np.linalg.norm(cross),abs(a@b)))),
                           unitIntersectionTangentX=float(abs(cross[0])/np.linalg.norm(cross))))
    return dict(rails=rails,joints=joints)

if __name__=='__main__':
    path=Path(sys.argv[1]);report=inspect(path)
    print(report);path.with_suffix('.corner-eight-support-rails.json').write_text(json.dumps(report,indent=2)+'\n')
