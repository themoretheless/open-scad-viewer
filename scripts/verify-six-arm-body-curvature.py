"""Whole-face principal curvature bounds for the canonical binary B-rep."""
import hashlib
import json
import runpy
import sys
from fractions import Fraction as Q
from pathlib import Path

helpers = runpy.run_path(str(Path(__file__).with_name("verify-six-arm-panel-seams.py")))
derivative = helpers["derivative_net"]
curvature_bound = helpers["curvature_bound"]


def maximum(net):
    return max(abs(x) for row in net for x in row)


def face_bound(body, face):
    s = face["surface"]
    poles = s["controlPoints"]
    du, dv = s["degreeU"], s["degreeV"]
    assert not s["periodicU"] and not s["periodicV"]
    assert len(poles) == du+1 and all(len(row) == dv+1 for row in poles)
    assert s["weights"] == [[1]*(dv+1) for _ in poles]
    bounds = []
    for key, degree in [("knotsU", du), ("knotsV", dv)]:
        k = s[key]
        assert k == [k[0]]*(degree+1) + [k[-1]]*(degree+1)
        assert k[-1] > k[0]
        bounds.append([Q(k[0]), Q(k[-1])])
    if du == dv == 1:
        # Zero mixed difference makes this an affine plane.
        assert all(Q(poles[0][0][k])+Q(poles[1][1][k]) ==
                   Q(poles[1][0][k])+Q(poles[0][1][k]) for k in range(3))
        u, v = ([Q(p[k])-Q(poles[0][0][k]) for k in range(3)]
                for p in (poles[1][0], poles[0][1]))
        assert any(u[i]*v[j] != u[j]*v[i] for i,j in ((0,1),(0,2),(1,2)))
        return Q(0)
    (u0,u1),(v0,v1) = bounds
    wx, wy = u1-u0, v1-v0
    origin = list(map(Q,poles[0][0][:2]))
    u = [(Q(poles[-1][0][k])-origin[k])/wx for k in range(2)]
    v = [(Q(poles[0][-1][k])-origin[k])/wy for k in range(2)]
    det = u[0]*v[1]-u[1]*v[0]
    assert det != 0
    inverse = (v[1]/det,-v[0]/det,-u[1]/det,u[0]/det)
    a,b,c,d = map(abs,inverse)
    slope_error = second_error = Q(0)
    for k in range(2):
        net = [[Q(p[k])-origin[k]-u[k]*wx*i/du-v[k]*wy*j/dv
                for j,p in enumerate(row)] for i,row in enumerate(poles)]
        x, y = derivative(net,0,wx), derivative(net,1,wy)
        slope_error += (a+b)*maximum(x)+(c+d)*maximum(y)
        xx,xy,yy = maximum(derivative(x,0,wx)),maximum(derivative(x,1,wy)),maximum(derivative(y,1,wy))
        mixed = a*b*xx+(a*d+b*c)*xy+c*d*yy
        second_error += mixed+max(a*a*xx+2*a*c*xy+c*c*yy,b*b*xx+2*b*d*xy+d*d*yy)
    assert slope_error < 1
    segments = []
    for coedge in body["loops"][face["outer"]]["coedges"]:
        pc = coedge["pcurve"]
        assert pc["degree"] == 1 and not pc["periodic"] and pc["weights"] == [1,1]
        assert pc["knots"] == [0,0,1,1] and len(pc["controlPoints"]) == 2
        segments.append(pc["controlPoints"])
    assert all(edge[1] == segments[(i+1)%len(segments)][0] for i,edge in enumerate(segments))
    polygon = [list(map(Q,edge[0])) for edge in segments]
    panel = dict(bounds=bounds, polygon=polygon, heightsMm=[[Q(p[2]) for p in row] for row in poles])
    # In physical chart coordinates the XY Jacobian is I+E. Its smallest
    # singular value is at least 1-||E||. Bound the normal second form by
    # the sum of directional Hessian bounds for all three coordinates.
    floor = (1-slope_error)**2
    z = curvature_bound(panel, Q(1), 10*floor-second_error, inverse, allow_subtrim=True)
    return (z+second_error)/floor


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with assertions enabled")
    path = Path(sys.argv[1])
    model = json.loads(path.read_bytes())
    assert len(model["faces"]) in (26,32) and len(model["shells"]) == 1
    assert model["shells"][0]["closed"]
    assert sorted(f["face"] for f in model["shells"][0]["faces"]) == list(range(len(model["faces"])))
    bounds = [face_bound(model, f) for f in model["faces"]]
    print(json.dumps(dict(bodySha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                          passed=all(x <= 10 for x in bounds),
                          upperPerMm=[str(x) for x in bounds], maximumPerMm=float(max(bounds))), indent=2))
    sys.exit(0 if max(bounds) <= 10 else 1)
