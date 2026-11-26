"""Compare tangent planes and signed shape operators on both sides of STEP seams."""
from pathlib import Path
import runpy
import json
import sys
import numpy as np
from OCP.BRepAdaptor import BRepAdaptor_Curve2d,BRepAdaptor_Surface
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.TopAbs import TopAbs_FACE,TopAbs_EDGE
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS


def inspect(path):
    h=runpy.run_path(str(Path(__file__).with_name('measure-double-cut-right-boundaries.py')))
    shell=h['model']['read'](path)
    incidence=h['EdgeFaces']()
    TopExp.MapShapesAndAncestors_s(shell,TopAbs_EDGE,TopAbs_FACE,incidence)
    rows=[]
    for i in range(1,incidence.Extent()+1):
        faces=list(incidence.FindFromIndex(i))
        if len(faces)!=2:continue
        edge=TopoDS.Edge(incidence.FindKey(i))
        charts=[(BRepAdaptor_Surface(TopoDS.Face(f)),BRepAdaptor_Curve2d(edge,TopoDS.Face(f))) for f in faces]
        samples=[]
        for t in np.linspace(0,1,129):
            jets=[]
            for s,c in charts:
                uv=c.Value((1-t)*c.FirstParameter()+t*c.LastParameter())
                p=BRepLProp_SLProps(s,uv.X(),uv.Y(),2,1e-12)
                n=np.array(p.Normal().Coord())
                inv=np.linalg.pinv(np.array([p.D1U().Coord(),p.D1V().Coord()]).T)
                b=np.array([[n@p.D2U().Coord(),n@p.DUV().Coord()],[n@p.DUV().Coord(),n@p.D2V().Coord()]])
                jets.append((np.array(p.Value().Coord()),n,inv.T@b@inv))
            (a,n,S),(b,m,T)=jets
            samples.append([np.linalg.norm(a-b),np.degrees(np.arctan2(np.linalg.norm(np.cross(n,m)),abs(n@m))),np.linalg.norm(S-np.sign(n@m)*T,ord=2)])
        gap,angle,bend=np.max(samples,axis=0)
        rows.append(dict(edge=i,samples=129,positionMm=gap,tangentPlaneDegrees=angle,shapeOperatorDifferencePerMm=bend))
    return rows


if __name__=='__main__':
    path=Path(sys.argv[1]);rows=inspect(path)
    path.with_suffix('.seam-jets.json').write_text(json.dumps(rows,indent=2)+'\n')
    print(rows)
