"""Fit free tangential derivatives at section subdivisions on one retained face."""
import json
from pathlib import Path
import sys
from math import comb
import numpy as np
from scipy.optimize import minimize
from scipy.special import logsumexp


def basis(n,t):
    return np.column_stack([comb(n,i)*t**i*(1-t)**(n-i) for i in range(n+1)])


def curvature(p,b4,b3):
    tangent=b4@(5*np.diff(p,axis=0))
    acceleration=b3@(20*np.diff(p,n=2,axis=0))
    return np.linalg.norm(np.cross(tangent,acceleration),axis=1)/np.linalg.norm(tangent,axis=1)**3


def fit(path):
    guides=json.loads(path.with_suffix('.edge-guides.json').read_text())
    jets={tuple(v['xyzMm']):v for r in json.loads(path.with_suffix('.edge-jets.json').read_text()) for v in r['vertices']}
    t=np.linspace(0,1,101)
    b4,b3=basis(4,t),basis(3,t)
    for guide in guides:
        p=np.array(guide['poles'])
        choices=[(idx,jets[tuple(p[idx])]) for idx in (0,-1) if jets[tuple(p[idx])]['freeJet']]
        if not choices:continue
        span=p[-1,0]-p[0,0]
        def controls(params):
            q=p.copy()
            for (idx,jet),(dv,da) in zip(choices,params.reshape(-1,2)):
                n=np.array(jet['freeJet']['normal'])
                drift=np.cross([1,0,0],n);drift/=np.linalg.norm(drift)
                v=np.array(jet['crossingVelocity'])+dv*drift
                rhs=v@jet['freeJet']['secondForm']@v
                a=np.r_[0,n[1:]*rhs/(n[1:]@n[1:])]+da*drift
                step=1 if idx==0 else -1
                q[idx+step]=p[idx]+step*span*v/5
                q[idx+2*step]=p[idx]+2*step*span*v/5+span**2*a/20
            return q
        def loss(x):return logsumexp(curvature(controls(x),b4,b3)*3)/3
        result=minimize(loss,np.zeros(2*len(choices)),method='L-BFGS-B',bounds=[(-8,8),(-200,200)]*len(choices))
        q=controls(result.x)
        t=np.linspace(0,1,1025)
        if max(curvature(q,basis(4,t),basis(3,t)))<max(curvature(p,basis(4,t),basis(3,t))):
            guide['poles']=q.tolist()
    t=np.linspace(0,1,1025)
    for guide in guides:
        guide['sampledSpaceCurveCurvaturePerMm']=float(max(curvature(np.array(guide['poles']),basis(4,t),basis(3,t))))
    path.with_suffix('.fitted-guides.json').write_text(json.dumps(guides,indent=2)+'\n')
    print(max(g['sampledSpaceCurveCurvaturePerMm'] for g in guides))

if __name__=='__main__':
    fit(Path(sys.argv[1]))
