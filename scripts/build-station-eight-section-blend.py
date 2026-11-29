"""Blend the two STEP section edges at guide eight with a quintic in their plane."""
import json
import sys
from pathlib import Path
from math import comb
import runpy
import numpy as np
from OCP.BRepAdaptor import BRepAdaptor_Curve
from OCP.TopAbs import TopAbs_EDGE,TopAbs_FACE
from OCP.TopExp import TopExp
from OCP.TopoDS import TopoDS
from OCP.gp import gp_Pnt,gp_Vec
from scipy.optimize import differential_evolution

def main(path):
    helpers=runpy.run_path(str(Path(__file__).with_name('measure-double-cut-right-boundaries.py')))
    shape=helpers['model']['read'](path)
    inc=helpers['EdgeFaces']()
    TopExp.MapShapesAndAncestors_s(shape,TopAbs_EDGE,TopAbs_FACE,inc)
    guides=json.loads(path.with_suffix('.fitted-guides.json').read_text())
    admitted={r["edge"] for r in json.loads(path.with_suffix(".retained-jets.json").read_text())[1]["edges"]}
    curves=[]
    for i,j in [(7,8),(8,9)]:
        targets=[np.array(guides[k]['poles'][-1]) for k in (i,j)]
        matches=[]
        for idx in sorted(admitted):
            c=BRepAdaptor_Curve(TopoDS.Edge(inc.FindKey(idx)))
            for a,b in [(c.FirstParameter(),c.LastParameter()),(c.LastParameter(),c.FirstParameter())]:
                if max(np.linalg.norm(np.array(c.Value(t).Coord())-p) for t,p in zip((a,b),targets))<1e-6:
                    matches.append((idx,c,a,b))
        match,=matches
        curves.append(match)
    def jet(side,fraction):
        _,curve,a,b=curves[side]
        point,v,acc=gp_Pnt(),gp_Vec(),gp_Vec()
        curve.D2(a+(b-a)*fraction,point,v,acc)
        tangent=np.array(v.Coord())*np.sign(b-a);speed=np.linalg.norm(tangent)
        tangent/=speed
        second=np.array(acc.Coord());second=(second-tangent*(tangent@second))/speed**2
        return np.array(point.Coord()),tangent,second
    def net(x):
        a,v,k=jet(0,1-x[0]);b,w,l=jet(1,x[1])
        span=np.linalg.norm(b-a);vlen,wlen=span*x[2:4]
        return np.array([a,a+v*vlen/5,a+2*v*vlen/5+(k*vlen*vlen+v*span*x[4])/20,
                         b-2*w*wlen/5+(l*wlen*wlen+w*span*x[5])/20,b-w*wlen/5,b])
    def basis(n,t):return np.stack([comb(n,i)*t**i*(1-t)**(n-i) for i in range(n+1)],axis=1)
    def peak(p,b4,b3):
        v=b4@(5*np.diff(p,axis=0));a=b3@(20*np.diff(p,n=2,axis=0))
        return np.max(np.linalg.norm(np.cross(v,a),axis=1)/np.linalg.norm(v,axis=1)**3)
    t=np.linspace(0,1,65);b4,b3=basis(4,t),basis(3,t)
    r=differential_evolution(lambda x:peak(net(x),b4,b3),[(.05,.95),(.1,.95),(.35,2),(.35,2),(-3,3),(-3,3)],maxiter=60,popsize=8,seed=8)
    p=net(r.x);t=np.linspace(0,1,1025);v,w=jet(0,1)[1],jet(1,0)[1]
    report=dict(stepEdges=[c[0] for c in curves],initialAngleDeg=np.degrees(np.arctan2(np.linalg.norm(np.cross(v,w)),v@w)),parameters=r.x.tolist(),poles=p.tolist(),sampledSpaceCurvaturePerMm=peak(p,basis(4,t),basis(3,t)))
    path.with_suffix('.corner-eight-section.json').write_text(json.dumps(report,indent=2)+'\n')
    print(report)

if __name__=='__main__':main(Path(sys.argv[1]))
