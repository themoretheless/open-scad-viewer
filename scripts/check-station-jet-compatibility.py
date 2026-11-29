"""Measure retained-face curvature and common section-crossing jets at trim vertices."""
import json
from pathlib import Path
import runpy
import sys
import numpy as np
from OCP.BRepAdaptor import BRepAdaptor_Curve, BRepAdaptor_Curve2d, BRepAdaptor_Surface
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE, TopAbs_VERTEX
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS
from OCP.BRep import BRep_Tool
from OCP.gp import gp_Pnt, gp_Vec

helpers=runpy.run_path(str(Path(__file__).with_name('measure-double-cut-right-boundaries.py')))
members=helpers['model']['members']


def retained_edge_jet(incidence,faces,ids,xyz,outward):
    if ids[0]==ids[1]:
        return None
    for i in range(1,incidence.Extent()+1):
        adjacent=list(incidence.FindFromIndex(i))
        if not all(any(f.IsSame(faces[j-1]) for f in adjacent) for j in ids):
            continue
        edge=TopoDS.Edge(incidence.FindKey(i))
        if not any(BRep_Tool.Pnt_s(TopoDS.Vertex(v)).Coord()==xyz for v in members(edge,TopAbs_VERTEX)):
            continue
        curve=BRepAdaptor_Curve(edge)
        ends=[curve.FirstParameter(),curve.LastParameter()]
        if outward*(curve.Value(sum(ends)/2).X()-xyz[0])<=1e-8:
            continue
        t=min(ends,key=lambda u:curve.Value(u).Distance(gp_Pnt(*xyz)))
        point,first,second=gp_Pnt(),gp_Vec(),gp_Vec()
        curve.D2(t,point,first,second)
        tangent,acc=np.array(first.Coord()),np.array(second.Coord())
        if abs(tangent[0])<1e-9*np.linalg.norm(tangent):
            continue
        velocity=tangent/tangent[0]
        return i,velocity,(acc-velocity*acc[0])/tangent[0]**2
    return None


def inspect(path,use_edges=False):
    body=helpers['model']['read'](path)
    faces=list(members(body,TopAbs_FACE))
    incidence=helpers['EdgeFaces']()
    TopExp.MapShapesAndAncestors_s(body,TopAbs_EDGE,TopAbs_FACE,incidence)
    results=[]
    for x,outward in [(.29,-1),(.4,1)]:
        vertices={}
        rows=[]
        for i in range(1,incidence.Extent()+1):
            edge=TopoDS.Edge(incidence.FindKey(i))
            curve=BRepAdaptor_Curve(edge)
            ts=np.linspace(curve.FirstParameter(),curve.LastParameter(),65)
            if any(abs(curve.Value(t).X()-x)>1e-7 for t in ts[::8]):
                continue
            outer_candidates=[f for f in incidence.FindFromIndex(i) if any(
                outward*(BRep_Tool.Pnt_s(TopoDS.Vertex(v)).X()-x)>1e-6
                for v in members(f,TopAbs_VERTEX))]
            if not outer_candidates:
                for f in incidence.FindFromIndex(i):
                    for e in members(f,TopAbs_EDGE):
                        c=BRepAdaptor_Curve(TopoDS.Edge(e))
                        if outward*(c.Value((c.FirstParameter()+c.LastParameter())/2).X()-x)>1e-6:
                            outer_candidates.append(f)
                            break
            outer,=outer_candidates
            face=TopoDS.Face(outer)
            index=next(j for j,f in enumerate(faces,1) if f.IsSame(face))
            surf=BRepAdaptor_Surface(face)
            uvcurve=BRepAdaptor_Curve2d(edge,face)
            worst=0
            for k,t in enumerate(ts):
                uv=uvcurve.Value(t)
                props=BRepLProp_SLProps(surf,uv.X(),uv.Y(),2,1e-12)
                assert props.IsCurvatureDefined()
                curvature=max(abs(props.MaxCurvature()),abs(props.MinCurvature()))
                if curvature>worst or k==0:
                    worst=curvature
                    point=curve.Value(t).Coord()
                if k in (0,len(ts)-1):
                    vertex=min(members(edge,TopAbs_VERTEX),key=lambda v: BRep_Tool.Pnt_s(TopoDS.Vertex(v)).Distance(curve.Value(t)))
                    key=BRep_Tool.Pnt_s(TopoDS.Vertex(vertex)).Coord()
                    vertices.setdefault(key,[]).append((index,props))
            rows.append(dict(edge=i,retainedFace=index,maxSampleCurvaturePerMm=worst,witnessMm=point))
        joints=[]
        for xyz,ends in vertices.items():
            assert len(ends)==2,(xyz,len(ends))
            normals=np.array([p.Normal().Coord() for _,p in ends])
            v_yz=np.linalg.lstsq(normals[:,1:],-normals[:,0],rcond=1e-8)[0]
            v=np.r_[1.,v_yz]
            edge_jet=retained_edge_jet(incidence,faces,[i for i,_ in ends],xyz,outward) if use_edges else None
            if edge_jet is not None:
                v=edge_jet[1]
            rhs=[]
            for _,p in ends:
                jac=np.array([p.D1U().Coord(),p.D1V().Coord()]).T
                du,dv=np.linalg.lstsq(jac,v,rcond=None)[0]
                second=du**2*np.array(p.D2U().Coord())+2*du*dv*np.array(p.DUV().Coord())+dv**2*np.array(p.D2V().Coord())
                rhs.append(np.dot(p.Normal().Coord(),second))
            a=np.linalg.lstsq(normals[:,1:],rhs,rcond=1e-8)[0]
            if edge_jet is not None:
                a=edge_jet[2][1:]
            free_jet=None
            if ends[0][0]==ends[1][0]:
                prop=ends[0][1]
                jac=np.array([prop.D1U().Coord(),prop.D1V().Coord()]).T
                n=normals[0]
                second=np.array([[n@prop.D2U().Coord(),n@prop.DUV().Coord()],[n@prop.DUV().Coord(),n@prop.D2V().Coord()]])
                inverse=np.linalg.pinv(jac)
                free_jet=dict(normal=n.tolist(),secondForm=(inverse.T@second@inverse).tolist())
            joints.append(dict(freeJet=free_jet,retainedEdge=edge_jet[0] if edge_jet else None,xyzMm=xyz,faces=[i for i,_ in ends],crossingVelocity=v.tolist(),
                               crossingAcceleration=[0.,*a],tangentResidual=float(max(abs(normals@v))),
                               secondOrderResidual=float(max(abs(normals[:,1:]@a-rhs)))))
        results.append(dict(xMm=x,edges=rows,vertices=joints))
    return results

if __name__=='__main__':
    path=Path(sys.argv[1]);use_edges="--edge-jets" in sys.argv[2:];rows=inspect(path,use_edges)
    path.with_suffix('.edge-jets.json' if use_edges else '.retained-jets.json').write_text(json.dumps(rows,indent=2)+'\n')
    for r in rows:
        print(r['xMm'],len(r['edges']),max(e['maxSampleCurvaturePerMm'] for e in r['edges']),
              max(v['tangentResidual'] for v in r['vertices']),max(v['secondOrderResidual'] for v in r['vertices']))
