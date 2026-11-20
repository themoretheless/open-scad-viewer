"""Bound native surface displacement from every previously qualified reference section."""
import gzip
import hashlib
import json
import math
import sys
from fractions import Fraction as Q
from pathlib import Path


def displacement(candidate,reference):
    for k in ('degreeU','degreeV','knotsU','knotsV','periodicU','periodicV'):
        assert candidate[k]==reference[k]
    pairs=lambda k:zip((x for row in candidate[k] for x in row),
                        (x for row in reference[k] for x in row),strict=True)
    error=max(sum(abs(Q(a)-Q(b)) for a,b in zip(p,q,strict=True)) for p,q in pairs('controlPoints'))
    radius=max(sum(abs(Q(v)) for v in p) for _,p in pairs('controlPoints'))
    relative=max(abs(Q(a)/Q(b)-1) for a,b in pairs('weights') if b>0)
    assert relative<1 and all(min(row)>0 for row in reference['weights'])
    return error+2*radius*relative/(1-relative)


if __name__=='__main__':
    native=Path(sys.argv[1]).read_bytes()
    root=Path(sys.argv[2])
    reference=gzip.decompress((root/'elliptical-rim-transition-patches.json.gz').read_bytes())
    bounds=[]
    for candidate,expected in zip(json.loads(native),json.loads(reference),strict=True):
        assert candidate['edge']==expected['edge']
        for s,p in zip(candidate['surfaces'],expected['patches'],strict=True):
            diff=displacement(s,p['surface'])
            bounds.append((diff,diff+Q(p['sectionRadiusErrorUpperMm'])))
    assert len(bounds)==1416 and max(v for _,v in bounds)<Q('1e-7')
    report=dict(nativeSha256=hashlib.sha256(native).hexdigest(),referenceSha256=hashlib.sha256(reference).hexdigest(),
                spans=len(bounds),surfaceDeviationUpperMm=math.nextafter(float(max(d for d,_ in bounds)),math.inf),
                radiusErrorAboutReferenceSectionCenterUpperMm=math.nextafter(float(max(v for _,v in bounds)),math.inf))
    (root/'native-section-bounds.json').write_text(json.dumps(report,indent=2)+'\n')
    print(report)
