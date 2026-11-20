"""Combine interval reports for a single model, face and curvature limit."""
import argparse
import hashlib
import json
from fractions import Fraction
from pathlib import Path


def rectangle(values):
    left, right, bottom, top = map(Fraction, values)
    if not (0 <= left < right <= 1 and 0 <= bottom < top <= 1):
        raise ValueError(f"Invalid normalized rectangle {values}")
    return left, right, bottom, top


def gaps(bounds, boxes):
    left, right, bottom, top = bounds
    cuts = sorted({left, right} | {x for box in boxes for x in box[:2] if left < x < right})
    for start, end in zip(cuts, cuts[1:]):
        cursor = bottom
        intervals = sorted((max(bottom, v), min(top, w)) for u, z, v, w in boxes
                           if u <= start and end <= z and v < top and w > bottom)
        for low, high in intervals:
            if low > cursor:
                yield start, end, cursor, low
            cursor = max(cursor, high)
        if cursor < top:
            yield start, end, cursor, top


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    parser.add_argument("face", type=int)
    parser.add_argument("limit", type=int)
    parser.add_argument("bounds", nargs=4)
    parser.add_argument("reports", nargs="+", type=Path)
    args = parser.parse_args()
    bounds = rectangle(args.bounds)
    digest = hashlib.sha256(args.model.read_bytes()).hexdigest()
    boxes = []
    sources = []
    for path in args.reports:
        report = json.loads(path.read_bytes())
        if (report["modelSha256"], report["face"], report["limitPerMm"]) != (digest, args.face, args.limit):
            raise ValueError(f"Different model, face or limit in {path}")
        a, b, c, d = rectangle(report["bounds"])
        for leaf in report["leaves"]:
            u, z, v, w = rectangle(leaf["bounds"])
            if not (a <= u < z <= b and c <= v < w <= d):
                raise ValueError(f"Leaf outside parent in {path}")
            if leaf["below"] is True:
                boxes.append((u, z, v, w))
        sources.append(path.name)
    missing = [list(map(str, box)) for box in gaps(bounds, boxes)]
    print(json.dumps(dict(modelSha256=digest, face=args.face, limitPerMm=args.limit,
                          normalizedBounds=list(map(str, bounds)), covered=not missing,
                          uncovered=missing, sources=sources), indent=2))


if __name__ == "__main__":
    main()
