"""Test quintic connector candidates against the two projected contact rails."""
from fractions import Fraction as Q
from math import comb, sqrt
from pathlib import Path
import json
import sys

import numpy as np


def elevate(row):
    return np.array([sum((Q(comb(5,i)*comb(5,k-i),comb(10,k))*row[i]
                          for i in range(max(0,k-5), min(5,k)+1)))
                     for k in range(11)])


def value(net,u,v):
    def basis(n,t):
        return [comb(n,i)*t**i*(1-t)**(n-i) for i in range(n+1)]
    return sum(weight*sum(c*p for c,p in zip(basis(len(row)-1,v),row))
               for weight,row in zip(basis(len(net)-1,u),net))


def main(directory):
    rails=json.loads((directory/'right-g2-contact-rails.json').read_text())
    report=[]
    for side,rail in enumerate(rails):
        source=json.loads((directory/(rail['sourcePanel']+'.surface.json')).read_text())
        p=np.vectorize(Q)(np.array(source['controlPoints']))
        a,b,c=[elevate(row) for row in p[-1:-4:-1]]
        target=np.vectorize(Q)(np.array(rail['controlPointsMm']))
        gap=target[:,side+1]-a[:,side+1]
        # The end two-jet lies on the opposite face: moving in (0,1,-1)
        # preserves x+y+z-x²/4. A quarter of the prior transverse parameter
        # gives the candidate's starting derivative and second derivative.
        tangent=np.array([0,1,-1])*(1 if side==0 else -1)
        h=gap[:,None]*tangent/5
        scale=Q(1,4)
        net=np.array([a,a+scale*(a-b),a+2*scale*(a-b)+scale**2*(a-2*b+c),
                      target-2*h,target-h,target])
        du=5*np.diff(net,axis=0);dv=10*np.diff(net,axis=1)
        duu=4*np.diff(du,axis=0)
        worst=None
        for v in [Q(1,4),Q(1,2),Q(3,4),Q(7,8)]:
            for u in [Q(1,4),Q(1,2),Q(3,4)]:
                U,V,A=value(du,u,v),value(dv,u,v),value(duu,u,v)
                N=np.cross(U,V)
                den=(N@N)*(U@U)**2
                assert den>0
                squared=(N@A)**2/den
                if worst is None or squared>worst[0]:
                    worst=squared,u,v
        squared,u,v=worst
        assert squared>100
        report.append(dict(side=side,u=str(u),v=str(v),normalCurvaturePerMm=sqrt(float(squared)),
                           exceedsLimitByExactSquaredComparison=True))
    (directory/'right-g2-connector-witnesses.json').write_text(json.dumps(report,indent=2)+'\n')
    print(report)


if __name__=='__main__':
    main(Path(sys.argv[1]))
