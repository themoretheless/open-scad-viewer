"""Compare full physical graph two-jets under affine chart changes on the sewn roof."""
import argparse
import hashlib
import json
import runpy
import sys
from collections import defaultdict
from fractions import Fraction as Q
from pathlib import Path

helpers = runpy.run_path(str(Path(__file__).with_name("verify-six-arm-panel-seams.py")))


def combine(*terms):
    result = defaultdict(Q)
    for factor, poly in terms:
        for k,v in poly.items():
            result[k] += factor*v
    return {k:v for k,v in result.items() if v}


def inspect(model):
    seams = defaultdict(list)
    roof = model["faces"][:-7]
    curvature = []
    for face in roof:
        surface = face["surface"]
        poles = surface["controlPoints"]
        du,dv = surface["degreeU"],surface["degreeV"]
        assert all(w==1 for row in surface["weights"] for w in row)
        bounds = []
        for axis,degree in (("U",du),("V",dv)):
            knots = surface["knots"+axis]
            assert knots == [knots[0]]*(degree+1)+[knots[-1]]*(degree+1)
            bounds.append([Q(knots[0]),Q(knots[-1])])
        (u0,u1),(v0,v1) = bounds
        origin = list(map(Q,poles[0][0][:2]))
        u = [(Q(poles[-1][0][k])-origin[k])/(u1-u0) for k in range(2)]
        v = [(Q(poles[0][-1][k])-origin[k])/(v1-v0) for k in range(2)]
        def xy(pt):
            return tuple(origin[k]+u[k]*(pt[0]-u0)+v[k]*(pt[1]-v0) for k in range(2))
        for i,row in enumerate(poles):
            for j,p in enumerate(row):
                assert xy((u0+(u1-u0)*i/du,v0+(v1-v0)*j/dv)) == tuple(map(Q,p[:2]))
        det = u[0]*v[1]-u[1]*v[0]
        assert det>0
        a,b,c,d = v[1]/det,-v[0]/det,-u[1]/det,u[0]/det
        polygon = [list(map(Q,co["pcurve"]["controlPoints"][0])) for co in model["loops"][face["outer"]]["coedges"]]
        panel = dict(bounds=bounds,polygon=polygon,heightsMm=[[Q(p[2]) for p in row] for row in poles])
        curvature.append(helpers["curvature_bound"](panel,Q(1),Q(10),(a,b,c,d),allow_subtrim=True))
        net = helpers["read_panel"](panel)
        for co in model["loops"][face["outer"]]["coedges"]:
            pc = co["pcurve"]
            assert pc["degree"]==1 and len(pc["controlPoints"])==2
            start,end = sorted([tuple(map(Q,p)) for p in pc["controlPoints"]],key=xy)
            z,U,V,UU,UV,VV = helpers["edge_jets"](net,start,end)
            jets = [z,combine((a,U),(c,V)),combine((b,U),(d,V)),
                    combine((a*a,UU),(2*a*c,UV),(c*c,VV)),
                    combine((a*b,UU),(a*d+b*c,UV),(c*d,VV)),
                    combine((b*b,UU),(2*b*d,UV),(d*d,VV))]
            seams[co["edge"]].append((xy(start),xy(end),jets))
    for face in model["faces"][-7:]:
        s=face["surface"]
        assert s["degreeU"]==s["degreeV"]==1 and s["weights"]==[[1,1],[1,1]]
        p=s["controlPoints"]
        assert all(Q(p[0][0][i])+Q(p[1][1][i])==Q(p[0][1][i])+Q(p[1][0][i]) for i in range(3))
        curvature.append(Q(0))
    shared = {edge:sides for edge,sides in seams.items() if len(sides)==2}
    assert all(len(sides)<=2 for sides in seams.values())
    failures = [edge for edge,(l,r) in shared.items() if l!=r]
    return dict(curvatureUpperPerMm=str(max(curvature)),faceCount=len(curvature),roofFaces=len(roof), sharedSeams=len(shared), failedEdges=failures,
                passed=bool(shared) and not failures)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("body", type=Path)
    parser.add_argument("--placement", type=Path)
    args = parser.parse_args()
    path = args.body
    model = json.loads(path.read_bytes())
    if args.placement:
        matrix = json.loads(args.placement.read_text(), parse_float=Q)
        assert len(matrix) == 4 and all(len(row)==4 for row in matrix)
        assert matrix[3]==[0,0,0,1]
        assert all(sum(matrix[k][i]*matrix[k][j] for k in range(3))==int(i==j)
                   for i in range(3) for j in range(3))
        # Use exact arithmetic on the stored binary poles. Rigid inversion
        # preserves the shape operator and leaves each surface chart unchanged.
        for face in model["faces"]:
            for row in face["surface"]["controlPoints"]:
                for point in row:
                    delta = [Q(point[k])-matrix[k][3] for k in range(3)]
                    point[:] = [sum(matrix[k][j]*delta[k] for k in range(3)) for j in range(3)]
    report = inspect(model)
    print(json.dumps(dict(bodySha256=hashlib.sha256(path.read_bytes()).hexdigest(),**report),indent=2))
    sys.exit(0 if report["passed"] else 1)
