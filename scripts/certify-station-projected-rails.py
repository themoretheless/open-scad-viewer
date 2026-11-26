"""Certify separation of two polynomial station iso-curves in a specified projection."""
import argparse
import hashlib
import json
from fractions import Fraction as Q
from pathlib import Path


def split(points, t):
    left, right = [], []
    while points:
        left.append(points[0])
        right.append(points[-1])
        points = [tuple((1-t)*x+t*y for x,y in zip(a,b)) for a,b in zip(points, points[1:])]
    return left, right[::-1]


def projected_rail(path, t, direction):
    surface = json.loads(path.read_text(), parse_float=Q)
    if any(w != 1 for row in surface['weights'] for w in row):
        raise ValueError('Polynomial Bezier surfaces required')
    for axis in ('U', 'V'):
        size = surface['degree'+axis] + 1
        if surface['knots'+axis] != [0]*size+[1]*size:
            raise ValueError('Single unit Bezier span required')
    dx,dy,dz = direction
    if dx == 0:
        raise ValueError('Projection chart requires nonzero x component')
    points = []
    for row in surface['controlPoints']:
        x,y,z = split(row,t)[0][-1]
        points.append((dx*y-dy*x, dx*z-dz*x))
    return points


def certify(a,b):
    pending = [(a,b,0)]
    leaves = depth = 0
    while pending:
        a,b,level = pending.pop()
        depth = max(depth,level)
        if any(max(x)<min(y) or max(y)<min(x) for x,y in zip(zip(*a),zip(*b))):
            leaves += 1
            continue
        if level >= 48:
            raise ValueError('Overlapping enclosures remain unresolved')
        if level % 2:
            pending.extend((a,child,level+1) for child in split(b,Q(1,2)))
        else:
            pending.extend((child,b,level+1) for child in split(a,Q(1,2)))
    return leaves,depth


def sub(a,b):return tuple(x-y for x,y in zip(a,b))
def dot(a,b):return sum(x*y for x,y in zip(a,b))
def adjacent(a,b,depth=0):
 assert a[-1]==b[0]
 v=a[-1];d1=sub(v,a[-2]);d2=sub(b[1],v)
 for d in [d1,d2,tuple(x/max(map(abs,d1))+y/max(map(abs,d2)) for x,y in zip(d1,d2))]:
  if all(dot(d,sub(x,v))<0 for x in a[:-1]) and all(dot(d,sub(x,v))>0 for x in b[1:]):return
 if depth==24:raise ValueError('adjacent')
 l,r=split(a,Q(1,2));s,t=split(b,Q(1,2))
 for x,y in [(l,s),(l,t),(r,t)]:certify(x,y)
 adjacent(r,s,depth+1)
def simple(a,depth=0):
 d=sub(a[-1],a[0])
 if all(dot(d,sub(y,x))>0 for x,y in zip(a,a[1:])):return
 if depth==24:raise ValueError('self')
 l,r=split(a,Q(1,2));simple(l,depth+1);simple(r,depth+1);adjacent(l,r)

def certify_loop(a,b,connector_bend=Q(0)):
    start,end=a[-1],b[-1]
    connector=[start,end]
    if connector_bend:
        dx,dy=sub(end,start)
        middle=tuple((x+y)/2+connector_bend*n
                     for x,y,n in zip(start,end,(-dy,dx)))
        connector=[start,middle,end]
    edges=[a,connector,b[::-1],[b[0],a[0]]]
    for index,edge in enumerate(edges):
        simple(edge)
        adjacent(edges[index-1],edge)
    certify(edges[1],edges[3])
    certify(a,b)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory',type=Path)
    directory = parser.parse_args().directory
    direction = (-89063611,-19295404,-41174757)
    inputs = [('right-station-sewn.support-9-40-fitted.surface.json',Q(94,100)),
              ('contact-10-38-trial.surface.json',Q(39,1000))]
    rails = [projected_rail(directory/name,t,direction) for name,t in inputs]
    leaves,depth = certify(*rails)
    certify_loop(*rails)
    report = dict(direction=direction, disjointProjectedRails=True, simpleClosedContour=True,
                  connectorEndpointParameters=[[1,1],[0,0]], certifiedBoxes=leaves,
                  maximumSubdivisionDepth=depth, inputs=[dict(file=name,v=str(t),
                  sha256=hashlib.sha256((directory/name).read_bytes()).hexdigest()) for name,t in inputs])
    (directory/'contact-rail-projection.json').write_text(json.dumps(report,indent=2)+'\n')
    print(leaves,depth)
