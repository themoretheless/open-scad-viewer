"""Isolate seam and corner contacts by exact supporting half-planes."""
import gzip
import hashlib
import json
import sys
from fractions import Fraction as Q
from pathlib import Path


def sign_range(values):
    if min(values)>0:
        return 1
    if max(values)<0:
        return -1
    return 0


def certify(a,b):
    # A positive B-spline combination off a clamped endpoint must include
    # at least one other row (also at internal knots of multiplicity <= degree).
    for s in (a,b):
        p=s['degreeU']
        k=s['knotsU']
        assert k.count(k[0])==k.count(k[-1])==p+1
        assert all(k.count(v)<=p for v in set(k[1:-1])-{k[0],k[-1]})
        assert all(w>0 for row in s['weights'] for w in row)
    for ai in (0,-1):
        ar=a['controlPoints'][ai]
        for bi in (0,-1):
            br=b['controlPoints'][bi]
            # A wall edge has constant XY. A transition edge spans a radial line.
            p,r=ar[0],ar[-1]
            if p[:2]==r[:2]:
                p,r=br[0],br[-1]
            if p[:2]==r[:2]:
                p,r=p,[0 if p[0]!=0 else 1,0,0]
            px,py=map(Q,p[:2])
            dx,dy=Q(r[0])-px,Q(r[1])-py
            def det(pt):
                return dx*(Q(pt[1])-py)-dy*(Q(pt[0])-px)
            if any(det(pt) for pt in [*ar,*br]):
                continue
            signs=[]
            for s,side in [(a,ai),(b,bi)]:
                rows=s['controlPoints'][1:] if side==0 else s['controlPoints'][:-1]
                signs.append(sign_range([det(pt) for row in rows for pt in row]))
            if signs[0]*signs[1]==-1:
                return ai,bi
    return None


if __name__=='__main__':
    root=Path(sys.argv[1])
    raw=gzip.decompress((root/'elliptical-rim-sewn-body.json.gz').read_bytes())
    m=json.loads(raw)
    ledger=json.loads((root/'elliptical-rim-height-contacts.json').read_text())
    assert ledger['modelSha256']==hashlib.sha256(raw).hexdigest()
    proven=[]
    remaining=[]
    def side_edge(face,index):
        s=face['surface']
        u=s['knotsU'][index]
        lo,hi=s['knotsV'][0],s['knotsV'][-1]
        for c in m['loops'][face['outer']]['coedges']:
            pc=c['pcurve']
            if pc['degree']==1 and sorted(pc['controlPoints'])==[[u,lo],[u,hi]]:
                return c['edge']
        return None
    for i,j in ledger['remaining']:
        a,b=(m['faces'][k] for k in (i,j))
        sides=certify(a['surface'],b['surface'])
        if sides:
            ea,eb=side_edge(a,sides[0]),side_edge(b,sides[1])
            if ea is not None and ea==eb:
                proven.append(dict(faces=[i,j],ownedEdge=ea))
                continue
            if ea is not None and eb is not None:
                # Endpoint-only contact when the connector curves meet opposite
                # closed height slabs at a single clamped end.
                va,vb=(m['edges'][e] for e in (ea,eb))
                shared=set(va['vertices'])&set(vb['vertices'])
                if len(shared)==1:
                    vertex=shared.pop()
                    h=m['vertices'][vertex]['point'][2]
                    def sided(face,side):
                        surface=face['surface']
                        pts=surface['controlPoints'][side]
                        degree=surface['degreeV']
                        knots=surface['knotsV']
                        assert len(pts)==degree+1 and knots==[knots[0]]*(degree+1)+[knots[-1]]*(degree+1)
                        vertex_point=m['vertices'][vertex]['point']
                        if pts[-1]==vertex_point: pts=pts[::-1]
                        if pts[0]!=vertex_point or pts[-1][2]==h: return 0
                        ds=[p[2]-h for p in pts]
                        return 1 if min(ds)>=0 else -1 if max(ds)<=0 else 0
                    if sided(a,sides[0])*sided(b,sides[1])==-1:
                        proven.append(dict(faces=[i,j],ownedVertex=vertex))
                        continue
        remaining.append([i,j])
    print('localized',len(proven),'remaining',remaining)
    (root/'elliptical-rim-radial-contacts.json').write_text(json.dumps(dict(modelSha256=ledger['modelSha256'],localized=proven,remaining=remaining),indent=2)+'\n')
