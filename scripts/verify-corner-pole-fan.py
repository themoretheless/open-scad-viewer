"""Find an exact orientation reversal in the tangent fan of a saved flat pole."""
import argparse
import json
from fractions import Fraction
from math import comb
from pathlib import Path


def bernstein(coefficients, t):
    n = len(coefficients) - 1
    return sum(value * comb(n, i) * t**i * (1 - t)**(n - i)
               for i, value in enumerate(coefficients))


def product(a, b):
    m, n = len(a) - 1, len(b) - 1
    return [sum(a[i] * b[k-i] * Fraction(comb(m, i) * comb(n, k-i), comb(m+n, k))
                for i in range(max(0, k-n), min(m, k)+1)) for k in range(m+n+1)]


def strict_sign(coefficients, depth=0):
    if min(coefficients) > 0:
        return 1
    if max(coefficients) < 0:
        return -1
    if depth == 12 or coefficients[0] * coefficients[-1] <= 0:
        return 0
    row = coefficients
    left, right = [row[0]], [row[-1]]
    while len(row) > 1:
        row = [(a+b)/2 for a, b in zip(row, row[1:])]
        left.append(row[0])
        right.append(row[-1])
    sign = strict_sign(left, depth+1)
    return sign if sign and strict_sign(right[::-1], depth+1) == sign else 0


def inspect(surface, height_axis):
    rows = surface["controlPoints"]
    pole = rows[-1][0]
    degree = surface["degreeV"]
    knots = surface["knotsV"]
    if (degree < 1 or len(rows) < 3 or len(rows[-2]) != degree + 1
            or knots != [knots[0]] * (degree + 1) + [knots[-1]] * (degree + 1)
            or knots[0] >= knots[-1] or surface["periodicV"] or surface["periodicU"]
            or surface["knotsU"][-surface["degreeU"]-1:] != [surface["knotsU"][-1]] * (surface["degreeU"]+1)
            or any(point != pole for point in rows[-1])
            or any(point[height_axis] != pole[height_axis] for point in rows[-2])
            or any(weight <= 0 for row in surface["weights"] for weight in row)):
        raise ValueError("Expected a clamped terminal pole with a planar first jet and one Bernstein V span")
    # The radial derivative differs from these homogeneous numerators by a
    # common nonzero scale. Its square preserves the sign of det(ray, ray').
    witnesses = {}
    xy = [[Fraction(w) * (Fraction(p[k]) - Fraction(pole[k]))
           for w, p in zip(surface["weights"][-2], rows[-2], strict=True)]
          for k in ((height_axis + 1) % 3, (height_axis + 2) % 3)]
    dx, dy = [[degree * (b - a) for a, b in zip(c, c[1:])] for c in xy]
    for i in range(65):
        t = Fraction(i, 64)
        determinant = bernstein(xy[0], t) * bernstein(dy, t) - bernstein(xy[1], t) * bernstein(dx, t)
        sign = (determinant > 0) - (determinant < 0)
        witnesses.setdefault(sign, {"normalizedV": str(t), "determinant": str(determinant)})
    determinant_net = [a-b for a, b in zip(product(xy[0], dy), product(xy[1], dx))]
    sign = strict_sign(determinant_net)
    return {"strictSignOnClosedInterval": sign or None,
            "orientationReversalProven": -1 in witnesses and 1 in witnesses,
            "wholeFanQualified": False, "witnesses": witnesses}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    parser.add_argument("face", type=int)
    parser.add_argument("--height-axis", type=int, choices=(0, 1, 2), required=True)
    args = parser.parse_args()
    data = json.loads(args.model.read_text())
    model = data.get("model", data)
    print(json.dumps(inspect(model["faces"][args.face]["surface"], args.height_axis), indent=2))
