"""Construct quintic Hermite continuations to the two analytic support surfaces."""
import json
from math import comb
from pathlib import Path
import sys
import numpy as np


def multiply(a,b):
    m,n=len(a)-1,len(b)-1
    return np.array([sum(comb(m,i)*comb(n,k-i)*a[i]*b[k-i] for i in range(max(0,k-n),min(k,m)+1))/comb(m+n,k) for k in range(m+n+1)])


def build(p,side,width):
    start=p[:,0]
    velocity=-width*10*(p[:,1]-start)
    acceleration=width**2*90*(p[:,2]-2*p[:,1]+start)
    end=start+velocity
    # First and second derivatives of z=x²/4, or y=0, at the target.
    lift=lambda row: np.column_stack([multiply(col,np.ones(len(p))) for col in row.T])
    target,first,second=lift(end),lift(velocity),np.zeros_like(lift(velocity))
    if side==0:
        x,dx=end[:,0],velocity[:,0]
        target[:,2]=multiply(x,x)/4
        first[:,2]=multiply(x,dx)/2
        second[:,2]=multiply(dx,dx)/2
    else:
        target[:,1]=first[:,1]=0
    return np.stack([lift(start),lift(start+velocity/5),
                     lift(start+2*velocity/5+acceleration/20),
                     target-2*first/5+second/20,target-first/5,target],axis=1)


def peaks(p):
    t=np.linspace(0,1,65)
    def jet(i,j):
        q=p
        for axis,k in enumerate((i,j)):
            for _ in range(k): q=np.diff(q,axis=axis)*(q.shape[axis]-1)
        def basis(n):return np.array([comb(n,k)*t**k*(1-t)**(n-k) for k in range(n+1)]).T
        return np.einsum('au,uvk,bv->abk',basis(len(q)-1),q,basis(q.shape[1]-1),optimize=True)
    u,v,a,b,c=[jet(i,j) for i,j in [(1,0),(0,1),(2,0),(1,1),(0,2)]]
    dot=lambda x,y:(x*y).sum(axis=-1)
    normal=np.cross(u,v);area=np.linalg.norm(normal,axis=-1)
    if area.min()<1e-12:return float('inf')
    normal/=area[:,:,None]
    L,M,N=(dot(normal,x) for x in [a,b,c])
    h=(dot(u,u)*N+dot(v,v)*L-2*dot(u,v)*M)/(2*area**2)
    return float(np.max(abs(h)+np.sqrt(np.maximum(0,h*h-(L*N-M*M)/area**2))))


if __name__=='__main__':
    d=Path(sys.argv[1]);report=[]
    for side in (0,1):
        template=json.loads((d/f'right-tangent-{side}.surface.json').read_text())
        p=np.array(template['controlPoints'])
        trials=[]
        for width in np.geomspace(.06,1.2,32):
            net=build(p,side,width)
            trials.append((peaks(net),float(width)))
        peak,width=min(trials)
        net=build(p,side,width)
        data=dict(controlPoints=net.tolist(),weights=np.ones(net.shape[:2]).tolist(),
                  degreeU=16,degreeV=5,knotsU=[0]*17+[1]*17,knotsV=[0]*6+[1]*6)
        (d/f'right-support-trial-{side}.surface.json').write_text(json.dumps(data)+'\n')
        report.append(dict(side=side,width=width,sampledMaximumPerMm=peak,grid=[65,65]))
    print(report)
    (d/'right-support-trials.json').write_text(json.dumps(report,indent=2)+'\n')
