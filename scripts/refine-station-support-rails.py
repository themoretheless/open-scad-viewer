"""Refit the collar contact jets in a higher-degree Bernstein basis."""
import json
from math import comb
from pathlib import Path
import runpy
import sys
import numpy as np
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.BRepLProp import BRepLProp_SLProps
from OCP.TopAbs import TopAbs_FACE
from OCP.TopoDS import TopoDS


def main(path,dest,degree=12):
    here=Path(__file__).resolve().parent
    model=runpy.run_path(str(here/'verify-double-cut-left-turn-solid.py'))
    faces=list(model['members'](model['read'](path),TopAbs_FACE))
    rails=json.loads(path.with_suffix('.corner-eight-support-rails.json').read_text())['rails']
    metrics=json.loads(path.with_suffix('.support-9-40.metrics.json').read_text())
    surface=json.loads(path.with_suffix('.support-9-40-fitted.surface.json').read_text())
    net=np.array(surface['controlPoints'])
    while net.shape[1]<=degree:
        n=net.shape[1]
        net=np.stack([net[:,0],*[(i*net[:,i-1]+(n-i)*net[:,i])/n for i in range(1,n)],net[:,-1]],axis=1)
    nodes=(1-np.cos(np.linspace(0,np.pi,degree+1)))/2
    basis=np.column_stack([comb(degree,i)*nodes**i*(1-nodes)**(degree-i) for i in range(degree+1)])
    for side,idx in enumerate(metrics['faces']):
        rail,=[r for r in rails if r['face']==idx]
        along=np.diff(rail['uvEnds'],axis=0)[0]
        surf=BRepAdaptor_Surface(TopoDS.Face(faces[idx-1]))
        uv=np.array(metrics['railUvStarts'][side])
        delta=np.array(metrics['railUvDirections'][side])
        h=metrics['parameters'][side];f=metrics['parameters'][side+2]
        n=surface['degreeU'];samples=[]
        for t in nodes:
            p=BRepLProp_SLProps(surf,*(uv+(t-.5)*delta),2,1e-12)
            a=np.array(p.Value().Coord())
            v=along[0]*np.array(p.D1U().Coord())+along[1]*np.array(p.D1V().Coord())
            k=along[0]**2*np.array(p.D2U().Coord())+2*np.prod(along)*np.array(p.DUV().Coord())+along[1]**2*np.array(p.D2V().Coord())
            step=(1-2*side)*h*v/n
            samples.append([a,a+step,a+2*step+(h*h*k+f*v)/(n*(n-1))])
        controls=np.linalg.solve(basis,np.array(samples).reshape(degree+1,-1)).reshape(degree+1,3,3).transpose(1,0,2)
        if side==0:net[:3]=controls
        else:net[-3:]=controls[::-1]
    dest.mkdir(exist_ok=True)
    trial=dest/path.name
    import shutil
    shutil.copyfile(path,trial)
    trial.with_suffix('.support-9-40.metrics.json').write_text(json.dumps(metrics)+'\n')
    surface.update(controlPoints=net.tolist(),weights=np.ones(net.shape[:2]).tolist(),degreeV=degree,knotsV=[0]*(degree+1)+[1]*(degree+1))
    trial.with_suffix('.support-9-40-fitted.surface.json').write_text(json.dumps(surface)+'\n')

if __name__=='__main__':
    main(Path(sys.argv[1]),Path(sys.argv[2]))
