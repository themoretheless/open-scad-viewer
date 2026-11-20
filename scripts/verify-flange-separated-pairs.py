"""Strict separation of complete positive-weight NURBS support hulls, in exact dyadic coordinates."""
import gzip
import hashlib
import itertools
import json
import sys
from pathlib import Path


def turn(a,b,c):
    return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])


def hull(points):
    points=sorted(set(points))
    def chain(stream):
        out=[]
        for p in stream:
            while len(out)>1 and turn(out[-2],out[-1],p)<=0:
                out.pop()
            out.append(p)
        return out
    return chain(points)[:-1]+chain(reversed(points))[:-1] if len(points)>1 else points


def separator(first,second):
    for direction,(a,b) in enumerate(((first,second),(second,first))):
        for i,p in enumerate(a):
            q=a[(i+1)%len(a)]
            if all(turn(p,q,r)<0 for r in b):
                return [direction,i]
    return None


if __name__=='__main__':
    root=Path(sys.argv[1])
    raw=gzip.decompress((root/'elliptical-rim-sewn-body.json.gz').read_bytes())
    model=json.loads(raw)
    ledger=json.loads(gzip.decompress((root/'elliptical-rim-native-pairs.json.gz').read_bytes()))
    digest=hashlib.sha256(raw).hexdigest()
    assert digest==ledger['modelSha256']
    points=[]
    for f in model['faces']:
        s=f['surface']
        assert all(w>0 for row in s['weights'] for w in row)
        points.append([p for row in s['controlPoints'] for p in row])
    scale=max(x.as_integer_ratio()[1] for face in points for p in face for x in p)
    def integer(x):
        n,d=x.as_integer_ratio()
        return n*(scale//d)
    hulls=[hull([(integer(x),integer(y)) for x,y,z in face]) for face in points]
    ranges=[(min(p[2] for p in face),max(p[2] for p in face)) for face in points]
    separated=[]
    for i,j in itertools.combinations(range(len(points)),2):
        if ranges[i][1]<ranges[j][0] or ranges[j][1]<ranges[i][0]:
            separated.append(dict(faces=[i,j],axis='z'))
        else:
            witness=separator(hulls[i],hulls[j])
            if witness is not None:
                separated.append(dict(faces=[i,j],xyHullEdge=witness))
    known={tuple(p['faces']) for p in ledger['pairs'] if p['disjoint'] or p['boundary'] or p['exactVertex']}
    strict={tuple(p['faces']) for p in separated}
    all_pairs=set(itertools.combinations(range(len(points)),2))
    report=dict(modelSha256=digest,totalPairs=len(all_pairs),strictlySeparated=len(strict),
                newBeyondIndividualNativeRows=len(strict-known),separators=separated,
                remainingAfterIndividualRows=sorted(all_pairs-known-strict))
    print(len(strict),len(strict-known),len(report['remainingAfterIndividualRows']))
    (root/'elliptical-rim-support-hulls.json.gz').write_bytes(gzip.compress(json.dumps(report,separators=(',',':')).encode(),mtime=0))
