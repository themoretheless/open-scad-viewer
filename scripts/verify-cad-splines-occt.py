"""Check AP242 geometry in OCCT both before and after shape transfer.

The Part 21 model retains all authored NURBS poles. During transfer a CAD
reader may change a closed clamped spline to periodic storage. Compare the
transferred images with an independent homogeneous de Boor implementation.
"""
from bisect import bisect_right
from hashlib import sha256
from itertools import product
import json
import math
from pathlib import Path
import sys

import OCP
from OCP.BRep import BRep_Tool
from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepTools import BRepTools
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_EDGE, TopAbs_FACE
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS


def require(ok, message):
    if not ok:
        raise ValueError(message)


def parameters(knots, p):
    a, b = knots[p], knots[-p - 1]
    result = {a, b}
    for left, right in zip(knots, knots[1:]):
        if a <= left < right <= b:
            result.update((left, right))
            for f in [0.13, 0.37, 0.5, 0.71, 0.93]:
                result.add(left + f * (right - left))
    return sorted(result)


def de_boor(t, points, knots, degree):
    k = min(bisect_right(knots, t) - 1, len(points) - 1)
    d = points[k - degree:k + 1]
    for r in range(1, degree + 1):
        for i in range(degree, r - 1, -1):
            j = i + k - degree
            f = (t - knots[j]) / (knots[j + degree - r + 1] - knots[j])
            d[i] = [(1 - f) * a + f * b for a, b in zip(d[i - 1], d[i])]
    return d[degree]


def samples(data, curve):
    def homogeneous(p, w):
        return [x * w for x in p] + [w]

    def cartesian(p):
        return [x / p[-1] for x in p[:-1]]

    controls = data['controlPoints']
    weights = data['weights']
    if curve:
        k, p = data['knots'], data['degree']
        points = list(map(homogeneous, controls, weights))
        for u in parameters(k, p):
            yield (u,), cartesian(de_boor(u, points, k, p))
    else:
        ku, pu = data['knotsU'], data['degreeU']
        kv, pv = data['knotsV'], data['degreeV']
        points = [list(map(homogeneous, row, wr)) for row, wr in zip(controls, weights)]
        for v in parameters(kv, pv):
            line = [de_boor(v, row, kv, pv) for row in points]
            for u in parameters(ku, pu):
                yield (u, v), cartesian(de_boor(u, line, ku, pu))


def check_poles(data, entity, curve):
    for key in ([''] if curve else ['U', 'V']):
        require(getattr(entity, key + 'Degree')() == data['degree' + key], 'changed degree')
        knots = []
        for index in range(1, getattr(entity, 'Nb' + key + 'Knots')() + 1):
            value = getattr(entity, key + 'KnotsValue')(index)
            count = getattr(entity, (key or 'Knot') + 'MultiplicitiesValue')(index)
            knots.extend([value] * count)
        require(knots == data['knots' + key], 'changed knot vector')
    points = data['controlPoints']
    sizes = [len(points)] if curve else [len(points), len(points[0])]
    for suffix, size in zip([''] if curve else ['I', 'J'], sizes):
        require(getattr(entity, 'NbControlPointsList' + suffix)() == size, 'changed control net')
    rational = hasattr(entity, 'WeightsDataValue')
    for indices in product(*(range(1, n + 1) for n in sizes)):
        p = entity.ControlPointsListValue(*indices)
        q, w = points, data['weights']
        for i in indices:
            q, w = q[i - 1], w[i - 1]
        require([p.CoordinatesValue(a) for a in (1, 2, 3)] == q, 'changed control point')
        require((entity.WeightsDataValue(*indices) if rational else 1.) == w, 'changed weight')
    return math.prod(sizes)


def transferred(shape, curve):
    exp = TopExp_Explorer(shape, TopAbs_EDGE if curve else TopAbs_FACE)
    while exp.More():
        if curve:
            edge = TopoDS.Edge(exp.Current())
            yield BRep_Tool.Curve_s(edge, 0., 0.), BRep_Tool.Range_s(edge)
        else:
            face = TopoDS.Face(exp.Current())
            yield BRep_Tool.Surface_s(face), BRepTools.UVBounds_s(face)
        exp.Next()


def check_file(folder):
    metrics = json.loads((folder / 'metrics.json').read_text())
    path = folder / 'model.step'
    raw = (folder / 'geometry.json').read_bytes()
    require(sha256(raw).hexdigest() == metrics['geometry'], 'mismatched basis')
    require(sha256(path.read_bytes()).hexdigest() == metrics['step'], 'mismatched STEP file')
    g = json.loads(raw)
    curve = g['kind'] == 'curves'
    items = g[g['kind']]
    reader = STEPControl_Reader()
    require(reader.ReadFile(str(path)) == IFSelect_RetDone, 'read failed')
    model = reader.StepModel()
    entities = [model.Value(i) for i in range(1, model.NbEntities() + 1)]
    prefix = 'StepGeom_BSpline' + ('Curve' if curve else 'Surface') + 'WithKnots'
    rows = [e for e in entities if type(e).__name__.startswith(prefix)]
    require(len(rows) == len(items), 'unexpected spline count')
    poles = sum(check_poles(data, entity, curve) for data, entity in zip(items, rows))
    require(poles == metrics['report']['controlPoints'], 'unexpected control count')
    require(reader.TransferRoots() == 1, 'transfer failed')
    shape = reader.OneShape()
    require(not shape.IsNull() and BRepCheck_Analyzer(shape).IsValid(), 'invalid OCCT shape')
    parts = list(transferred(shape, curve))
    require(len(parts) == len(items), 'partial transfer')
    checks = 0
    delta = 0.
    for item in items:
        # GEOMETRIC_SET has no ordering contract. Find a distinct transferred
        # face or edge for each source, including the collapsed fan centres.
        refs = list(samples(item, curve))
        bounds = [x for axis in zip(*(t for t, _ in refs)) for x in (min(axis), max(axis))]
        distances = []
        for i, (part, window) in enumerate(parts):
            if len(window) != len(bounds) or math.dist(window, bounds) > 1e-10:
                continue
            gaps = [math.dist(part.Value(*t).Coord(), point) for t, point in refs]
            require(all(math.isfinite(gap) for gap in gaps), 'nonfinite sample')
            distances.append((max(gaps), i))
        require(bool(distances), 'domain mismatch')
        gap, best = min(distances)
        require(gap <= 1e-9, f'wrong transferred geometry, deviation {gap} mm')
        parts.pop(best)
        checks += len(refs)
        delta = max(delta, gap)
    return dict(key=folder.name, step=metrics['step'], items=len(items), poles=poles,
                samples=checks, maxDistanceMm=delta)


def main():
    root = Path(sys.argv[1])
    rows = []
    for path in sorted(root.glob('NURBS-*/metrics.json')):
        try:
            rows.append(check_file(path.parent))
        except Exception as error:
            raise RuntimeError(path.parent.name + ' ' + str(error)) from error
    require(rows, 'no NURBS cases to qualify')
    result = dict(occt=OCP.__version__, rows=rows)
    (root / 'occt.json').write_text(json.dumps(result, indent=2, allow_nan=False) + '\n')
    print(f"{len(rows)} STEP files, {sum(r['poles'] for r in rows)} poles, "
          f"{sum(r['samples'] for r in rows)} positions, "
          f"max deviation {max(r['maxDistanceMm'] for r in rows):.5g} mm")


if __name__ == '__main__':
    main()
