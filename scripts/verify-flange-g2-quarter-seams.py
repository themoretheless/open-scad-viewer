"""Verify the complete shared meridians of the four exported flange quarters."""
import argparse
import json
from fractions import Fraction
from pathlib import Path


def endpoint_jets(surface, end):
    # Constant weights down each row make each meridian a polynomial in v.
    weights = [Fraction(row[0]) for row in surface["weights"]]
    assert all(all(Fraction(w) == weight for w in row)
               for row, weight in zip(surface["weights"], weights))
    assert surface["knotsU"] == [0, 0, 0, 1, 1, 1]
    result = []
    index = 2 if end else 0
    for column in zip(*surface["controlPoints"]):
        jets = []
        for points in zip(*column):
            h = [Fraction(p) * w for p, w in zip(points, weights)]
            def first(values):
                return 2 * (values[2] - values[1] if end else values[1] - values[0])
            def second(values):
                return 2 * (values[2] - 2 * values[1] + values[0])
            value = h[index] / weights[index]
            d1 = (first(h) - value * first(weights)) / weights[index]
            d2 = (second(h) - value * second(weights) - 2 * d1 * first(weights)) / weights[index]
            jets.append((value, d1, d2))
        result.extend(jets)
    return result


def support_rails(model):
    """Compare transverse jets in the shared rational angular basis."""
    uses = {}
    for face_id, face in enumerate(model["faces"]):
        for co in model["loops"][face["outer"]]["coedges"]:
            trace = co["pcurve"]
            points = trace["controlPoints"]
            v = points[0][1]
            if (v in (0, 1) and len(points) == 2 and points[1][1] == v
                    and {p[0] for p in points} == {0, 1} and trace["degree"] == 1
                    and trace["weights"][0] == trace["weights"][1]):
                uses.setdefault(co["edge"], []).append((face_id, int(v)))
    reports = []
    for edge, pair in sorted(uses.items()):
        if len(pair) != 2:
            continue
        pair = sorted(pair, key=lambda item: model["faces"][item[0]]["surface"]["degreeV"])
        (a, support_end), (b, patch_end) = pair
        support, patch = [model["faces"][i]["surface"] for i in (a, b)]
        if [support["degreeV"], patch["degreeV"]] != [1, 4]:
            continue
        assert support["knotsU"] == patch["knotsU"] == [0, 0, 0, 1, 1, 1]
        assert support["degreeU"] == patch["degreeU"] == 2
        assert support["knotsV"] == [0, 0, 1, 1] and patch["knotsV"] == [0]*5 + [1]*5
        for x, y in zip(support["weights"], patch["weights"], strict=True):
            assert x[0] > 0 and all(w == x[0] for w in x + y)
        scale = None
        for line, quartic in zip(support["controlPoints"], patch["controlPoints"], strict=True):
            for ab, controls in zip(zip(*line), zip(*quartic), strict=True):
                q = list(map(Fraction, controls))
                pos = q[-1] if patch_end else q[0]
                assert pos == Fraction(ab[support_end])
                support_d = Fraction(ab[1]) - Fraction(ab[0])
                patch_d = 4 * (q[-1]-q[-2] if patch_end else q[1]-q[0])
                tail = q[-3:] if patch_end else q[:3]
                assert tail[0] - 2*tail[1] + tail[2] == 0
                if support_d and scale is None:
                    scale = patch_d / support_d
                assert patch_d == (scale or 0)*support_d
        assert scale and (scale > 0) == (support_end != patch_end)
        reports.append(dict(edge=edge, support=a, patch=b, transverseScale=str(scale)))
    assert len(reports) == 8
    return reports


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    model = json.loads(args.model.read_text())["model"]
    uses = {}
    for i, face in enumerate(model["faces"]):
        surface = face["surface"]
        if (surface["degreeU"], surface["degreeV"]) != (2, 4):
            continue
        for coedge in model["loops"][face["outer"]]["coedges"]:
            trace = coedge["pcurve"]["controlPoints"]
            u = trace[0][0]
            if u in (0, 1) and all(p[0] == u for p in trace):
                uses.setdefault(coedge["edge"], []).append((i, u))
    assert len(uses) == 4
    results = []
    for edge, pair in sorted(uses.items()):
        (a, start), (b, end) = sorted(pair, key=lambda use: use[1])
        assert start == 0 and end == 1
        sa, sb = (model["faces"][i]["surface"] for i in (a, b))
        assert sa["knotsV"] == sb["knotsV"] == [0] * 5 + [1] * 5
        left, right = endpoint_jets(sa, False), endpoint_jets(sb, True)
        assert len(left) == len(right) == 15
        # One v-independent reparameterization reconciles all second jets.
        # Equality of the value and first-jet polynomials also covers their v derivatives.
        correction = None
        for (p, dp, ddp), (q, dq, ddq) in zip(left, right):
            assert p == q and dp == dq
            if dp and correction is None:
                correction = (ddp - ddq) / dp
        assert correction is not None
        assert all(ddp-ddq == correction*dp for (_, dp, ddp), (_, _, ddq) in zip(left, right))
        results.append(dict(edge=edge, faces=[a,b], secondParameterDerivative=str(correction)))
    args.output.write_text(json.dumps(dict(method="rational Bernstein endpoint jets",
        scope="Parametric second-jet agreement after local reparameterization along all meridians and support rails; regularity is checked by the face audit",
        seams=results, supportRails=support_rails(model)), indent=2) + "\n")


if __name__ == "__main__":
    main()
