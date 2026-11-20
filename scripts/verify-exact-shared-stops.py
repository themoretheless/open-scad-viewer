"""Verify rebuilt strip and stop carriers against the retained body's edge uses."""
import argparse
from fractions import Fraction
import json
from pathlib import Path
import runpy

base = Path(__file__).resolve().parent
deviation = runpy.run_path(str(base/'verify-corner-edge-agreement.py'))['deviation']
curvature = runpy.run_path(str(base/'verify-eight-edge-panel-curvature.py'))['certify_panel']
inspect_stop = runpy.run_path(str(base/'verify-corner-stop-curvature.py'))['inspect']


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model', type=Path)
    parser.add_argument('nets', type=Path)
    args = parser.parse_args()
    model = json.loads(args.model.read_text())
    n, remainder = divmod(len(model['faces']), 6)
    if not n or remainder:
        raise ValueError('Expected sewn convex corner')
    def discrepancies():
        return {(i, wire, j): deviation(face['surface'], model['edges'][ce['edge']]['curve'], ce)
                for i, face in enumerate(model['faces']) for wire in [face['outer'], *face['holes']]
                for j, ce in enumerate(model['loops'][wire]['coedges'])}
    before = discrepancies()
    joints = []
    for i in range(2*n, 4*n):
        face = model['faces'][i]
        surf = face['surface']
        original = surf['controlPoints']
        net = [[[Fraction(x) for x in p] for p in r]
               for r in json.loads((args.nets/f'{i}.json').read_text())]
        surf.update(controlPoints=net, degreeV=len(net[0])-1,
                    weights=[[1]*len(net[0]) for r in net], knotsV=[0]*len(net[0])+[1]*len(net[0]))
        if i%2:
            stop = inspect_stop(surf)
            assert stop['regularOpenFace'] and stop['exactPlanarity']
            continue
        curvature(net, collapsed_v=False)
        for old,row in zip(original,net,strict=True):
            for k in range(3):
                a,b = map(Fraction, (old[0][k],old[1][k]))
                assert row[0][k]==a and 4*(row[1][k]-a)==b-a and row[2][k]+a==2*row[1][k]
        use = model['loops'][face['outer']]['coedges'][2]
        assert use['pcurve']['controlPoints']==[[1.,1.],[0.,1.]]
        curve = [r[-1] for r in net]
        model['edges'][use['edge']]['curve']['controlPoints'] = curve if use['reversed'] else curve[::-1]
        joints.append(use['edge'])
    after = discrepancies()
    assert all(after[k]<=v for k,v in before.items())
    for (i,wire,j),v in after.items():
        if model['loops'][wire]['coedges'][j]['edge'] in joints:
            assert v==0
    print(json.dumps(dict(edgeUses=len(after), exactBefore=sum(v==0 for v in before.values()),
                          exactAfter=sum(v==0 for v in after.values()), exactJoints=joints,
                          worstAfterMm=max(after.values()), regularPlanarStops=n,
                          stripsBelowCurvatureLimit=n, innerRimJetsPreserved=n),indent=2))


if __name__=='__main__':
    main()
