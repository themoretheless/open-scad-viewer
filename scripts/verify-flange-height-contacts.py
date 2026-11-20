"""Localize possible contacts to owned rim edges by a strict open height slab."""
import gzip
import hashlib
import json
import sys
from pathlib import Path


def boundary_at(surface, height, sign):
    """Return the only possible equal-height side of this rational tensor patch."""
    controls=surface['controlPoints']
    n=surface['degreeV']
    if surface['periodicV'] or surface['knotsV'] != [0]*(n+1)+[1]*(n+1):
        return None
    if not all(len(row)==n+1 for row in controls):
        return None
    if not all(w>0 for row in surface['weights'] for w in row):
        return None
    rows=[[sign*(p[2]-height) for p in row] for row in controls]
    if any(min(row)<0 or max(row)<=0 for row in rows):
        return None
    for endpoint,other in [(0,-1),(1,0)]:
        if all(row[-1 if endpoint else 0]==0 and row[other]>0 for row in rows):
            return endpoint
    return None


def full_side_edges(model, face, side):
    s=face['surface']
    pieces=[]
    for co in model['loops'][face['outer']]['coedges']:
        c=co['pcurve']
        if c['degree']!=1 or len(c['controlPoints'])!=2 or co.get('trim'):
            continue
        (a,v),(b,w)=c['controlPoints']
        if v==w==side and a!=b:
            pieces.append((min(a,b),max(a,b),co['edge']))
    pieces.sort()
    if (not pieces or pieces[0][0]!=s['knotsU'][0] or pieces[-1][1]!=s['knotsU'][-1]
            or any(a[1]!=b[0] for a,b in zip(pieces,pieces[1:]))):
        return set()
    return {e for _,_,e in pieces}


if __name__=='__main__':
    root=Path(sys.argv[1])
    def read(name):
        return gzip.decompress((root/name).read_bytes())
    raw=read('elliptical-rim-sewn-body.json.gz')
    model=json.loads(raw)
    ledger=json.loads(read('elliptical-rim-support-hulls.json.gz'))
    traces=json.loads(read('elliptical-rim-edge-traces.json.gz'))
    assert ledger['modelSha256']==traces['modelSha256']==hashlib.sha256(raw).hexdigest()
    qualified={r['edge'] for r in traces['edges'] if r['ok'] and r['output'].count('WithinTolerance')==2}
    faces=model['faces']
    uses=[{c['edge'] for wire in [f['outer'],*f['holes']] for c in model['loops'][wire]['coedges']} for f in faces]
    rows=[]
    remaining=[]
    for pair in ledger['remainingAfterIndividualRows']:
        witness=None
        for i,j in (pair,pair[::-1]):
            shared=uses[i]&uses[j]
            support=faces[j]['surface']
            assert all(w>0 for row in support['weights'] for w in row)
            z=[p[2] for row in support['controlPoints'] for p in row]
            for sign,height in [(1,max(z)),(-1,min(z))]:
                side=boundary_at(faces[i]['surface'],height,sign)
                if side is None:
                    continue
                edges=full_side_edges(model,faces[i],side)
                if edges and edges<=shared and edges<=qualified:
                    witness=dict(faces=pair,restrictedFace=i,sideV=side,heightMm=height,ownedEdges=sorted(edges))
                    break
            if witness:
                break
        if witness:
            rows.append(witness)
        else:
            remaining.append(pair)
    report=dict(modelSha256=ledger['modelSha256'],edgeTraceToleranceMm=traces['toleranceMm'],
                localizedToOwnedSide=rows,remaining=remaining)
    (root/'elliptical-rim-height-contacts.json').write_text(json.dumps(report,separators=(',',':'))+'\n')
    print(len(rows),len(remaining))
