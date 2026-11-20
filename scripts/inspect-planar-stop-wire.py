"""Isolate line/quintic intersections in the actual STEP reader's planar UV curves."""
import argparse
from fractions import Fraction as Q
import json
from math import dist
from pathlib import Path
import runpy

from OCP.BRep import BRep_Tool
from OCP.BRepCheck import BRepCheck_Wire
from OCP.TopAbs import TopAbs_EDGE
from OCP.TopoDS import TopoDS_Edge

api=runpy.run_path(str(Path(__file__).with_name('verify-analytic-stop-exchange.py')))


def split(values):
    levels=[values]
    while len(levels[-1])>1:
        row=levels[-1]
        levels.append([(a+b)/2 for a,b in zip(row,row[1:])])
    return [r[0] for r in levels],[r[-1] for r in reversed(levels)]


def roots(coeffs):
    if not any(coeffs):
        raise ValueError('Coincident UV polynomials')
    found=set()
    def visit(v,a,b,depth):
        if not v[0]: found.add((a,a))
        if not v[-1]: found.add((b,b))
        signs=[x>0 for x in v if x]
        changes=sum(x!=y for x,y in zip(signs,signs[1:]))
        if not changes: return
        if changes==1 and depth>=64:
            found.add((a,b))
            return
        if depth==128: raise ValueError('Unresolved multiple or clustered roots')
        left,right=split(v)
        visit(left,a,(a+b)/2,depth+1)
        visit(right,(a+b)/2,b,depth+1)
    visit(coeffs,Q(0),Q(1),0)
    return sorted(found)


def inspect(snapshot, step, all_pairs=False):
    if not __debug__: raise ValueError("Requires enabled geometric assertions")
    doc=json.loads(snapshot.read_text())
    m=doc['retainedModel']
    shape=api['read'](step)
    reports=[]
    for item in doc['replacements']:
        net=item['stop']
        corners=[[float(Q(x)) for x in p] for p in (net[0][0],net[-1][0],net[0][1])]
        face=api['face_at'](shape,corners,m['toleranceMm'])
        wire,=api['shapes'](face,api['TopAbs_WIRE'],api['TopoDS'].Wire)
        a,b=TopoDS_Edge(),TopoDS_Edge()
        status=BRepCheck_Wire(wire).SelfIntersect(face,a,b)
        if not all_pairs and status.name=='BRepCheck_NoError': continue
        fid=m['topologyIds']['faces'].index(item['stopId'])
        native=m['loops'][m['faces'][fid]['outer']]['coedges']
        curves=[]
        for edge in api['shapes'](wire,TopAbs_EDGE,api['TopoDS'].Edge):
            if not all_pairs and not (edge.IsSame(a) or edge.IsSame(b)): continue
            verts=[BRep_Tool.Pnt_s(v).Coord() for v in api['shapes'](edge,api['TopAbs_VERTEX'],api['TopoDS'].Vertex)]
            ids=[]
            for ce in native:
                ne=m['edges'][ce['edge']]
                points=[m['vertices'][i]['point'] for i in ne['vertices']]
                if not ne.get('degenerate',False) and all(any(dist(v,p)<m['toleranceMm'] for v in verts) for p in points):
                    ids.append(ce['edge'])
            idx,=ids
            c=BRep_Tool.CurveOnSurface_s(edge,face,0.,0.)
            if c.IsRational() or c.NbKnots()!=2 or c.Knot(1)!=0 or c.Knot(2)!=1 or BRep_Tool.Range_s(edge,face)!=(0.,1.):
                raise ValueError('Expected a complete polynomial UV Bezier span')
            pts=[tuple(map(Q,c.Pole(i).Coord())) for i in range(1,c.NbPoles()+1)]
            curves.append((len(pts),idx,pts))
        *lines,rim=sorted(curves)
        if len(lines)!=(2 if all_pairs else 1): raise ValueError("Unexpected edge count")
        if all_pairs:
            # Strict monotonicity in the end-to-end direction excludes an
            # intersection of the quintic with itself over the whole span.
            pts=rim[2]
            chord=[b-a for a,b in zip(pts[0],pts[-1])]
            assert all(sum((b-a)*d for a,b,d in zip(p,q,chord))>0 for p,q in zip(pts,pts[1:]))
            # Distinct nonparallel straight sides intersect only at their common vertex.
            l,r=(v[2] for v in lines)
            assert len(set(l)&set(r))==1
            dl=[b-a for a,b in zip(*l)]
            dr=[b-a for a,b in zip(*r)]
            assert dl[0]*dr[1]!=dl[1]*dr[0]
        for line in lines:
            if [line[0],rim[0]]!=[2,6]: raise ValueError('Expected reported line/quintic pair')
            start,end=line[2]
            dx,dy=end[0]-start[0],end[1]-start[1]
            coeff=[dx*(y-start[1])-dy*(x-start[0]) for x,y in rim[2]]
            intersections=[]
            for lo,hi in roots(coeff):
                # Exact Bernstein restriction by repeated dyadic splits at the root box.
                for axis in (0,1):
                    vals=[p[axis] for p in rim[2]]
                    l,h=Q(0),Q(1)
                    while lo!=hi and (l,h)!=(lo,hi):
                        low,high=split(vals);mid=(l+h)/2
                        if hi<=mid: vals,h=low,mid
                        else: vals,l=high,mid
                    if lo==hi:
                        t=lo
                        while len(vals)>1: vals=[x+(y-x)*t for x,y in zip(vals,vals[1:])]
                    if axis==0: left=(min(vals),max(vals))
                    else: right=(min(vals),max(vals))
                k=0 if abs(dx)>=abs(dy) else 1
                span=sorted((v-start[k])/(end[k]-start[k]) for v in (left,right)[k])
                if span[1]<0 or span[0]>1: continue
                if span[0]<0 or span[1]>1: raise ValueError('Root projection straddles line endpoint')
                shared,=set(line[2]) & set([rim[2][0],rim[2][-1]])
                bounds=[max(abs(float(v-shared[i])) for v in interval) for i,interval in enumerate((left,right))]
                intersections.append(dict(interior=lo>0 and hi<1,parameterBox=[str(lo),str(hi)],
                                          distanceFromSharedVertexMm=sum(x*x for x in bounds)**0.5))
            reports.append(dict(face=fid,line=line[1],rim=rim[1],status=status.name,intersections=intersections))
    return reports


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('snapshot',type=Path)
    p.add_argument('step',type=Path)
    p.add_argument("--all-pairs",action="store_true")
    args=p.parse_args()
    print(json.dumps(inspect(args.snapshot,args.step,args.all_pairs),indent=2))
