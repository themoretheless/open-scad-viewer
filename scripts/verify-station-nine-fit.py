"""Check full curvature fields, fixed outer rails and the varying G2 seam relation."""
import json
from pathlib import Path
import runpy
import sys
from fractions import Fraction
import numpy as np

here=Path(__file__).resolve().parent
certify=runpy.run_path(str(here/'verify-bezier-curvature-exact.py'))['certify']
multiply=runpy.run_path(str(here/'rebuild-station-seam-nine.py'))['multiply']
d=Path(sys.argv[1])
trial=json.loads((d/'right-station-nine-interior-fit.json').read_text())
previous=json.loads((d/'right-station-sewn.hermite-panels.joint-nine.json').read_text())
panels=[]
certificates=[]
for side,(r,old) in enumerate(zip(trial['panels'],previous['panels'])):
    p=np.array(r['controlPoints']);ref=np.array(old['controlPoints'])
    assert np.array_equal(p[[0,-1]],ref[[0,-1]]) and np.array_equal(p[:,[0,-1][side]],ref[:,[0,-1][side]])
    a,b=p.shape[:2]
    certificates.append(certify(dict(controlPoints=p.tolist(),degreeU=a-1,degreeV=b-1,weights=np.ones((a,b)).tolist(),
                                     knotsU=[0]*a+[1]*a,knotsV=[0]*b+[1]*b),10))
    panels.append(np.vectorize(Fraction)(p))
left,right=panels
scale=list(map(Fraction,trial['transverseScale']))
second=list(map(Fraction,trial['transverseSecondDifferenceFactor']))
jet=left[:,-1]-left[:,-2]
jet2=left[:,-1]-2*left[:,-2]+left[:,-3]
# Use exact rational Bernstein multiplication, including binomial denominators.
from math import comb
def product(net,coeff):
    m,n=len(net)-1,len(coeff)-1
    return np.array([sum(net[i]*coeff[k-i]*Fraction(comb(m,i)*comb(n,k-i),comb(m+n,k))
                         for i in range(max(0,k-n),min(m,k)+1)) for k in range(m+n+1)])
res=[right[:,0]-product(left[:,-1],[1,1,1]),
     10*(right[:,1]-right[:,0]-product(product(jet,scale),[1,1])),
     90*(right[:,2]-2*right[:,1]+right[:,0]-product(product(jet2,scale),scale)-product(product(jet,second),[1,1]))]
bounds=[float(max(abs(v).flat)) for v in res];assert min(scale)>0 and max(bounds)<1e-11
report=dict(curvatureLimitPerMm=10,certifiedRectangles=certificates,wholeSeamJetComponentBounds=bounds,
            outerRailsAndEndContoursUnchangedFromJointTrial=True)
(d/'right-station-nine-interior-certificate.json').write_text(json.dumps(report,indent=2)+'\n');print(report)
