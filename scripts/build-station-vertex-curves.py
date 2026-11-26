"""Match crossing jets through the actual longitudinal edges of the candidate loft."""
import json
import runpy
import sys
from pathlib import Path
from math import comb
import numpy as np
from OCP.BRep import BRep_Tool
from OCP.TopAbs import TopAbs_EDGE, TopAbs_VERTEX
from OCP.TopoDS import TopoDS

model=runpy.run_path(str(Path(__file__).with_name('verify-double-cut-left-turn-solid.py')))
path=Path(sys.argv[1])
edge_jets='--edge-jets' in sys.argv[2:]
sections=json.loads(path.with_suffix('.edge-jets.json' if edge_jets else '.retained-jets.json').read_text())
ends=[{tuple(v['xyzMm']):v for v in row['vertices']} for row in sections]
span=sections[1]['xMm']-sections[0]['xMm']
curves={}
for edge in model['members'](model['read'](path),TopAbs_EDGE):
    pts=sorted(BRep_Tool.Pnt_s(TopoDS.Vertex(v)).Coord() for v in model['members'](edge,TopAbs_VERTEX))
    if len(pts)!=2 or pts[0] not in ends[0] or pts[1] not in ends[1] or pts[0] in curves:
        continue
    left,right=[ends[i][p] for i,p in enumerate(pts)]
    a,b=np.array(pts)
    v,w=[span*np.array(r['crossingVelocity']) for r in (left,right)]
    c,e=[span**2*np.array(r['crossingAcceleration']) for r in (left,right)]
    poles=np.array([a,a+v/5,a+2*v/5+c/20,b-2*w/5+e/20,b-w/5,b])
    t=np.linspace(0,1,257)
    def evaluate(net):
        n=len(net)-1
        return np.array([comb(n,j)*t**j*(1-t)**(n-j) for j in range(n+1)]).T@net
    dp=5*np.diff(poles,axis=0)
    tangent=evaluate(dp)
    k=np.linalg.norm(np.cross(tangent,evaluate(4*np.diff(dp,axis=0))),axis=1)/np.linalg.norm(tangent,axis=1)**3
    curves[pts[0]]=dict(poles=poles.tolist(),leftFaces=left['faces'],rightFaces=right['faces'],
                         sampledSpaceCurveCurvaturePerMm=float(max(k)))
assert len(curves)==len(ends[0])==len(ends[1])
assert len({tuple(row['poles'][-1]) for row in curves.values()})==len(ends[1])
path.with_suffix('.edge-guides.json' if edge_jets else '.hermite-guides.json').write_text(json.dumps(list(curves.values()),indent=2)+'\n')
print(len(curves),max(row['sampledSpaceCurveCurvaturePerMm'] for row in curves.values()))
