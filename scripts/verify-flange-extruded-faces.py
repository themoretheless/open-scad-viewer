"""Prove injectivity of the flange's tensor-product extrusion and planar supports."""
import gzip
import hashlib
import json
import sys
from fractions import Fraction as Q
from pathlib import Path
from runpy import run_path

polys=run_path(str(Path(__file__).with_name('qualify-flange-offset-rail.py')))


def certify(surface):
    if surface['degreeV']!=1 or surface['knotsV']!=[0,0,1,1]:
        return None
    p=surface['degreeU']
    if surface['knotsU']!=[0]*(p+1)+[1]*(p+1): return None
    rows=surface['controlPoints']
    weights=surface['weights']
    if not all(w[0]==w[1] and w[0]>0 for w in weights): return None
    def delta(row):
        return tuple(Q(y)-Q(x) for x,y in zip(*row))
    travel=delta(rows[0])
    if not any(travel) or not all(delta(row)==travel for row in rows): return None
    w=[Q(pair[0]) for pair in weights]
    for axis,shift in enumerate(travel):
        if shift: continue
        h=[weight*Q(row[0][axis]) for row,weight in zip(rows,w)]
        terms=zip(polys['mul'](polys['diff'](h),w),polys['mul'](h,polys['diff'](w)))
        coeff=[a-b for a,b in terms]
        if max(coeff)>0 and min(coeff)>=0 or min(coeff)<0 and max(coeff)<=0:
            # The Bernstein basis is strictly positive throughout the open interval.
            # This coordinate recovers u uniquely; nonzero constant travel then recovers v.
            return dict(monotoneAxis=axis,translation=[float(x) for x in travel])
    return None


if __name__=='__main__':
    root=Path(sys.argv[1])
    raw=gzip.decompress((root/'elliptical-rim-sewn-body.json.gz').read_bytes())
    faces=json.loads(raw)['faces']
    proven={i:proof for i,f in enumerate(faces) if (proof:=certify(f['surface']))}
    report=dict(modelSha256=hashlib.sha256(raw).hexdigest(),proven=proven,remaining=sorted(set(range(len(faces)))-set(proven)))
    (root/'extruded-face-injectivity.json').write_text(json.dumps(report,indent=2)+'\n')
    print(len(proven),len(report['remaining']))
