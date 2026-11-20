"""Compare exact graph two-jets on every shared edge of the saved roof panels."""
import hashlib
import json
import sys
from collections import defaultdict
from fractions import Fraction
from math import comb, prod
from pathlib import Path


def power_coefficients(values):
    degree = len(values) - 1
    result = []
    for i in range(degree + 1):
        result.append(comb(degree, i) * values[0])
        values = [b-a for a, b in zip(values, values[1:])]
    return result


def read_panel(panel):
    heights = [[Fraction(x) for x in row] for row in panel["heightsMm"]]
    if not heights or not heights[0] or any(len(r) != len(heights[0]) for r in heights):
        raise ValueError("invalid height net")
    along_y = [power_coefficients(row) for row in heights]
    terms = {}
    for j, column in enumerate(zip(*along_y)):
        for i, coefficient in enumerate(power_coefficients(column)):
            if coefficient:
                terms[i,j] = coefficient
    return terms, panel["bounds"]


def edge_jets(panel, a, b):
    terms, bounds = panel
    widths = [hi-lo for lo, hi in bounds]
    start = [Fraction(x-lo, w) for x, (lo, _), w in zip(a, bounds, widths)]
    delta = [Fraction(y-x, w) for x, y, w in zip(a, b, widths)]
    jets = []
    for dx, dy in ((0,0),(1,0),(0,1),(2,0),(1,1),(0,2)):
        polynomial = defaultdict(Fraction)
        for (i,j), c in terms.items():
            if i < dx or j < dy:
                continue
            c *= Fraction(prod(range(i-dx+1,i+1))*prod(range(j-dy+1,j+1)), widths[0]**dx*widths[1]**dy)
            m,n = i-dx,j-dy
            for k in range(m+1):
                for l in range(n+1):
                    polynomial[k+l] += (c*comb(m,k)*comb(n,l)*start[0]**(m-k)
                                        *delta[0]**k*start[1]**(n-l)*delta[1]**l)
        jets.append({k:v for k,v in polynomial.items() if v})
    return jets


def derivative_net(net, axis, width):
    if axis == 1:
        return list(zip(*derivative_net(list(zip(*net)), 0, width)))
    degree = len(net) - 1
    if degree == 0:
        return [[Fraction(0)] * len(net[0])]
    return [[degree * (b-a) / width for a,b in zip(left,right)]
            for left,right in zip(net,net[1:])]


def split_net(net, axis):
    if axis == 1:
        return [list(zip(*half)) for half in split_net(list(zip(*net)), 0)]
    low, high = [], []
    while net:
        low.append(net[0])
        high.append(net[-1])
        net = [[(a+b)/2 for a,b in zip(left,right)] for left,right in zip(net,net[1:])]
    return low, high[::-1]


def curvature_bound(panel, scale, limit, inverse=(1,0,0,1), allow_subtrim=False):
    bounds = panel["bounds"]
    polygon = panel["polygon"]
    if len(set(map(tuple,polygon))) < 3 or any(
            (b[0]-a[0])*(y-a[1]) < (b[1]-a[1])*(x-a[0])
            for a,b in zip(polygon,polygon[1:]+polygon[:1]) for x,y in polygon):
        raise ValueError("expected counterclockwise convex panel trim")
    if allow_subtrim and any(not(bounds[i][0]<=p[i]<=bounds[i][1]) for p in polygon for i in (0,1)):
        raise ValueError("Trim outside chart")
    if not allow_subtrim and any([min(p[i] for p in polygon), max(p[i] for p in polygon)] != bounds[i] for i in (0,1)):
        raise ValueError("trim does not span its declared chart")
    net = [[Fraction(z) for z in row] for row in panel["heightsMm"]]
    wx, wy = [(hi-lo)*scale for lo,hi in bounds]
    dx = derivative_net(net,0,wx)
    dy = derivative_net(net,1,wy)
    todo = [([derivative_net(dx,0,wx), derivative_net(dx,1,wy), derivative_net(dy,1,wy)],bounds,0)]
    upper = Fraction(0)
    while todo:
        nets, box, depth = todo.pop()
        # Reject only boxes strictly outside a directed convex trim edge.
        if any(max((b[0]-a[0])*(y-a[1])-(b[1]-a[1])*(x-a[0])
                   for x in box[0] for y in box[1]) < 0
               for a,b in zip(polygon,polygon[1:]+polygon[:1])):
            continue
        xx,xy,yy = [max(abs(z) for row in d for z in row) for d in nets]
        # The graph metric dominates the Euclidean metric; the Hessian row
        # sum bounds absolute normal curvature in every tangent direction.
        a,b,c,d = map(abs,inverse)
        mixed = a*b*xx+(a*d+b*c)*xy+c*d*yy
        bound = mixed+max(a*a*xx+2*a*c*xy+c*c*yy,b*b*xx+2*b*d*xy+d*d*yy)
        if bound <= limit:
            upper = max(upper,bound)
            continue
        if depth >= 14:
            raise ValueError(f"curvature limit unresolved in chart box {box}")
        axis = depth % 2
        lo,hi = box[axis]
        mid = Fraction(lo+hi,2)
        for halves,interval in zip(zip(*(split_net(n,axis) for n in nets)),([lo,mid],[mid,hi])):
            child = list(box)
            child[axis] = interval
            todo.append((halves,child,depth+1))
    return upper


def verify(path):
    raw = path.read_bytes()
    data = json.loads(raw)
    if data["schema"] != "six-arm-exact-panels/1" or Fraction(data["xyScaleMm"]) != Fraction(17325,32768):
        raise ValueError("unexpected chart")
    panels = [read_panel(p) for p in data["panels"]]
    edges = defaultdict(list)
    for i,panel in enumerate(data["panels"]):
        points = list(map(tuple,panel["polygon"]))
        for a,b in zip(points,points[1:]+points[:1]):
            edges[tuple(sorted((a,b)))].append((i,a,b))
    seams = 0
    for (a,b), uses in edges.items():
        if len(uses)==1:
            if any(a[k]==b[k] and abs(a[k])==12 for k in (0,1)) or sum(a)==sum(b) in (-12,12):
                continue
            raise ValueError(f"open interior edge {a,b}")
        if len(uses)!=2 or uses[0][1:]!=uses[1][1:][::-1]:
            raise ValueError(f"invalid shared edge {a,b}")
        left,right = (panels[i] for i,_,_ in uses)
        if edge_jets(left,a,b)!=edge_jets(right,a,b):
            raise ValueError(f"surface jets differ on {a,b}")
        seams += 1
    if len(panels)!=19 or seams!=30:
        raise ValueError("incomplete canonical roof")
    upper = max(curvature_bound(p, Fraction(data["xyScaleMm"]), 10) for p in data["panels"])
    return dict(curvatureUpperPerMm=str(upper),sha256=hashlib.sha256(raw).hexdigest(),panels=len(panels),seams=seams,identities=6*seams)


if __name__ == "__main__":
    print(json.dumps(verify(Path(sys.argv[1]))))
