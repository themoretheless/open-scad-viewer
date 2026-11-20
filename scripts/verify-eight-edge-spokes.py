"""Certify differential agreement along polynomial Bezier spokes (requires python-flint)."""
import gzip
import json
from math import comb
from pathlib import Path

from flint import fmpq as Q, fmpq_poly as P


def bernstein_curve(values):
    differences = [Q(*x.as_integer_ratio()) for x in values]
    degree = len(values) - 1
    coefficients = []
    while differences:
        coefficients.append(comb(degree, len(coefficients)) * differences[0])
        differences = [b-a for a, b in zip(differences, differences[1:])]
    return P(coefficients)


def positive(poly):
    """Strict positivity via exact Bernstein convex hulls and bisection."""
    degree = poly.degree()
    if degree < 0:
        return False
    controls = [sum(poly[k] * Q(comb(i,k),comb(degree,k)) for k in range(i+1))
                for i in range(degree+1)]
    pending = [(controls, 0)]
    while pending:
        c, depth = pending.pop()
        if min(c) > 0:
            continue
        if depth == 32 or c[0] <= 0 or c[-1] <= 0:
            return False
        left, right = [c[0]], [c[-1]]
        while len(c) > 1:
            c = [(a+b)/2 for a,b in zip(c,c[1:])]
            left.append(c[0])
            right.append(c[-1])
        pending.extend([(left,depth+1),(right[::-1],depth+1)])
    return True


def reduced(num, den):
    common = num.gcd(den)
    num, den = num // common, den // common
    if den(Q(1,2)) < 0:
        num, den = -num, -den
    return num, den


def bounded(pair, limit):
    num, den = pair
    return positive(limit*den-num) and positive(limit*den+num)


def difference(a,b):
    return reduced(a[0]*b[1]-b[0]*a[1], a[1]*b[1])


def graph_jets(net, end):
    """Gradient and Hessian of z(x,y) at fixed angular endpoint, as functions of v."""
    degree = len(net)-1
    rows = net[-3:] if end else net[:3]
    coords = [[bernstein_curve([p[k] for p in row]) for row in rows] for k in range(3)]
    u = [degree*(r[2]-r[1] if end else r[1]-r[0]) for r in coords]
    v = [r[2 if end else 0].derivative() for r in coords]
    uu = [degree*(degree-1)*(r[0]-2*r[1]+r[2]) for r in coords]
    uv = [x.derivative() for x in u]
    vv = [x.derivative() for x in v]
    return graph_derivatives(u,v,uu,uv,vv,allow_collapsed_end=True)


def graph_derivatives(u,v,uu,uv,vv,allow_collapsed_end=False):
    normal = [u[(k+1)%3]*v[(k+2)%3]-u[(k+2)%3]*v[(k+1)%3] for k in range(3)]
    det = normal[2]
    # Remove only exact collapsed-end factors before proving regularity on [0,1).
    factor = P([-1,1])
    regular = det
    assert regular, "zero projected Jacobian"
    while allow_collapsed_end and regular(1) == 0:
        regular = regular // factor
    assert positive(regular) or positive(-regular), "projected chart folds"
    orientation = det(Q(1,2)) > 0
    grad = [reduced(-x,det) for x in normal[:2]]
    second = [sum(x*y for x,y in zip(normal,deriv)) for deriv in (uu,uv,vv)]
    inverse_columns = [(v[1],-u[1]),(-v[0],u[0])]
    hessian = []
    for i,j in [(0,0),(0,1),(1,1)]:
        l,m = inverse_columns[i]
        r,s = inverse_columns[j]
        hessian.append(reduced(l*r*second[0]+(l*s+m*r)*second[1]+m*s*second[2],det**3))
    return orientation,grad,hessian


def load_panels(native_model):
    if native_model:
        model = json.loads(native_model.read_text())
        if len(model['faces']) != 48 or len(model['bodies']) != 1:
            raise ValueError('Expected one sewn eight-edge fixture with 48 faces')
        panels = []
        for face in model['faces'][32:]:
            s = face['surface']
            net = s['controlPoints']
            for axis, size in [('U', len(net)), ('V', len(net[0]))]:
                if (s['degree'+axis] + 1 != size or s['periodic'+axis]
                        or s['knots'+axis] != [0.]*size + [1.]*size):
                    raise ValueError('Expected a single clamped Bezier span')
            if any(w != 1. for row in s['weights'] for w in row):
                raise ValueError('Expected polynomial panel weights')
            panels.append(net)
    else:
        path=Path(__file__).resolve().parents[1]/'docs/qualification/cad-eight-edge-curvature-2026-11-19/control-nets.json.gz'
        with gzip.open(path) as f: data=json.load(f)
        panels = [data['replacement'].get(str(i), original) for i, original in enumerate(data['original'])]
    return panels


def main():
    if not __debug__:
        raise RuntimeError("Run with Python assertions enabled")
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--native-model', type=Path)
    panels = load_panels(parser.parse_args().native_model)
    assert len(panels)==16
    for i,panel in enumerate(panels):
        a,g,h = graph_jets(panel,True)
        b,f,k = graph_jets(panels[(i+1)%len(panels)],False)
        assert a==b, f"opposite normals on spoke {i}"
        assert all(bounded(difference(x,y),Q(1,10**9)) for x,y in zip(g,f)), f"gradient {i}"
        assert all(bounded(x,Q(1000)) for x in h+k), f"Hessian magnitude {i}"
        assert all(bounded(difference(x,y),Q(1,10**5)) for x,y in zip(h,k)), f"Hessian difference {i}"
        print(f"spoke {i} verified",flush=True)

    # For J=[I;grad z], ||J+|| <= 1. The oriented unit graph normal and
    # 1/sqrt(1+|grad z|²) are 1-Lipschitz in the gradient. The full-rank
    # pseudoinverse difference identity gives ||delta J+|| <= 2||delta J||.
    # The ambient shape tensor is J+ transposed * (H / sqrt(1+|grad z|²)) * J+.
    grad_error = 2*Q(1,10**9)
    hessian_norm = 2*1000
    shape_error = 2*Q(1,10**5) + 5*hessian_norm*grad_error
    assert grad_error <= Q(1,10**5) and shape_error <= Q(1,10**4)
    print(f"normal difference <= {grad_error}; shape operator difference <= {shape_error} /mm")


if __name__ == '__main__':
    main()
