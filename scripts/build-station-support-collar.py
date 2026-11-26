"""Construct a finite-width Hermite patch across the retained support junction."""
import json
import sys
import runpy
from pathlib import Path
import numpy as np
from scipy.optimize import differential_evolution
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepClass import BRepClass_FaceClassifier
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.TopAbs import TopAbs_FACE
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt2d


def main(path):
    here=Path(__file__).resolve().parent
    model=runpy.run_path(str(here/'verify-double-cut-left-turn-solid.py'))
    basis=runpy.run_path(str(here/'build-station-hermite-panels.py'))['basis']
    peak=runpy.run_path(str(here/'build-right-support-blends.py'))['peaks']
    faces=list(model['members'](model['read'](path),TopAbs_FACE))
    rails=json.loads(path.with_suffix('.corner-eight-support-rails.json').read_text())['rails']
    width_mm=float(sys.argv[4]) if len(sys.argv)>4 else .002
    charts=[]
    for side in ('left','right'):
        rail,=[r for r in rails if r['face']==(9 if side=='left' else 40)]
        face=TopoDS.Face(faces[rail['face']-1])
        surf=BRepAdaptor_Surface(face)
        uv=np.array(rail['uvEnds'])
        start=uv[int(side=='right')].copy()
        step=uv[1]-uv[0]
        if len(sys.argv)>2:
            start+=float(sys.argv[2 if side=="left" else 3])*step
        prop=BRepLProp_SLProps(surf,*start,2,1e-12)
        J=np.array([prop.D1U().Coord(),prop.D1V().Coord()]).T
        width=np.array([-J[0,1],J[0,0]])
        width/=np.linalg.norm(J@width)
        if (J@width)[1]<0:width=-width
        shifts=sorted(np.linspace(-.05,.05,201),key=abs)
        for shift in shifts:
            center=start+shift*width
            if all(BRepClass_FaceClassifier(face,gp_Pnt2d(*(center+t*width_mm*width)),1e-8).State().name=='TopAbs_IN' for t in np.linspace(-.5,.5,17)):
                start=center
                break
        charts.append((surf,face,start,step,width))
    def jets(chart,t):
        surf,face,start,step,width=chart
        uv=start+(t-.5)*width_mm*width
        prop=BRepLProp_SLProps(surf,*uv,2,1e-12)
        tangent=step[0]*np.array(prop.D1U().Coord())+step[1]*np.array(prop.D1V().Coord())
        acc=step[0]**2*np.array(prop.D2U().Coord())+2*np.prod(step)*np.array(prop.DUV().Coord())+step[1]**2*np.array(prop.D2V().Coord())
        assert BRepClass_FaceClassifier(face,gp_Pnt2d(*uv),1e-8).State().name=='TopAbs_IN'
        return np.array(prop.Value().Coord()),tangent,acc
    nodes=(1-np.cos(np.linspace(0,np.pi,7)))/2
    samples=[np.array([jets(c,t) for t in nodes]) for c in charts]
    inv=np.linalg.inv(basis(6,nodes))
    (a,v,k),(b,w,l)=[np.einsum('ij,jkl->kil',inv,s) for s in samples]
    def net(params):
        h,j,f,g=params
        return np.array([a,a+h*v/5,a+2*h*v/5+(h*h*k+f*v)/20,b-2*j*w/5+(j*j*l+g*w)/20,b-j*w/5,b])
    res=differential_evolution(lambda p:peak(net(p)),[(.3,4),(.3,4),(-6,6),(-6,6)],seed=18,maxiter=38,popsize=6)
    p=net(res.x)
    data=dict(controlPoints=p.tolist(),degreeU=5,degreeV=6,knotsU=[0]*6+[1]*6,knotsV=[0]*7+[1]*7,weights=np.ones((6,7)).tolist())
    path.with_suffix('.support-9-40.surface.json').write_text(json.dumps(data)+'\n')
    errors=[]
    for c,s in zip(charts,samples):
        coeff=np.einsum('ij,jkl->ikl',inv,s)
        errors.append(np.max([np.linalg.norm(np.einsum('i,ijk->jk',basis(6,np.array([t]))[0],coeff)-jets(c,t),axis=1) for t in np.linspace(0,1,129)],axis=0).tolist())
    report=dict(faces=[9,40],sectionWidthMm=width_mm,railUvStarts=[c[2].tolist() for c in charts],railUvDirections=[(width_mm*c[4]).tolist() for c in charts],samplePeakPerMm=res.fun,jetFitSampleBounds=errors,parameters=res.x.tolist())
    path.with_suffix('.support-9-40.metrics.json').write_text(json.dumps(report,indent=2)+'\n')
    print(report)

if __name__=='__main__':main(Path(sys.argv[1]))
