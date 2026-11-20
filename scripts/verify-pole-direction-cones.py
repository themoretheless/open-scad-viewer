"""Certify a polynomial Bezier face modulo its collapsed side using exact derivative cones."""
import argparse
from functools import lru_cache
from fractions import Fraction
import json
from math import comb
from pathlib import Path

import numpy as np


def propose(u, v):
    def directions(net):
        def basis(degree):
            t = np.linspace(0.01, 0.99, 9)[:, None]
            j = np.arange(degree + 1)
            return [comb(degree, i) for i in j] * t**j * (1-t)**(degree-j)
        samples = np.einsum('iu,jv,uvk->ijk', basis(len(net)-1), basis(net.shape[1]-1),
                            net.astype(float)).reshape(-1, 3)
        return samples / np.linalg.norm(samples, axis=1)[:, None]
    radial, angular = directions(u), directions(v)
    frames = []
    for sign in (1, -1):
        vectors = np.vstack((radial, sign*angular))
        w = vectors.mean(axis=0)
        for _ in range(1000):
            dots = vectors @ w
            if dots.min() > 0.03:
                break
            w += vectors[dots.argmin()]
        frames.append([int(round(x*1000000)) for x in w])
    return frames


def halves(net, axis):
    rows = [net.swapaxes(0, axis)]
    degree = len(rows[0])-1
    for _ in range(degree):
        rows.append(rows[-1][:-1] + rows[-1][1:])
    # Both children are multiplied by 2**degree, preserving every sign.
    left = np.stack([r[0] * (1 << (degree-i)) for i, r in enumerate(rows)])
    right = np.stack([r[-1] * (1 << (degree-i)) for i, r in enumerate(rows)][::-1])
    return left.swapaxes(0, axis), right.swapaxes(0, axis)


def positive(net, depth, allow_pole):
    # Bernstein basis is positive on the open interval. To compare two
    # parameters along an axis we integrate along a nonempty interval.
    # Strict positivity on each transverse endpoint also covers the sides.
    if (net >= 0).all() and (net > 0).any() and (allow_pole or (net[:, 0] > 0).any()) and (net[:, -1] > 0).any():
        return True
    if not depth or (net <= 0).all():
        return False
    for radial_child in halves(net, 0):
        lo, hi = halves(radial_child, 1)
        if not positive(lo, depth-1, allow_pole) or not positive(hi, depth-1, False):
            return False
    return True


def restrict_axis(net, axis, low, high, denominator):
    # Integer blossom evaluation on [low/D, high/D]. All new coefficients
    # have the same positive scale D**degree; no rounding or resampling.
    src = net.swapaxes(0, axis)
    degree = len(src)-1
    if low == 0 and high == denominator:
        return net, 1
    rows = []
    for j in range(degree+1):
        row = src
        for t in [low]*(degree-j) + [high]*j:
            row = (denominator-t)*row[:-1] + t*row[1:]
        rows.append(row[0])
    return np.stack(rows).swapaxes(0, axis), denominator**degree


def convex_separation(first, second, common_pole):
    # Inputs have identical scale (uniform grid). A strict plane separation
    # of all controls also separates the closed Bernstein images. For two
    # pole bands only the identical pole row can have zero projection.
    if common_pole:
        origin = first[0, 0]
        vectors = np.vstack(((first[1:]-origin).reshape(-1, 3),
                             (origin-second[1:]).reshape(-1, 3)))
        samples = vectors.astype(float)
        norms = np.linalg.norm(samples, axis=1)
        if not norms.all():
            return False
        samples /= norms[:, None]
        w = samples.mean(axis=0)
        for _ in range(250):
            scores = samples @ w
            if scores.min() > 0:
                break
            w += samples[scores.argmin()]
        frame = [int(round(x*1000000)) for x in w]
        return (vectors @ frame > 0).all()
    a, b = first.reshape(-1, 3), second.reshape(-1, 3)
    af, bf = a.astype(float), b.astype(float)
    w = af.mean(axis=0)-bf.mean(axis=0)
    for _ in range(96):
        ap, bp = af @ w, bf @ w
        if ap.min() > bp.max():
            frame = [int(round(x*1000000)) for x in w/np.linalg.norm(w)]
            return (a @ frame).min() > (b @ frame).max()
        v = af[ap.argmin()]-bf[bp.argmax()]
        delta = v-w
        norm = delta @ delta
        if norm == 0:
            break
        w += min(1, max(0, -(w @ delta)/norm))*delta
    return False


def certify_box_pairs(grid, resolution, depth):
    @lru_cache(None)
    def patch(box):
        a, b, c, d = box
        rows, u = restrict_axis(grid, 0, a, b, resolution)
        net, v = restrict_axis(rows, 1, c, d, resolution)
        return net, u*v

    @lru_cache(None)
    def cones(radial_box, angular_box):
        r = np.diff(patch(radial_box)[0], axis=0)
        a = np.diff(patch(angular_box)[0], axis=1)
        frames = propose(r, a)
        if all(positive(r @ f, depth, False) and positive(sign*(a @ f).T, depth, angular_box[0] == 0)
               for f, sign in zip(frames, (1, -1))):
            return frames
        return None

    boxes = [(i, i+1, j, j+1) for i in range(resolution) for j in range(resolution)]
    unresolved = []
    counts = dict(separated=0, separatedByLegs=0)
    for i, first in enumerate(boxes):
        net, scale = patch(first)
        lo, hi = net.min(axis=(0, 1)), net.max(axis=(0, 1))
        for second in boxes[i:]:
            other, factor = patch(second)
            if ((hi*factor < other.min(axis=(0, 1))*scale).any() or
                    (lo*factor > other.max(axis=(0, 1))*scale).any()):
                counts['separated'] += 1
                continue
            hull = (min(first[0], second[0]), max(first[1], second[1]),
                    min(first[2], second[2]), max(first[3], second[3]))
            # The radial leg sweeps only the starting angle band, and the
            # angular leg only the destination radius band. Either ordering
            # suffices for the entire pair of closed parameter rectangles.
            if any(cones(hull[:2]+start[2:], end[:2]+hull[2:]) is not None
                   for start, end in ((first, second), (second, first))):
                counts['separatedByLegs'] += 1
            else:
                if first != second and convex_separation(net*factor, other*scale,
                                                         first[0] == second[0] == 0):
                    counts['separated'] += 1
                else:
                    unresolved.append([first, second])
    return dict(resolution=resolution, counts=counts, unresolved=unresolved)


def polynomial_controls(s):
    p, q = s['degreeU'], s['degreeV']
    for knots, degree in ((s['knotsU'], p), (s['knotsV'], q)):
        if degree < 1 or knots != [knots[0]]*(degree+1) + [knots[-1]]*(degree+1) or knots[0] >= knots[-1]:
            raise ValueError('Expected a single clamped Bezier span')
    weights = np.array(s['weights'])
    if (weights.shape != (p+1, q+1) or not np.isfinite(weights).all() or
            weights.min() <= 0 or weights.min() != weights.max() or s['periodicU'] or s['periodicV']):
        raise ValueError('Expected a polynomial nonperiodic face')
    pts = np.array(s['controlPoints'], dtype=float)
    if pts.shape != (p+1, q+1, 3) or not np.isfinite(pts).all():
        raise ValueError('Expected finite 3D control points')
    ratios = [Fraction(float(x)) for x in pts.flat]
    scale = max(x.denominator for x in ratios)
    grid = np.array([int(x*scale) for x in ratios], dtype=object).reshape(pts.shape)
    return grid


def verify_native_boxes(s, report):
    grid = polynomial_controls(s)
    resolution = report['resolution']
    if not 1 <= resolution <= 8:
        raise ValueError('Unsupported native grid size')
    controls = []
    bounds = []
    for i in range(resolution):
        strip, _ = restrict_axis(grid, 0, i, i+1, resolution)
        for j in range(resolution):
            cell, _ = restrict_axis(strip, 1, j, j+1, resolution)
            # Uniform knot rectangles have identical positive integer scale.
            controls.append(cell.reshape(-1, 3))
            bounds.append((cell.min(axis=(0, 1)), cell.max(axis=(0, 1))))
    candidates = [[i, j] for i, (lo, hi) in enumerate(bounds)
                  for j, (other_lo, other_hi) in enumerate(bounds) if j >= i
                  and not ((hi < other_lo) | (other_hi < lo)).any()]
    total = len(bounds)*(len(bounds)+1)//2
    if candidates != report['candidatePairs'] or total-len(candidates) != report['strictlySeparated']:
        raise ValueError('Native and exact coordinate-hull classifications differ')
    witnesses = report.get('strictPlanes', [])
    seen = set()
    for witness in witnesses:
        i, j = witness['cells']
        if [i, j] not in candidates or (i, j) in seen:
            raise ValueError('Invalid projected pair')
        normal = [Fraction(float(x)) for x in witness['normal']]
        scale = max(x.denominator for x in normal)
        frame = [int(x*scale) for x in normal]
        if min(controls[i] @ frame) <= max(controls[j] @ frame):
            raise ValueError('Projected Bernstein hulls lack a strict gap')
        seen.add((i, j))
    pole_witnesses = report.get('polePlanes', [])
    for witness in pole_witnesses:
        i, j = witness['cells']
        side = witness['side']
        if side not in range(4) or i == j or [i, j] not in candidates or (i, j) in seen:
            raise ValueError('Invalid pole pair')
        axis, end = divmod(side, 2)
        if any(divmod(cell, resolution)[axis] != end*(resolution-1) for cell in (i, j)):
            raise ValueError('Cell does not contain the stated pole side')
        idx = -1 if end else 0
        pole_row = np.take(grid, idx, axis=axis)
        if not (pole_row == pole_row[0]).all():
            raise ValueError('Original boundary is not constant')
        normal = [Fraction(float(x)) for x in witness['normal']]
        scale = max(x.denominator for x in normal)
        frame = [int(x*scale) for x in normal]
        for cell, sign in ((i, 1), (j, -1)):
            net = controls[cell].reshape(grid.shape).swapaxes(0, axis)
            if not (net[idx] == net[idx, 0]).all():
                raise ValueError('Restricted boundary is not constant')
            pole = pole_row[0] * resolution**(grid.shape[0]+grid.shape[1]-2)
            if not (net[idx, 0] == pole).all():
                raise ValueError('Pole is not on the source boundary')
            rest = net[:-1] if end else net[1:]
            if not (sign*((rest-pole) @ frame) > 0).all():
                raise ValueError('Pole half-space condition failed')
        seen.add((i, j))
    legs = report.get('legPairs', [])
    for witness in legs:
        cells = witness['cells']
        pair = tuple(sorted(cells))
        side = witness['side']
        if list(pair) not in candidates or pair in seen or side not in range(4):
            raise ValueError('Invalid derivative pair')
        axis, end = divmod(side, 2)
        oriented = grid.swapaxes(0, axis)
        if end:
            oriented = oriented[::-1]
        if not (oriented[0] == oriented[0, 0]).all():
            raise ValueError('Derivative pair requires a constant side')
        indices = [divmod(c, resolution) for c in cells]
        (ra, aa), (rb, ab) = [(resolution-1-uv[axis] if end else uv[axis], uv[1-axis]) for uv in indices]
        for n, f in enumerate(witness['frames']):
            rational = [Fraction(float(x)) for x in f]
            scale = max(x.denominator for x in rational)
            frame = [int(x*scale) for x in rational]
            for angular in (False, True):
                ur = (rb, rb) if angular else (min(ra, rb), max(ra, rb))
                vr = (min(aa, ab), max(aa, ab)) if angular else (aa, aa)
                strip, _ = restrict_axis(oriented, 0, ur[0], ur[1]+1, resolution)
                net, _ = restrict_axis(strip, 1, vr[0], vr[1]+1, resolution)
                direction = np.diff(net, axis=int(angular)) @ frame
                if angular:
                    direction = direction.T * (1 if n == 0 else -1)
                if not positive(direction, 4, angular and rb == 0):
                    raise ValueError('Derivative certificate failed')
        seen.add(pair)
    return dict(total=total, strictlySeparated=total-len(candidates), strictPlanes=len(witnesses), polePlanes=len(pole_witnesses),
                legPairs=len(legs), remaining=len(candidates)-len(seen))


def certify(s, depth):
    grid = polynomial_controls(s)
    for view in (grid, grid.swapaxes(0, 1)):
        for oriented in (view, view[::-1]):
            if not (oriented[0] == oriented[0, 0]).all():
                continue
            radial, angular = np.diff(oriented, axis=0), np.diff(oriented, axis=1)
            # For any two points take an L-shaped path. Its radial leg has
            # fixed angle, its angular leg fixed radius. Frames may depend on
            # these two fixed parameters provided BOTH complete legs use the
            # same frame. Cover all possible choices of the elbow by bands.
            def prove_legs(r, a, pole, remaining):
                frames = propose(r, a)
                if all(positive(r @ frame, depth, False) and
                       positive(sign*(a @ frame).T, depth, pole)
                       for frame, sign in zip(frames, (1, -1))):
                    return dict(frames=frames)
                if not remaining:
                    return None
                children = []
                for rband in halves(r, 1):
                    for j, aband in enumerate(halves(a, 0)):
                        proof = prove_legs(rband, aband, pole and j == 0, remaining-1)
                        if proof is None:
                            return None
                        children.append(proof)
                return dict(children=children)
            certificate = prove_legs(radial, angular, True, 3)
            if certificate is None:
                pairs = certify_box_pairs(oriented, 8, depth)
                return dict(proven=not pairs['unresolved'], boxPairs=pairs)
            return dict(proven=True, certificate=certificate)
    raise ValueError('Expected an exactly collapsed side')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('model', type=Path)
    parser.add_argument('faces', type=int, nargs='+')
    parser.add_argument('--compare-native-boxes', type=Path)
    args = parser.parse_args()
    faces = json.loads(args.model.read_text())['faces']
    if args.compare_native_boxes:
        native = json.loads(args.compare_native_boxes.read_text())['volumeChecks']['unprovenChartBoxPairs']
        by_face = {r['face']: r for r in native}
        print(json.dumps({i: verify_native_boxes(faces[i]['surface'], by_face[i]) for i in args.faces}, indent=2))
    else:
        print(json.dumps({i: certify(faces[i]['surface'], 4) for i in args.faces}, indent=2))
