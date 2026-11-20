"""Certify each saved outer rim against its original support and pcurve."""
import gzip
import json
from pathlib import Path
import runpy

base = Path(__file__).resolve().parent
helpers = runpy.run_path(str(base / 'verify-eight-edge-spokes.py'))
P, Q = helpers['P'], helpers['Q']
positive, difference, bounded = (helpers[k] for k in ('positive','difference','bounded'))
bernstein = helpers['bernstein_curve']


def interpolate(controls, t):
    while len(controls)>1:
        controls = [a+(b-a)*t for a,b in zip(controls,controls[1:])]
    return controls[0]


def jets(net,u,v):
    def evaluate(du,dv,axis):
        a=[[P([Q(*p[axis].as_integer_ratio())]) for p in row] for row in net]
        for _ in range(du):
            if len(a)==1: return P([])
            a=[[(len(a)-1)*(y-x) for x,y in zip(b,c)] for b,c in zip(a,a[1:])]
        for _ in range(dv):
            if len(a[0])==1: return P([])
            a=[[(len(row)-1)*(y-x) for x,y in zip(row,row[1:])] for row in a]
        return interpolate([interpolate(row,v) for row in a],u)
    return [[evaluate(i,j,k) for k in range(3)] for i,j in
            [(0,0),(1,0),(0,1),(2,0),(1,1),(0,2)]]


def segments(rim):
    pc,knots,degree=rim['uv'],rim['knots'],rim['degree']
    if len(pc)==degree+1 and knots==[0]*(degree+1)+[1]*(degree+1):
        yield P([0,1]),[bernstein([p[k] for p in pc]) for k in range(2)]
    else:
        assert degree==1 and knots[:2]==[0,0] and knots[-2:]==[1,1]
        for i,(a,b) in enumerate(zip(pc,pc[1:])):
            t=bernstein(knots[i+1:i+3])
            yield t,[bernstein([a[k],b[k]]) for k in range(2)]


def native_supports(path):
    model = json.loads(path.read_text())
    supports = []
    for panel in model['faces'][32:]:
        base = model['loops'][panel['outer']]['coedges'][0]
        assert base['pcurve']['controlPoints'] == [[0., 0.], [1., 0.]]
        owners = [(f, c) for f in model['faces'][:32]
                  for wire in [f['outer'], *f['holes']]
                  for c in model['loops'][wire]['coedges'] if c['edge'] == base['edge']]
        if len(owners) != 1:
            raise ValueError('Expected one neighboring support on the shared edge')
        face, coedge = owners[0]
        carrier = face['surface']
        net = carrier['controlPoints']
        for axis, size in [('U', len(net)), ('V', len(net[0]))]:
            assert not carrier['periodic'+axis] and carrier['degree'+axis]+1 == size
            assert carrier['knots'+axis] == [0.]*size + [1.]*size
        assert all(w == 1 for row in carrier['weights'] for w in row)
        curve = model['edges'][base['edge']]['curve']
        pc = coedge['pcurve']
        assert not curve['periodic'] and all(w == 1 for w in curve['weights'])
        size = len(curve['controlPoints'])
        assert curve['degree']+1 == size and curve['knots'] == [0.]*size+[1.]*size
        assert not pc['periodic'] and all(w == 1 for w in pc['weights'])
        reverse = base['reversed'] != coedge['reversed']
        supports.append(dict(curve=curve['controlPoints'][::-1] if base['reversed'] else curve['controlPoints'],
                             surface=net, degree=pc['degree'],
                             uv=pc['controlPoints'][::-1] if reverse else pc['controlPoints'],
                             knots=[1-Q(*x.as_integer_ratio()) for x in reversed(pc['knots'])] if reverse else pc['knots']))
    return supports


def main():
    if not __debug__: raise RuntimeError("assertions must be enabled")
    folder=base.parent/'docs/qualification/cad-eight-edge-curvature-2026-11-19'
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--native-model', type=Path)
    native_model = parser.parse_args().native_model
    panels = helpers['load_panels'](native_model)
    if native_model:
        supports = native_supports(native_model)
    else:
        with gzip.open(folder/'outer-supports.json.gz') as f: supports=json.load(f)
    assert len(supports)==len(panels)==16
    for i,rim in enumerate(supports):
        panel=panels[i]
        count=0
        for t,(u,v) in segments(rim):
            p,*left=jets(panel,t,P([]))
            owned = [bernstein([point[k] for point in rim['curve']])(t) for k in range(3)]
            assert all(bounded((x-y,P([1])),Q(1,30_000_000)) for x,y in zip(p,owned)), f"owned edge {i}"
            q,*right=jets(rim['surface'],u,v)
            assert all(bounded((x-y,P([1])),Q(1,30_000_000)) for x,y in zip(p,q)), f"gap {i}"
            _,g,h=helpers['graph_derivatives'](*left)
            _,f,k=helpers['graph_derivatives'](*right)
            assert all(bounded(difference(x,y),Q(1,10**9)) for x,y in zip(g,f)), f"gradient {i}"
            assert all(bounded(x,Q(1000)) for x in h+k), f"Hessian magnitude {i}"
            assert all(bounded(difference(x,y),Q(1,10**5)) for x,y in zip(h,k)), f"Hessian {i}"
            count+=1
        assert count
        print(f"outer rim {i}: {count} certified span(s)",flush=True)


if __name__=='__main__':
    main()
