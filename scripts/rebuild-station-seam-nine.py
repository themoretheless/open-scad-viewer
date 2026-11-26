"""Transfer a shared seam jet with a varying transverse parameter scale."""
import json
from math import comb
from pathlib import Path
import runpy
import sys
import numpy as np

here=Path(__file__).resolve().parent
peaks=runpy.run_path(str(here/'build-right-support-blends.py'))['peaks']
basis=runpy.run_path(str(here/'build-station-hermite-panels.py'))['basis']


def multiply(net,scale):
    m,n=len(net)-1,len(scale)-1
    return np.array([sum(comb(m,i)*comb(n,k-i)*net[i]*scale[k-i]
                         for i in range(max(0,k-n),min(m,k)+1))/comb(m+n,k)
                     for k in range(m+n+1)])


def join(left,right):
    da=left[:,-1]-left[:,-2]
    db=right[:,1]-right[:,0]
    aa=left[:,-1]-2*left[:,-2]+left[:,-3]
    bb=right[:,2]-2*right[:,1]+right[:,0]
    scale=np.array([db[i]@da[i]/(da[i]@da[i]) for i in (0,-1)])
    second=np.array([(bb[i]-s*s*aa[i])@da[i]/(da[i]@da[i]) for i,s in zip((0,-1),scale)])
    assert min(scale)>0
    new=multiply(right,[1,1,1])
    tangent=multiply(multiply(da,scale),[1,1])
    acc=multiply(multiply(aa,scale),scale)+multiply(multiply(da,second),[1,1])
    new[:,1]=new[:,0]+tangent
    new[:,2]=new[:,0]+2*tangent+acc
    return left,new,scale,second


def main(path):
    panels={tuple(r['guides']):np.array(r['controlPoints']) for r in json.loads(path.read_text())}
    originals=[panels[8,9],panels[9,10]]
    best=None
    for k in np.linspace(0,1,31):
        candidates=[]
        for p in originals:
            ruled=np.array([(1-t)*p[0]+t*p[-1] for t in np.linspace(0,1,len(p))])
            candidates.append((1-k)*ruled+k*p)
        left,right,scale,second=join(*candidates)
        values=[peaks(left),peaks(right)]
        if best is None or max(values)<max(best[0]):
            best=values,k,[left,right],scale,second
    values,k,nets,scale,second=best
    summary=dict(transverseScale=scale.tolist(),transverseSecondDifferenceFactor=second.tolist(),
                 originalInteriorFraction=k,panels=[])
    for p,q,value in zip(originals,nets,values):
        delta=q[[0,-1]]-p[[0,-1]]
        summary['panels'].append(dict(controlPoints=q.tolist(),samplePeakPerMm=value,
                                     endContourBoundMm=float(np.linalg.norm(delta,axis=2).max())))
    path.with_suffix('.joint-nine.json').write_text(json.dumps(summary)+'\n')
    print(values,k,[r['endContourBoundMm'] for r in summary['panels']])

if __name__=='__main__':
    main(Path(sys.argv[1]))
