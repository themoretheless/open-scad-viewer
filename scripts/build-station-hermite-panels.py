"""Fit station panels through retained section curves and their transverse jets."""
import json
from math import comb
from pathlib import Path
import runpy
import sys

import numpy as np
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Curve2d, BRepAdaptor_Surface
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_VERTEX
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS

here=Path(__file__).resolve().parent
helpers=runpy.run_path(str(here/'measure-double-cut-right-boundaries.py'))
peaks=runpy.run_path(str(here/'build-right-support-blends.py'))['peaks']


def basis(n,t):
    return np.array([comb(n,i)*t**i*(1-t)**(n-i) for i in range(n+1)]).T


def main(path):
    g=helpers['model']
    shape=g['read'](path)
    guides=np.array([r['poles'] for r in json.loads(path.with_suffix('.fitted-guides.json').read_text())])
    reports=json.loads(path.with_suffix('.retained-jets.json').read_text())
    faces=list(g['members'](shape,TopAbs_FACE))
    incidence=helpers['EdgeFaces']()
    TopExp.MapShapesAndAncestors_s(shape,TopAbs_EDGE,TopAbs_FACE,incidence)
    degree=10
    nodes=(1-np.cos(np.linspace(0,np.pi,degree+1)))/2
    span=reports[1]['xMm']-reports[0]['xMm']
    panels={}
    for end,report in enumerate(reports):
        idx=0 if end==0 else -1
        direction=1 if end==0 else -1
        for row in report['edges']:
            edge=TopoDS.Edge(incidence.FindKey(row['edge']))
            face=TopoDS.Face(faces[row['retainedFace']-1])
            curve=BRepAdaptor_Curve(edge)
            uvcurve=BRepAdaptor_Curve2d(edge,face)
            surf=BRepAdaptor_Surface(face)
            parameters=[curve.FirstParameter(),curve.LastParameter()]
            ids=[]
            for t in parameters:
                point=curve.Value(t)
                vertex=min(g['members'](edge,TopAbs_VERTEX),key=lambda v:BRep_Tool.Pnt_s(TopoDS.Vertex(v)).Distance(point))
                xyz=BRep_Tool.Pnt_s(TopoDS.Vertex(vertex)).Coord()
                i,=np.where((guides[:,idx]==xyz).all(axis=1))[0]
                ids.append(int(i))
            if ids[0]>ids[1]:
                ids.reverse()
                parameters.reverse()
            ends=guides[ids]
            velocities=5*direction*(ends[:,idx+direction]-ends[:,idx])/span
            accelerations=20*(ends[:,idx+2*direction]-2*ends[:,idx+direction]+ends[:,idx])/span**2
            samples=[]
            for w in nodes:
                t=(1-w)*parameters[0]+w*parameters[1]
                uv=uvcurve.Value(t)
                prop=BRepLProp_SLProps(surf,uv.X(),uv.Y(),2,1e-12)
                n=np.array(prop.Normal().Coord())
                v=(1-w)*velocities[0]+w*velocities[1]
                v[1:]-=n[1:]*(n@v)/(n[1:]@n[1:])
                jac=np.array([prop.D1U().Coord(),prop.D1V().Coord()]).T
                du,dv=np.linalg.lstsq(jac,v,rcond=None)[0]
                second=du**2*np.array(prop.D2U().Coord())+2*du*dv*np.array(prop.DUV().Coord())+dv**2*np.array(prop.D2V().Coord())
                a=(1-w)*accelerations[0]+w*accelerations[1]
                a[1:]+=n[1:]*(n@(second-a))/(n[1:]@n[1:])
                pos=np.array(curve.Value(t).Coord())
                samples.append([pos,pos+direction*span*v/5,pos+2*direction*span*v/5+span**2*a/20])
            controls=np.linalg.solve(basis(degree,nodes),np.array(samples).reshape(degree+1,9)).reshape(degree+1,3,3).transpose(1,0,2)
            net=panels.setdefault(tuple(ids),np.full((6,degree+1,3),np.nan))
            if end==0:net[:3]=controls
            if end==1:net[3:]=controls[::-1]
    assert len(panels)==len(guides)
    rows=[]
    for ids,net in panels.items():
        assert np.isfinite(net).all()
        net[:,0]=guides[ids[0]]
        net[:,-1]=guides[ids[1]]
        rows.append(dict(guides=ids,sampledPrincipalCurvaturePerMm=peaks(net),controlPoints=net.tolist()))
    path.with_suffix('.hermite-panels.json').write_text(json.dumps(rows)+'\n')
    print([(r['guides'],round(r['sampledPrincipalCurvaturePerMm'],2)) for r in rows])

if __name__=='__main__':
    main(Path(sys.argv[1]))
