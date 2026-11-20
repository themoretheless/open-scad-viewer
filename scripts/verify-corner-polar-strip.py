"""Certify the sign of the XY area derivative on a rectangular Bezier pole strip."""
import argparse
import hashlib
import json
import runpy
from fractions import Fraction as Q
from math import comb
from pathlib import Path

section = runpy.run_path(str(Path(__file__).with_name('verify-corner-polar-section.py')))


def split(row, t):
    left, right = [row[0]], [row[-1]]
    while len(row) > 1:
        row = [(1-t)*x+t*y for x,y in zip(row,row[1:])]
        left.append(row[0])
        right.append(row[-1])
    return left,right[::-1]


def coefficient_rows(surface, u0, v0, v1):
    # The homogeneous determinant has degree at most 3q-1 in V.
    n = 3*surface['degreeV']-1
    samples = []
    for i in range(n+1):
        row = section['determinant'](surface,v0+(v1-v0)*Q(i,n))
        if row[-1] != 0:
            raise ValueError('Expected the U=1 boundary to collapse')
        # Divide by (1-u), positive throughout the open pole approach.
        degree = len(row)-1
        quotient = [x*Q(degree,degree-j) for j,x in enumerate(row[:-1])]
        samples.append(split(quotient,u0)[1])
    # Newton forward interpolation on i/n, followed by power-to-Bernstein.
    result = []
    for values in zip(*samples):
        values = list(values)
        powers,term = [Q(0)]*(n+1),[Q(1)]
        for i in range(n+1):
            for j,c in enumerate(term):
                powers[j] += values[0]*c
            values = [b-a for a,b in zip(values,values[1:])]
            term = [(n*a-i*b)/(i+1) for a,b in zip([0]+term,term+[0])]
        result.append([sum(powers[j]*Q(comb(i,j),comb(n,j)) for j in range(i+1)) for i in range(n+1)])
    return result


def inspect(surface,u0,v0,v1):
    net = coefficient_rows(surface,u0,v0,v1)
    stack = [(net,0,(u0,Q(1),v0,v1))]
    pending = []
    nonnegative_cells = 0
    zero_corners = set()
    counts = dict(positive=0,negative=0,unresolved=0)
    while stack:
        rows,depth,bounds = stack.pop()
        if min(map(min,rows)) > 0:
            counts['positive'] += 1
        elif min(map(min,rows)) == 0 and all(max(edge) > 0 for edge in
                (rows[0], rows[-1], [r[0] for r in rows], [r[-1] for r in rows])):
            # Every Bernstein basis function is positive inside its interval.
            # An open side uses only its boundary row. Corners use one pole.
            nonnegative_cells += 1
            a,b,c,d = bounds
            for i,u in [(0,a),(-1,b)]:
                for j,v in [(0,c),(-1,d)]:
                    if rows[i][j] == 0:
                        zero_corners.add((u,v))
        elif max(map(max,rows)) < 0:
            counts['negative'] += 1
        elif depth == 12:
            counts['unresolved'] += 1
            pending.append(list(map(str,bounds)))
        else:
            along_u = depth%2 == 0
            pieces = [split(row,Q(1,2)) for row in (zip(*rows) if along_u else rows)]
            a,b,c,d = bounds
            mid = (a+b)/2 if along_u else (c+d)/2
            children = [(a,mid,c,d),(mid,b,c,d)] if along_u else [(a,b,c,mid),(a,b,mid,d)]
            for half,child in zip(zip(*pieces),children):
                stack.append((list(zip(*half)) if along_u else half,depth+1,child))
    return dict(**counts,positiveExceptAtCorners=nonnegative_cells,
                zeroCorners=[[str(u),str(v)] for u,v in sorted(zero_corners)],unresolvedBounds=pending)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model',type=Path)
    parser.add_argument('face',type=int)
    parser.add_argument('bounds',nargs=3,type=Q,metavar='U0_V0_V1')
    args = parser.parse_args()
    u0,v0,v1 = args.bounds
    if not (0 <= u0 < 1 and 0 <= v0 < v1 <= 1):
        parser.error('Expected normalized U0, V0, V1 inside the unit square')
    raw=args.model.read_bytes()
    model=json.loads(raw,parse_float=lambda x:Q(float(x)))
    f=model['faces'][args.face]
    s=f['surface']
    ku,kv=s['knotsU'],s['knotsV']
    section['point']['rectangle'](s,f,model['loops'][f['outer']],[(ku[0]+ku[-1])/2,(kv[0]+kv[-1])/2])
    if any(p!=s['controlPoints'][-1][0] for p in s['controlPoints'][-1]):
        raise ValueError('Expected a point boundary')
    print(json.dumps(dict(sha256=hashlib.sha256(raw).hexdigest(),face=args.face,
                          normalizedBounds=list(map(str,args.bounds)),cells=inspect(s,u0,v0,v1))))
