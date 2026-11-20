"""Construct the three outboard transition patches in the canonical stock chart."""
import json
import sys
import runpy
from fractions import Fraction as Q
from pathlib import Path

SCALE = Q(138600,262144)


def construct(axis, handles):
    # Transverse coordinate t and longitudinal coordinate l follow the ridge.
    # At l >= 6 the third stock field is planar across the complete strip.
    def xy(t,l):
        return ((t,l), (l-t,t), (l,t-l))[axis]

    def height(t,l,h):
        x,y = xy(t,l)
        fields = (x,y,x+y)
        return 40 - h - sum(abs(v) for i,v in enumerate(fields) if i != axis)

    poles = []
    profiles = [[3,2,1,h,1,2,3] for h in handles]
    for i in range(7):
        t = Q(i)-3
        row = []
        for j in range(6):
            l = 6+Q(2*j,5)
            coord = xy(t,l)
            assert max(abs(coord[0]),abs(coord[1]),abs(sum(coord))) <= 12
            row.append(tuple(SCALE*c for c in (*coord,height(t,l,profiles[int(j>=3)][i]))))
        poles.append(row)
    # Compare the boundary value and both longitudinal derivatives with the
    # continuation of the constant-handle roof, as exact Bernstein rows.
    for end,side,step in [(0,0,1),(5,1,-1)]:
        for i,row in enumerate(poles):
            for k in range(3):
                l = 6+Q(2*(end+step*k),5)
                expected = tuple(SCALE*c for c in (*xy(Q(i)-3,l),height(Q(i)-3,l,profiles[side][i])))
                assert row[end+step*k] == expected
    # Across each lateral edge the supporting plane is the unrounded stock.
    for i in (0,1,2,4,5,6):
        t = Q(i)-3
        for j, pole in enumerate(poles[i]):
            l = 6+Q(2*j,5)
            assert pole[2] == SCALE*height(t,l,abs(t))
    assert all(Q(float(c)) == c for row in poles for pole in row for c in pole)
    return [[[float(c) for c in pole] for pole in row] for row in poles]


def curvature_bound(patch, axis):
    helpers = runpy.run_path(str(Path(__file__).with_name("verify-six-arm-panel-seams.py")))
    diff, split = helpers["derivative_net"], helpers["split_net"]
    z = [[Q(p[2]) for p in row] for row in patch]
    dt, dl = diff(z,0,6*SCALE), diff(z,1,2*SCALE)
    nets = (diff(dt,0,6*SCALE), diff(dt,1,2*SCALE), diff(dl,1,2*SCALE))
    # [t,l] are linear functions of physical [x,y]; bound J^T H J.
    jac = (((1,0),(0,1)), ((0,1),(1,1)), ((1,1),(1,0)))[axis]
    (a,b),(c,d) = jac
    queue = [(nets,0)]
    upper = Q(0)
    while queue:
        nets, depth = queue.pop()
        tt,tl,ll = [max(abs(x) for row in n for x in row) for n in nets]
        xy = a*b*tt+(a*d+b*c)*tl+c*d*ll
        bound = xy + max(a*a*tt+2*a*c*tl+c*c*ll,b*b*tt+2*b*d*tl+d*d*ll)
        if bound <= 10:
            upper = max(upper,bound)
        elif depth < 12:
            queue.extend((parts,depth+1) for parts in zip(*(split(n,depth%2) for n in nets)))
        else:
            raise ValueError("Unresolved curvature bound")
    return upper


if __name__ == "__main__":
    source = json.loads(Path(sys.argv[1]).read_bytes())
    handles = source["handles"]
    assert len(handles) == 3 and all(len(pair)==2 and all(0<=v<=1 for v in pair) for pair in handles)
    patches = [construct(i,list(map(Q,pair))) for i,pair in enumerate(handles)]
    print(json.dumps(dict(scope="Three outboard patches; both end and lateral two-jets",
                          curvatureUpperPerMm=[str(curvature_bound(p,i)) for i,p in enumerate(patches)], degree=[6,5],
                          chart=[[-3,3],[6,8]],controlPointsMm=patches)))
