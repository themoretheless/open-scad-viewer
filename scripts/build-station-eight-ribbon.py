"""Continue the guide-eight section on the two underlying STEP surface charts."""
from pathlib import Path
import json
import sys
import runpy
import numpy as np
from OCP.BRep import BRep_Tool
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.ShapeAnalysis import ShapeAnalysis_Surface
from OCP.TopAbs import TopAbs_FACE
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt,gp_Pnt2d


def main(path):
    here=Path(__file__).resolve().parent
    model=runpy.run_path(str(here/'verify-double-cut-left-turn-solid.py'))
    helpers=runpy.run_path(str(here/'build-station-hermite-panels.py'))
    faces=list(model['members'](model['read'](path),TopAbs_FACE))
    section=json.loads(path.with_suffix('.corner-eight-section.json').read_text())
    center=np.array(section['poles']);params=np.array(section['parameters'])
    left=len(sys.argv)>2 and sys.argv[2]=='left'
    owner=[42,40]
    if left:
        from OCP.TopExp import TopExp
        from OCP.TopAbs import TopAbs_EDGE
        topo=runpy.run_path(str(here/'measure-double-cut-right-boundaries.py'))
        incidence=topo['EdgeFaces']()
        # Build the incidence map on the same imported shape as the face list.
        shape=model['read'](path);faces=list(model['members'](shape,TopAbs_FACE));incidence.Clear()
        TopExp.MapShapesAndAncestors_s(shape,TopAbs_EDGE,TopAbs_FACE,incidence)
        owner=[next(j for j,f in enumerate(faces,1) if j!=other and any(f.IsSame(adj) for adj in incidence.FindFromIndex(edge))) for other,edge in zip(owner,section['stepEdges'])]
    charts=[]
    for idx,c,sign in [(owner[0],0,1),(owner[1],-1,-1)]:
        face=TopoDS.Face(faces[idx-1])
        uv=ShapeAnalysis_Surface(BRep_Tool.Surface_s(face)).ValueOfUV(gp_Pnt(*center[c]),1e-10)
        charts.append((face,BRepAdaptor_Surface(face),np.array(uv.Coord()),sign*(center[c+sign]-center[c])))
    def section_at(x, drift):
        jets=[]
        states=[]
        for chart,(face,surf,uv0,reference) in enumerate(charts):
            along=reference/np.linalg.norm(reference)
            origin=np.array(surf.Value(*uv0).Coord())
            uv=uv0.copy()
            for _ in range(12):
                prop=BRepLProp_SLProps(surf,*uv,2,1e-12)
                pos=np.array(prop.Value().Coord())
                residual=np.array([x-pos[0],drift[chart]*(x-origin[0])-along@(pos-origin)])
                if np.linalg.norm(residual)<1e-13:break
                J=np.array([prop.D1U().Coord(),prop.D1V().Coord()]).T
                uv+=np.linalg.solve(np.stack([J[0],along@J]),residual)
            assert abs(pos[0]-x)<1e-12
            n=np.array(prop.Normal().Coord())
            tangent=np.cross([1.,0,0],n);tangent/=np.linalg.norm(tangent)
            if tangent@reference<0:tangent=-tangent
            J=np.array([prop.D1U().Coord(),prop.D1V().Coord()]).T
            u,v=np.linalg.lstsq(J,tangent,rcond=None)[0]
            sec=u*u*np.array(prop.D2U().Coord())+2*u*v*np.array(prop.DUV().Coord())+v*v*np.array(prop.D2V().Coord())
            planar=n.copy();planar[0]=0
            accel=planar*(n@sec)/(planar@planar)
            jets.append((pos,tangent,accel))
            states.append(BRepClass_FaceClassifier(face,gp_Pnt2d(*uv),1e-8).State().name)
        (a,v,k),(b,w,l)=jets
        span=np.linalg.norm(b-a);h,j=span*params[2:4]
        return np.array([a,a+h*v/5,a+2*h*v/5+(k*h*h+v*span*params[4])/20,
                         b-2*j*w/5+(l*j*j+w*span*params[5])/20,b-j*w/5,b]),states
    nodes=(1-np.cos(np.linspace(0,np.pi,7)))/2
    lo,hi=(.38,.4) if left else (.4,.42)
    peak_fn=runpy.run_path(str(here/'build-right-support-blends.py'))['peaks']
    weights=np.linalg.inv(helpers['basis'](6,nodes))
    def candidate(drift):
        samples=[section_at(lo+(hi-lo)*t,drift) for t in nodes]
        sections=[q for q,_ in samples];sections[-1 if left else 0]=center
        poles=(weights@np.array(sections).reshape(7,-1)).reshape(7,6,3)
        penalty=sum(10 for _,states in samples for state in states if state=='TopAbs_OUT')
        return poles,peak_fn(poles)+penalty
    from scipy.optimize import differential_evolution
    def score(drift):
        try:return candidate(drift)[1]
        except (ValueError,AssertionError,np.linalg.LinAlgError):return 1e5
    optimum=differential_evolution(score,[(-4,4)]*2,seed=9,maxiter=28,popsize=5,tol=.002)
    drift=optimum.x;poles,_=candidate(drift)
    audit=[]
    for t in np.linspace(0,1,65):
        actual,states=section_at(lo+(hi-lo)*t,drift)
        fit=np.einsum('i,ijk->jk',helpers['basis'](6,np.array([t]))[0],poles)
        audit.append(dict(xMm=lo+(hi-lo)*t,trimStates=states,controlOffsetMm=float(np.linalg.norm(fit-actual,axis=1).max())))
    s=dict(controlPoints=poles.tolist(),weights=np.ones((7,6)).tolist(),degreeU=6,degreeV=5,knotsU=[0]*7+[1]*7,knotsV=[0]*6+[1]*6)
    suffix='.corner-eight-left' if left else '.corner-eight-right'
    path.with_suffix(suffix+'.surface.json').write_text(json.dumps(s)+'\n')
    peak=runpy.run_path(str(here/'build-right-support-blends.py'))['peaks'](poles)
    report=dict(sectionDrifts=drift.tolist(),xRangeMm=[lo,hi],sampledPeakPerMm=peak,charts=owner,samples=audit)
    path.with_suffix(suffix+'.metrics.json').write_text(json.dumps(report,indent=2)+'\n')
    print(peak,max(r['controlOffsetMm'] for r in audit),audit[0],audit[-1])

if __name__=='__main__':main(Path(sys.argv[1]))
