"""Certify squared spatial curvature against 100 on a single Bezier segment."""
from fractions import Fraction
from math import comb
from pathlib import Path
import json
import sys
import numpy as np


def product(a,b):
    m,n=len(a)-1,len(b)-1
    return np.array([sum(a[i]*b[k-i]*Fraction(comb(m,i)*comb(n,k-i),comb(m+n,k))
                         for i in range(max(0,k-n),min(m,k)+1)) for k in range(m+n+1)])


def certify(points):
    p=np.vectorize(Fraction)(np.array(points));v=(len(p)-1)*np.diff(p,axis=0)
    a=(len(v)-1)*np.diff(v,axis=0)
    speed2=sum(product(c,c) for c in v.T)
    cross=[product(v[:,(i+1)%3],a[:,(i+2)%3])-product(v[:,(i+2)%3],a[:,(i+1)%3]) for i in range(3)]
    numerator=sum(product(c,c) for c in cross)
    threshold=100*product(product(speed2,speed2),speed2)
    diff=threshold-product(numerator,[1]*(len(threshold)-len(numerator)+1))
    stack=[(diff,0)];leaves=0
    while stack:
        row,depth=stack.pop()
        if min(row)>0:
            leaves+=1
            continue
        assert depth<30 and min(row[0],row[-1])>0
        left,right=[],[]
        while len(row):
            left.append(row[0]);right.append(row[-1]);row=(row[1:]+row[:-1])/2
        stack.extend([(np.array(left),depth+1),(np.array(right[::-1]),depth+1)])
    return leaves


if __name__=='__main__':
    path=Path(sys.argv[1])
    leaves=certify(json.loads(path.read_text())['poles'])
    report=dict(certifiedIntervals=leaves,strictSpaceCurvatureUpperPerMm=10)
    path.with_suffix('.certificate.json').write_text(json.dumps(report,indent=2)+'\n')
    print(report)
