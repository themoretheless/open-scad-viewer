"""Compare binary B-rep roof position, first and second chart derivatives on shared trims."""
from collections import defaultdict
from fractions import Fraction as Q
from math import comb
import hashlib
import json
from pathlib import Path
import runpy
import sys

helpers = runpy.run_path(str(Path(__file__).with_name("verify-six-arm-panel-seams.py")))


def graph_midpoint(jets):
    # Physical graph z(x,y) removes chart speed from the comparison.
    derivatives = [[sum(c * Q(1,2)**k for k,c in term.items()) for term in axis]
                   for axis in jets]
    x,y,z = derivatives
    assert x[2] == y[1] == x[4] == y[4] == x[5] == y[3] == 0
    assert x[1] > 0 and y[2] > 0
    gx,gy = z[1]/x[1],z[2]/y[2]
    hxx = (z[3]-gx*x[3])/x[1]**2
    hxy = z[4]/(x[1]*y[2])
    hyy = (z[5]-gy*y[5])/y[2]**2
    return (x[0],y[0],z[0]), (gx,gy), (hxx,hxy,hyy)


def inspect(body):
    seams = defaultdict(list)
    for face in body["faces"][:19]:
        s = face["surface"]
        bounds = [[Q(s[key][0]), Q(s[key][-1])] for key in ("knotsU", "knotsV")]
        assert all(w == 1 for row in s["weights"] for w in row)
        nets = [helpers["read_panel"](dict(bounds=bounds, heightsMm=[[Q(p[k]) for p in row]
                for row in s["controlPoints"]])) for k in range(3)]
        for c in body["loops"][face["outer"]]["coedges"]:
            pc = c["pcurve"]
            assert pc["degree"] == 1 and len(pc["controlPoints"]) == 2
            a,b = sorted(tuple(map(Q,p)) for p in pc["controlPoints"])
            seams[c["edge"]].append(((a,b), [helpers["edge_jets"](net,a,b) for net in nets]))
    upper = [Q(0)]*3
    count = 0
    midpoints = []
    nonidentical_edges = []
    exact_first_jets = []
    for edge,sides in seams.items():
        if len(sides) == 1:
            continue
        assert len(sides) == 2 and sides[0][0] == sides[1][0]
        count += 1
        a,b = [graph_midpoint(side[1]) for side in sides]
        midpoints.append(dict(edge=edge, samePosition=a[0]==b[0],
                              parallelNormals=a[1]==b[1], sameGraphHessian=a[2]==b[2]))
        if all(a[:3] == b[:3] for a,b in zip(sides[0][1], sides[1][1])):
            exact_first_jets.append(edge)
        if sides[0][1] != sides[1][1]:
            nonidentical_edges.append(edge)
        for left,right in zip(sides[0][1], sides[1][1]):
            for order,a,b in zip((0,1,1,2,2,2),left,right):
                delta = {k:a.get(k,0)-b.get(k,0) for k in a.keys()|b.keys()}
                degree = max(delta, default=0)
                # The entire seam lies in the convex hull of its Bernstein coefficients.
                for i in range(degree+1):
                    coefficient = sum(v*Q(comb(i,k),comb(degree,k)) for k,v in delta.items() if k<=i)
                    upper[order] = max(upper[order], abs(coefficient))
    assert count == 30, count
    return dict(exactFirstJetEdges=exact_first_jets, nonidenticalChartJetEdges=nonidentical_edges, midpointWitnesses=midpoints, seams=count, exactChartC2=not any(upper), maxComponentBoundsByDerivativeOrder=list(map(float,upper)))


if __name__ == "__main__":
    path = Path(sys.argv[1])
    report = inspect(json.loads(path.read_bytes()))
    print(json.dumps(dict(bodySha256=hashlib.sha256(path.read_bytes()).hexdigest(), **report),indent=2))
